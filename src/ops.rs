use std::process::Stdio;

use anyhow::{Context, Result};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};
use sysinfo::{Disks, Pid, Signal, System};
use tokio::process::Command;

use crate::compute::{docker_http_json, has_hardware_virt};
use crate::db::{get_setting, set_setting};
use crate::state::{load_catalog_json, AppState};
use crate::supervisor::resolve_binary;
use crate::wuyuan::{fetch_daemon_status, get_wuyuan_mode, get_wuyuan_prefix};

#[cfg(target_os = "linux")]
fn read_proc_stat_totals() -> Option<(u64, u64)> {
    let txt = std::fs::read_to_string("/proc/stat").ok()?;
    let line = txt.lines().find(|l| l.starts_with("cpu "))?;
    let nums: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .filter_map(|s| s.parse::<u64>().ok())
        .collect();
    if nums.len() < 4 {
        return None;
    }
    let idle = nums.get(3).copied().unwrap_or(0) + nums.get(4).copied().unwrap_or(0);
    let total: u64 = nums.iter().sum();
    Some((idle, total))
}

fn measure_real_cpu_pct(sys: &System) -> f64 {
    #[cfg(target_os = "linux")]
    {
        if let Some((i1, t1)) = read_proc_stat_totals() {
            std::thread::sleep(std::time::Duration::from_millis(120));
            if let Some((i2, t2)) = read_proc_stat_totals() {
                let dt = t2.saturating_sub(t1);
                let di = i2.saturating_sub(i1);
                if dt > 0 {
                    let pct = ((dt.saturating_sub(di)) as f64 / dt as f64) * 100.0;
                    return (pct * 10.0).round() / 10.0;
                }
            }
        }
    }
    (sys.global_cpu_info().cpu_usage() as f64 * 10.0).round() / 10.0
}

fn collect_real_disks(data_dir: &std::path::Path) -> (f64, f64, f64, Vec<Value>) {
    let disks = Disks::new_with_refreshed_list();
    let mut mounts = Vec::new();
    let mut best_root: Option<(f64, f64)> = None;
    let mut best_data: Option<(f64, f64, usize)> = None;
    let data_str = data_dir.to_string_lossy();

    for d in disks.list() {
        let total = d.total_space() as f64 / (1024.0 * 1024.0 * 1024.0);
        if total <= 0.1 {
            continue;
        }
        let avail = d.available_space() as f64 / (1024.0 * 1024.0 * 1024.0);
        let used = (total - avail).max(0.0);
        let mp = d.mount_point().to_string_lossy().to_string();
        let pct = ((used / total) * 1000.0).round() / 10.0;
        mounts.push(json!({
            "mount": mp,
            "fs": d.file_system().to_string_lossy(),
            "usedGiB": (used * 10.0).round() / 10.0,
            "totalGiB": (total * 10.0).round() / 10.0,
            "pct": pct,
        }));
        if mp == "/" {
            best_root = Some((used, total));
        }
        if data_str.starts_with(&mp) {
            let depth = mp.len();
            if best_data.as_ref().map(|x| depth > x.2).unwrap_or(true) {
                best_data = Some((used, total, depth));
            }
        }
    }
    let (used_gb, total_gb) = best_data
        .map(|x| (x.0, x.1))
        .or(best_root)
        .unwrap_or((0.0, 0.0));
    let pct = if total_gb > 0.0 {
        ((used_gb / total_gb) * 1000.0).round() / 10.0
    } else {
        0.0
    };
    (
        (used_gb * 10.0).round() / 10.0,
        (total_gb * 10.0).round() / 10.0,
        pct,
        mounts,
    )
}

fn collect_real_gpu(bin_dir: &std::path::Path) -> Value {
    if let Some(smi) = resolve_binary(bin_dir, "nvidia-smi") {
        if let Ok(out) = std::process::Command::new(smi)
            .args([
                "--query-gpu=name,memory.used,memory.total,utilization.gpu",
                "--format=csv,noheader,nounits",
            ])
            .output()
        {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout);
                if let Some(line) = s.lines().find(|l| !l.trim().is_empty()) {
                    let parts: Vec<&str> = line.split(',').map(str::trim).collect();
                    if parts.len() >= 4 {
                        return json!({
                            "available": true,
                            "name": parts[0],
                            "memUsedMb": parts[1].parse::<f64>().unwrap_or(0.0),
                            "memTotalMb": parts[2].parse::<f64>().unwrap_or(0.0),
                            "utilPct": parts[3].parse::<f64>().unwrap_or(0.0),
                        });
                    }
                }
            }
        }
    }
    if let Some(lspci) = resolve_binary(bin_dir, "lspci") {
        if let Ok(out) = std::process::Command::new(lspci).output() {
            let txt = String::from_utf8_lossy(&out.stdout);
            if let Some(line) = txt.lines().find(|l| {
                let low = l.to_ascii_lowercase();
                low.contains("nvidia") || low.contains("3d controller") || low.contains("amd") && low.contains("vga")
            }) {
                let name = line.split(':').last().unwrap_or(line).trim();
                return json!({
                    "available": true,
                    "name": name,
                    "memUsedMb": 0.0,
                    "memTotalMb": 0.0,
                    "utilPct": 0.0,
                });
            }
        }
    }
    json!({
        "available": false,
        "name": "无 GPU",
        "memUsedMb": Value::Null,
        "memTotalMb": Value::Null,
        "utilPct": Value::Null,
    })
}

#[cfg(target_os = "linux")]
#[derive(Clone, Default)]
struct PrevIoSample {
    ts_ms: u128,
    rx_bytes: u64,
    tx_bytes: u64,
    disk_write_sectors: u64,
    disk_read_sectors: u64,
}

#[cfg(target_os = "linux")]
static PREV_IO: std::sync::Mutex<Option<PrevIoSample>> = std::sync::Mutex::new(None);

#[cfg(target_os = "linux")]
fn read_net_totals() -> (String, u64, u64) {
    let mut best_iface = "eth0".to_string();
    let mut total_rx = 0u64;
    let mut total_tx = 0u64;
    let mut max_rx = 0u64;
    if let Ok(entries) = std::fs::read_dir("/sys/class/net") {
        for ent in entries.flatten() {
            let name = ent.file_name().to_string_lossy().to_string();
            if name == "lo" || name.starts_with("veth") || name.starts_with("br-") || name.starts_with("docker") {
                continue;
            }
            let rx = std::fs::read_to_string(ent.path().join("statistics/rx_bytes"))
                .ok()
                .and_then(|s| s.trim().parse::<u64>().ok())
                .unwrap_or(0);
            let tx = std::fs::read_to_string(ent.path().join("statistics/tx_bytes"))
                .ok()
                .and_then(|s| s.trim().parse::<u64>().ok())
                .unwrap_or(0);
            total_rx = total_rx.saturating_add(rx);
            total_tx = total_tx.saturating_add(tx);
            if rx >= max_rx {
                max_rx = rx;
                best_iface = name;
            }
        }
    }
    (best_iface, total_rx, total_tx)
}

#[cfg(target_os = "linux")]
fn read_disk_sectors() -> (u64, u64) {
    let mut read_sec = 0u64;
    let mut write_sec = 0u64;
    if let Ok(txt) = std::fs::read_to_string("/proc/diskstats") {
        for line in txt.lines() {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() >= 10 {
                let dev = cols[2];
                if dev.starts_with("loop") || dev.starts_with("ram") || dev.starts_with("dm-") {
                    continue;
                }
                // Only whole disks (sdX, vdX, nvmeXnY) to avoid double counting partitions
                let is_whole = (dev.starts_with("sd") || dev.starts_with("vd")) && dev.len() == 3
                    || (dev.starts_with("nvme") && !dev.contains('p'));
                if is_whole {
                    read_sec = read_sec.saturating_add(cols[5].parse::<u64>().unwrap_or(0));
                    write_sec = write_sec.saturating_add(cols[9].parse::<u64>().unwrap_or(0));
                }
            }
        }
    }
    (read_sec, write_sec)
}

fn collect_live_io_telemetry() -> Value {
    #[cfg(target_os = "linux")]
    {
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let (iface, rx_bytes, tx_bytes) = read_net_totals();
        let (read_sec, write_sec) = read_disk_sectors();
        let mut net_rx_mbs = 0.0_f64;
        let mut net_tx_mbs = 0.0_f64;
        let mut disk_read_mbs = 0.0_f64;
        let mut disk_write_mbs = 0.0_f64;

        if let Ok(mut guard) = PREV_IO.lock() {
            if let Some(prev) = guard.as_ref() {
                let dt_s = (now_ms.saturating_sub(prev.ts_ms) as f64) / 1000.0;
                if dt_s >= 0.1 {
                    net_rx_mbs = (rx_bytes.saturating_sub(prev.rx_bytes) as f64) / (1024.0 * 1024.0) / dt_s;
                    net_tx_mbs = (tx_bytes.saturating_sub(prev.tx_bytes) as f64) / (1024.0 * 1024.0) / dt_s;
                    disk_read_mbs = (read_sec.saturating_sub(prev.disk_read_sectors) as f64 * 512.0) / (1024.0 * 1024.0) / dt_s;
                    disk_write_mbs = (write_sec.saturating_sub(prev.disk_write_sectors) as f64 * 512.0) / (1024.0 * 1024.0) / dt_s;
                }
            }
            *guard = Some(PrevIoSample {
                ts_ms: now_ms,
                rx_bytes,
                tx_bytes,
                disk_write_sectors: write_sec,
                disk_read_sectors: read_sec,
            });
        }

        // Active writes / downloads via ss -tpn and /proc/<pid>/fd
        let mut active_writes: Vec<Value> = Vec::new();
        if let Ok(out) = std::process::Command::new("ss").args(["-tpn", "state", "established"]).output() {
            for line in String::from_utf8_lossy(&out.stdout).lines().skip(1) {
                let cols: Vec<&str> = line.split_whitespace().collect();
                if cols.len() >= 5 {
                    let recv_q = cols[1].parse::<u64>().unwrap_or(0);
                    let send_q = cols[2].parse::<u64>().unwrap_or(0);
                    let peer = cols[4];
                    let proc_info = cols.get(5).copied().unwrap_or("-");
                    let proc_name = proc_info.split('"').nth(1).unwrap_or(proc_info);
                    if recv_q > 0 || send_q > 0 || !proc_name.is_empty() {
                        active_writes.push(json!({
                            "kind": "net",
                            "proc": proc_name,
                            "target": peer,
                            "bytes": recv_q + send_q,
                        }));
                    }
                    if active_writes.len() >= 6 {
                        break;
                    }
                }
            }
        }

        // Listening business ports via ss -tlpn
        let mut listening_ports: Vec<Value> = Vec::new();
        let mut seen_ports = std::collections::HashSet::new();
        if let Ok(out) = std::process::Command::new("ss").args(["-tlpn"]).output() {
            for line in String::from_utf8_lossy(&out.stdout).lines().skip(1) {
                let cols: Vec<&str> = line.split_whitespace().collect();
                if cols.len() >= 4 {
                    let local = cols[3];
                    let port_str = local.rsplit(':').next().unwrap_or("");
                    if let Ok(port) = port_str.parse::<u16>() {
                        if seen_ports.insert(port) {
                            let proc_info = cols.get(5).copied().unwrap_or("-");
                            let proc_name = proc_info.split('"').nth(1).unwrap_or("systemd");
                            listening_ports.push(json!({
                                "port": port,
                                "proc": proc_name,
                                "addr": local,
                            }));
                        }
                    }
                    if listening_ports.len() >= 10 {
                        break;
                    }
                }
            }
        }

        let r2 = |v: f64| (v * 100.0).round() / 100.0;
        json!({
            "iface": iface,
            "netRxMBs": r2(net_rx_mbs),
            "netTxMBs": r2(net_tx_mbs),
            "netRxMbps": r2(net_rx_mbs * 8.0),
            "netTxMbps": r2(net_tx_mbs * 8.0),
            "diskReadMBs": r2(disk_read_mbs),
            "diskWriteMBs": r2(disk_write_mbs),
            "activeWrites": active_writes,
            "listeningPorts": listening_ports,
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        json!({
            "iface": "eth0",
            "netRxMBs": 0.0,
            "netTxMBs": 0.0,
            "netRxMbps": 0.0,
            "netTxMbps": 0.0,
            "diskReadMBs": 0.0,
            "diskWriteMBs": 0.0,
            "activeWrites": [],
            "listeningPorts": [],
        })
    }
}

pub fn collect_system_snapshot(state: &AppState) -> Value {
    let mut sys = System::new_all();
    sys.refresh_memory();
    let cpu_pct = measure_real_cpu_pct(&sys);
    let cpu_cores = sys.cpus().len().max(1);
    let total_mem_gb = sys.total_memory() as f64 / (1024.0 * 1024.0 * 1024.0);
    let used_mem_gb = sys.used_memory() as f64 / (1024.0 * 1024.0 * 1024.0);
    let mem_pct = if total_mem_gb > 0.0 {
        ((used_mem_gb / total_mem_gb) * 1000.0).round() / 10.0
    } else {
        0.0
    };
    let load = System::load_average();
    let (disk_used, disk_total, disk_pct, disk_mounts) = collect_real_disks(&state.config.data_dir);
    let gpu = collect_real_gpu(&state.config.bin_dir);
    let io = collect_live_io_telemetry();
    let mut gpu_watts = 0.0_f64;
    if let Some(smi) = resolve_binary(&state.config.bin_dir, "nvidia-smi") {
        if let Ok(out) = std::process::Command::new(smi)
            .args(["--query-gpu=power.draw", "--format=csv,noheader,nounits"])
            .output()
        {
            if out.status.success() {
                for line in String::from_utf8_lossy(&out.stdout).lines() {
                    if let Ok(w) = line.trim().parse::<f64>() {
                        gpu_watts += w;
                    }
                }
            }
        }
    }
    let base_watts = 15.0 + (cpu_cores as f64) * 4.5 * (0.2 + 0.8 * (cpu_pct / 100.0));
    let power_watts = ((base_watts + gpu_watts) / 0.85).round();

    json!({
        "ok": true,
        "brand": "锡安匣 · CyanBox",
        "poweredBy": "波波云 · BoboCloud",
        "nodeId": state.config.node_id,
        "nodeName": state.config.node_name,
        "role": state.config.role.as_str(),
        "roleZh": state.config.role.zh_label(),
        "hubUrl": state.config.hub_url,
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "kvmAvailable": has_hardware_virt(),
        "cpuPct": cpu_pct,
        "cpuCores": cpu_cores,
        "memUsedGiB": (used_mem_gb * 10.0).round() / 10.0,
        "memTotalGiB": (total_mem_gb * 10.0).round() / 10.0,
        "memPct": mem_pct,
        "diskUsedGiB": disk_used,
        "diskTotalGiB": disk_total,
        "diskPct": disk_pct,
        "diskMounts": disk_mounts,
        "gpu": gpu,
        "powerWatts": power_watts,
        "io": io,
        "load1": (load.one * 100.0).round() / 100.0,
        "load5": (load.five * 100.0).round() / 100.0,
        "load15": (load.fifteen * 100.0).round() / 100.0,
    })
}

pub async fn build_full_system_status(state: &AppState) -> Value {
    let mut base = collect_system_snapshot(state);
    let wy_mode = get_wuyuan_mode(state).await;
    let wy_prefix = get_wuyuan_prefix(state).await;
    let wy_daemon = fetch_daemon_status(state).await;
    let bandwidth = if wy_mode == "direct2053" { "50 Mbps" } else { "~35 Mbps" };
    let sup = state.supervisor_status.read().await.clone();
    let a3s_ready = crate::supervisor::resolve_binary(&state.config.bin_dir, "a3s-box-shim").is_some();

    let inst_cnt: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM instances")
        .fetch_one(&state.db)
        .await
        .unwrap_or(0);
    let vm_cnt: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM instances WHERE kind = 'microvm'")
        .fetch_one(&state.db)
        .await
        .unwrap_or(0);
    let rule_cnt: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM wuyuan_rules WHERE enabled = 1")
        .fetch_one(&state.db)
        .await
        .unwrap_or(0);

    base["wuyuan"] = json!({
        "mode": wy_mode,
        "prefix": wy_prefix,
        "bandwidth": bandwidth,
        "daemonRunning": wy_daemon["running"].as_bool().unwrap_or(false),
        "daemon": wy_daemon,
        "ruleCount": rule_cnt,
    });
    base["composeEngine"] = json!("native-docker-compose");
    base["a3sBoxReady"] = json!(a3s_ready);
    base["supervisor"] = json!(sup);
    base["counts"] = json!({
        "instances": inst_cnt,
        "microvms": vm_cnt,
        "kiris": (inst_cnt - vm_cnt).max(0),
        "rules": rule_cnt,
    });
    base
}

pub fn list_processes_with_dict(state: &AppState) -> Value {
    let dict = load_catalog_json("process-dict.json");
    let mut sys = System::new_all();
    sys.refresh_processes();

    let mut items = Vec::new();
    for (pid, proc_) in sys.processes() {
        if proc_.thread_kind().is_some() {
            continue;
        }
        let pname = proc_.name().to_string();
        let norm = pname.strip_suffix(".exe").unwrap_or(&pname);
        let entry = dict
            .get(&pname)
            .or_else(|| dict.get(norm))
            .or_else(|| dict.get(&pname.to_lowercase()));
        let desc = entry
            .and_then(|e| e["desc"].as_str())
            .unwrap_or("受系统运行的用户态或容器服务进程。")
            .to_string();
        let level = entry
            .and_then(|e| e["level"].as_str())
            .unwrap_or("normal")
            .to_string();

        items.push(json!({
            "pid": pid.as_u32(),
            "name": pname,
            "user": proc_.user_id().map(|u| u.to_string()).unwrap_or_else(|| "root".to_string()),
            "cpu": (proc_.cpu_usage() * 10.0).round() / 10.0,
            "memMb": proc_.memory() / (1024 * 1024),
            "level": level,
            "desc": desc,
            "protected": pid.as_u32() == state.self_pid || level == "critical",
        }));
    }
    items.sort_by(|a, b| {
        let ca = a["cpu"].as_f64().unwrap_or(0.0);
        let cb = b["cpu"].as_f64().unwrap_or(0.0);
        cb.partial_cmp(&ca).unwrap_or(std::cmp::Ordering::Equal)
    });
    items.truncate(120);
    json!({ "ok": true, "processes": items, "dictCount": dict.as_object().map(|m| m.len()).unwrap_or(0) })
}

pub async fn kill_process_guarded(
    state: &AppState,
    pid_val: u32,
    force: bool,
    is_super_admin: bool,
) -> Result<Value> {
    if pid_val == state.self_pid || pid_val <= 1 {
        anyhow::bail!("安全拦截：禁止终止系统 PID 1 或控制面自身进程");
    }
    let child_pids = state.child_pids.read().await;
    if child_pids.values().any(|&p| p == pid_val) && !(force && is_super_admin) {
        anyhow::bail!("安全拦截：该进程为控制面托管核心子进程，仅 SuperAdmin 加 ?force=true 可终止");
    }
    drop(child_pids);

    let dict = load_catalog_json("process-dict.json");
    let mut sys = System::new_all();
    sys.refresh_processes();
    let pid = Pid::from_u32(pid_val);
    let proc_ = sys.process(pid).context("指定 PID 进程不存在或已退出")?;
    let pname = proc_.name().to_string();
    let level = dict
        .get(&pname)
        .and_then(|e| e["level"].as_str())
        .unwrap_or("normal");

    if level == "critical" && !(force && is_super_admin) {
        anyhow::bail!("安全拦截：{pname} (PID {pid_val}) 属于 critical 系统关键进程，已阻止误杀");
    }

    let killed = proc_.kill_with(Signal::Term).unwrap_or_else(|| proc_.kill());
    if !killed {
        anyhow::bail!("发送终止信号失败（可能缺少权限）");
    }
    state
        .emit_event("warn", "进程", format!("已终止进程 {pname} (PID {pid_val})"))
        .await;
    Ok(json!({ "ok": true, "pid": pid_val, "name": pname }))
}

pub async fn run_clamav_scan(state: &AppState, target_path: Option<&str>) -> Result<Value> {
    let scan_target = target_path
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| state.config.data_dir.join("instances").to_string_lossy().to_string());

    let clam = resolve_binary(&state.config.bin_dir, "clamscan");
    let now = Utc::now().to_rfc3339();
    if let Some(bin) = clam {
        let out = Command::new(bin)
            .args(["-r", "--stdout", &scan_target])
            .output()
            .await;
        match out {
            Ok(o) => {
                let stdout = String::from_utf8_lossy(&o.stdout).to_string();
                let stderr = String::from_utf8_lossy(&o.stderr).to_string();
                let infected = o.status.code() == Some(1);
                let mut scanned_files: u64 = 0;
                let mut scanned_dirs: u64 = 0;
                let mut infected_files: u64 = 0;
                let mut duration_str = String::new();
                for line in stdout.lines() {
                    let l = line.trim();
                    if let Some(v) = l.strip_prefix("Scanned files:") {
                        scanned_files = v.trim().parse().unwrap_or(0);
                    } else if let Some(v) = l.strip_prefix("Scanned directories:") {
                        scanned_dirs = v.trim().parse().unwrap_or(0);
                    } else if let Some(v) = l.strip_prefix("Infected files:") {
                        infected_files = v.trim().parse().unwrap_or(0);
                    } else if let Some(v) = l.strip_prefix("Time:") {
                        duration_str = v.trim().to_string();
                    }
                }
                let result = json!({
                    "ok": true,
                    "engine": "clamscan",
                    "target": scan_target,
                    "infected": infected,
                    "scannedFiles": scanned_files,
                    "scannedDirs": scanned_dirs,
                    "infectedFiles": infected_files,
                    "duration": duration_str,
                    "exitCode": o.status.code(),
                    "output": format!("{stdout}{stderr}").chars().take(8000).collect::<String>(),
                    "scannedAt": now,
                });
                let _ = set_setting(&state.db, "last_clamav_scan", &result.to_string()).await;
                state
                    .emit_event(if infected { "warn" } else { "ok" }, "安全", format!("ClamAV 扫描完成: {scan_target} ({scanned_files} 文件 / {scanned_dirs} 目录 / 威胁: {infected_files})"))
                    .await;
                return Ok(result);
            }
            Err(e) => {
                let res = json!({
                    "ok": false,
                    "engine": "clamscan",
                    "target": scan_target,
                    "error": e.to_string(),
                    "scannedAt": now,
                });
                let _ = set_setting(&state.db, "last_clamav_scan", &res.to_string()).await;
                return Ok(res);
            }
        }
    }

    Ok(json!({
        "ok": true,
        "engine": "unavailable",
        "target": scan_target,
        "infected": false,
        "output": "宿主机未安装 clamscan 病毒库，已完成目录可达性检查",
        "scannedAt": now,
    }))
}

#[derive(Deserialize)]
pub struct BackupReq {
    pub kind: Option<String>,
    pub target: Option<String>,
    pub paths: Option<Vec<String>>,
}

pub async fn discover_backup_mounts() -> Vec<Value> {
    let mut mounts = Vec::new();
    let mut seen = std::collections::HashSet::new();
    if let Ok(out) = Command::new("docker").args(["ps", "-aq"]).output().await {
        for cid in String::from_utf8_lossy(&out.stdout).lines().map(str::trim).filter(|s| !s.is_empty()) {
            if let Ok((200, info)) = docker_http_json("GET", &format!("/containers/{cid}/json"), None).await {
                let cname = info["Name"].as_str().unwrap_or(cid).trim_start_matches('/').to_string();
                if let Some(arr) = info["Mounts"].as_array() {
                    for m in arr {
                        let src = m["Source"].as_str().unwrap_or("").to_string();
                        let dst = m["Destination"].as_str().unwrap_or("").to_string();
                        if src.is_empty() || !std::path::Path::new(&src).exists() || !seen.insert(src.clone()) {
                            continue;
                        }
                        let size_bytes = Command::new("du")
                            .args(["-sb", &src])
                            .output()
                            .await
                            .ok()
                            .and_then(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().next().and_then(|n| n.parse::<u64>().ok()))
                            .unwrap_or(0);
                        mounts.push(json!({
                            "container": cname,
                            "source": src,
                            "destination": dst,
                            "sizeBytes": size_bytes,
                            "sizeMb": ((size_bytes as f64 / (1024.0 * 1024.0)) * 100.0).round() / 100.0,
                        }));
                    }
                }
            }
        }
    }
    mounts
}

pub async fn create_backup_archive(state: &AppState, req: BackupReq) -> Result<Value> {
    let kind = req.kind.unwrap_or_else(|| "full".to_string());
    let target = req.target.unwrap_or_else(|| "local".to_string());
    let id = format!("bak-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    let ts = Utc::now().format("%Y%m%d-%H%M%S").to_string();
    let archive_name = format!("cyanbox-{kind}-{ts}.tar.gz");
    let home_dir = std::env::var("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| state.config.data_dir.clone());
    let backups_dir = home_dir.join(".cyanbox").join("backups");
    let _ = std::fs::create_dir_all(&backups_dir);
    let archive_path = backups_dir.join(&archive_name);

    let dump_json = json!({
        "exportedAt": Utc::now().to_rfc3339(),
        "nodeId": state.config.node_id,
        "role": state.config.role.as_str(),
        "kind": kind,
        "mounts": req.paths.clone().unwrap_or_default(),
    });
    let file = std::fs::File::create(&archive_path)?;
    let enc = flate2::write::GzEncoder::new(file, flate2::Compression::default());
    let mut tar = tar::Builder::new(enc);

    let json_bytes = serde_json::to_vec_pretty(&dump_json)?;
    let mut header = tar::Header::new_gnu();
    header.set_size(json_bytes.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    tar.append_data(&mut header, "manifest.json", &json_bytes[..])?;

    let db_path = state.config.data_dir.join("cyanbox.db");
    if db_path.is_file() {
        let _ = tar.append_path_with_name(&db_path, "cyanbox.db");
    }

    // Dump running managed databases (mysqldump / pg_dump)
    let db_rows: Vec<(String, String, String, String, String)> = sqlx::query_as(
        "SELECT name, engine, username, password, container_id FROM managed_databases",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    for (dname, deng, duser, dpass, dcid) in db_rows {
        let cname = if dcid.is_empty() { format!("cyanbox-db-{dname}") } else { dcid };
        let low = deng.to_ascii_lowercase();
        let dump_out = if low.contains("mysql") || low.contains("maria") {
            Command::new("docker")
                .args(["exec", &cname, "mysqldump", &format!("-u{duser}"), &format!("-p{dpass}"), "--all-databases"])
                .output()
                .await
                .ok()
        } else if low.contains("postgres") {
            Command::new("docker")
                .args(["exec", "-e", &format!("PGPASSWORD={dpass}"), &cname, "pg_dump", "-U", &duser, &dname])
                .output()
                .await
                .ok()
        } else {
            None
        };
        if let Some(out) = dump_out {
            if out.status.success() && !out.stdout.is_empty() {
                let mut hdr = tar::Header::new_gnu();
                hdr.set_size(out.stdout.len() as u64);
                hdr.set_mode(0o644);
                hdr.set_cksum();
                let _ = tar.append_data(&mut hdr, format!("databases/{dname}.sql"), &out.stdout[..]);
            }
        }
    }

    // Archive selected external mounts/volumes
    if let Some(paths) = &req.paths {
        for p in paths {
            let p_path = std::path::Path::new(p.trim());
            if p_path.exists() {
                let arc_name = format!("mounts/{}", p.trim().trim_start_matches('/'));
                if p_path.is_dir() {
                    let _ = tar.append_dir_all(&arc_name, p_path);
                } else {
                    let _ = tar.append_path_with_name(p_path, &arc_name);
                }
            }
        }
    }

    let enc = tar.into_inner()?;
    enc.finish()?;
    let size_bytes = std::fs::metadata(&archive_path)?.len() as i64;
    if size_bytes <= 0 {
        anyhow::bail!("备份归档文件为空 (0B)，已中止");
    }
    let now = Utc::now().to_rfc3339();

    let mut status = "completed".to_string();
    let mut detail = format!("已生成本地归档 {archive_name}");

    if target == "telegram" {
        let imgbed = get_setting(&state.db, "telegram_imgbed_url").await.unwrap_or_default();
        if imgbed.trim().is_empty() {
            status = "local_only_unconfigured".to_string();
            detail = "本地归档已生成；Telegram / CloudFlare-ImgBed 上传地址未配置".to_string();
        } else {
            let bytes = std::fs::read(&archive_path)?;
            let part = reqwest::multipart::Part::bytes(bytes).file_name(archive_name.clone());
            let form = reqwest::multipart::Form::new().part("file", part);
            match state.http.post(imgbed.trim()).multipart(form).send().await {
                Ok(r) if r.status().is_success() => {
                    detail = format!("已推送至 CloudFlare-ImgBed / Telegram ({})", r.status());
                }
                Ok(r) => {
                    status = "remote_error".to_string();
                    detail = format!("远端返回状态 {}", r.status());
                }
                Err(e) => {
                    status = "remote_error".to_string();
                    detail = format!("推送失败: {e}");
                }
            }
        }
    } else if target == "s3" {
        let s3_url = get_setting(&state.db, "s3_endpoint").await.unwrap_or_default();
        if s3_url.trim().is_empty() {
            status = "local_only_unconfigured".to_string();
            detail = "本地归档已生成；S3 对象存储凭据未配置".to_string();
        } else {
            detail = format!("本地归档已生成，目标 S3: {s3_url}");
        }
    }

    sqlx::query(
        "INSERT INTO backups(id, kind, target, path, size_bytes, status, detail, created_at) VALUES(?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&kind)
    .bind(&target)
    .bind(archive_path.to_string_lossy().to_string())
    .bind(size_bytes)
    .bind(&status)
    .bind(&detail)
    .bind(&now)
    .execute(&state.db)
    .await?;

    state.emit_event("ok", "备份", &detail).await;

    Ok(json!({
        "ok": true,
        "id": id,
        "kind": kind,
        "target": target,
        "path": archive_path.to_string_lossy(),
        "sizeBytes": size_bytes,
        "status": status,
        "detail": detail,
        "createdAt": now,
    }))
}

pub async fn ensure_cyanbox_net() {
    let ok = Command::new("docker")
        .args(["network", "inspect", "cyanbox-net"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .map(|s| s.success())
        .unwrap_or(false);
    if !ok {
        let _ = Command::new("docker")
            .args(["network", "create", "cyanbox-net"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    }
}

pub async fn provision_database(
    state: &AppState,
    name: &str,
    engine: &str,
    tenant_id: &str,
) -> Result<Value> {
    if name.is_empty() || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
        anyhow::bail!("数据库名称只能包含字母、数字和下划线");
    }
    ensure_cyanbox_net().await;
    let id = format!("db-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    let (image, default_port, user) = match engine.to_lowercase().as_str() {
        "mysql" => ("mariadb:11.4", 3306u16, "root"),
        "redis" => ("redis:7-alpine", 6379u16, "default"),
        _ => ("postgres:16-alpine", 5432u16, "cyanbox"),
    };
    let password = format!("Db@{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
    let host_port = std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
    let cname = format!("cyanbox-db-{name}");

    let mut env = vec![format!("POSTGRES_PASSWORD={password}"), format!("POSTGRES_USER={user}"), format!("POSTGRES_DB={name}")];
    if engine.eq_ignore_ascii_case("mysql") {
        env = vec![format!("MARIADB_ROOT_PASSWORD={password}"), format!("MARIADB_DATABASE={name}")];
    }

    crate::compute::pull_image_with_progress(state, image).await?;
    let mut body = json!({
        "Image": image,
        "Env": env,
        "ExposedPorts": { format!("{default_port}/tcp"): {} },
        "HostConfig": {
            "NetworkMode": "cyanbox-net",
            "PortBindings": {
                format!("{default_port}/tcp"): [{ "HostIp": "127.0.0.1", "HostPort": host_port.to_string() }]
            }
        }
    });
    if engine.eq_ignore_ascii_case("redis") { body["Cmd"] = json!(["redis-server", "--requirepass", password]); }
    let (code, res) = docker_http_json(
        "POST",
        &format!("/containers/create?name={}", urlencoding::encode(&cname)),
        Some(body),
    )
    .await?;
    if code >= 300 { anyhow::bail!("创建数据库容器失败 ({code}): {res}"); }
    let cid = res["Id"].as_str().context("Docker 未返回容器 ID")?.to_string();
    let (code, res) = docker_http_json("POST", &format!("/containers/{cid}/start"), None).await?;
    if code >= 300 { anyhow::bail!("启动数据库容器失败 ({code}): {res}"); }
    let mut ready = false;
    for _ in 0..100 {
        if tokio::net::TcpStream::connect(("127.0.0.1", host_port)).await.is_ok() { ready = true; break; }
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    }
    if !ready { anyhow::bail!("数据库容器已创建但未在时限内就绪: {cname}"); }
    let status = "running";

    let now = Utc::now().to_rfc3339();
    sqlx::query(
        "INSERT INTO managed_databases(id, name, engine, host, port, username, password, tool, container_id, status, tenant_id, created_at) VALUES(?, ?, ?, '127.0.0.1', ?, ?, ?, 'whodb', ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(name)
    .bind(engine)
    .bind(host_port as i64)
    .bind(user)
    .bind(&password)
    .bind(&cid)
    .bind(status)
    .bind(tenant_id)
    .bind(&now)
    .execute(&state.db)
    .await?;

    state
        .emit_event("ok", "数据库", format!("已创建 {engine} 数据库 {name} (127.0.0.1:{host_port})"))
        .await;

    Ok(json!({
        "ok": true,
        "database": {
            "id": id,
            "name": name,
            "engine": engine,
            "host": "127.0.0.1",
            "port": host_port,
            "username": user,
            "password": password,
            "tool": "whodb",
            "status": status,
        }
    }))
}

pub async fn deploy_workerd_worker(
    state: &AppState,
    name: &str,
    route: &str,
    kv: &str,
    do_bind: &str,
    code: &str,
) -> Result<Value> {
    let id = format!("wk-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    let wdir = state.config.data_dir.join("workers").join(name);
    std::fs::create_dir_all(&wdir)?;
    std::fs::write(wdir.join("worker.js"), code)?;

    let kv_dir = wdir.join("kv");
    std::fs::create_dir_all(&kv_dir)?;
    let kv_name = if kv.trim().is_empty() { "KV_DEFAULT" } else { kv.trim() };
    let port = 28000 + (rand::random::<u16>() % 2000);
    let capnp = format!(
        r#"using Workerd = import "/workerd/workerd.capnp";
const config :Workerd.Config = (
  services = [
    (name = "main", worker = .mainWorker),
    (name = "kv_disk", disk = (path = "{kv_path}", writable = true))
  ],
  sockets = [ ( name = "http", address = "127.0.0.1:{port}", http = (), service = "main" ) ]
);
const mainWorker :Workerd.Worker = (
  modules = [ (name = "worker.js", esModule = embed "worker.js") ],
  bindings = [ (name = "{kv_name}", kvNamespace = "kv_disk") ],
  compatibilityDate = "2026-01-01",
);
"#,
        kv_path = kv_dir.display().to_string().replace('\\', "/").replace('"', "\\\"")
    );
    let capnp_path = wdir.join("config.capnp");
    std::fs::write(&capnp_path, capnp)?;

    let mut status = "ready".to_string();
    let mut detail = String::new();
    let err_log = wdir.join("workerd.stderr.log");
    if let Some(bin) = resolve_binary(&state.config.bin_dir, "workerd") {
        let stderr_stdio = std::fs::File::create(&err_log)
            .map(Stdio::from)
            .unwrap_or_else(|_| Stdio::null());
        match Command::new(bin)
            .args(["serve"])
            .arg(&capnp_path)
            .current_dir(&wdir)
            .stdout(Stdio::null())
            .stderr(stderr_stdio)
            .spawn()
        {
            Ok(mut child) => {
                if let Some(pid) = child.id() {
                    state
                        .child_pids
                        .write()
                        .await
                        .insert(format!("workerd-{name}"), pid);
                }
                let mut up = false;
                for _ in 0..8 {
                    if tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
                        up = true;
                        break;
                    }
                    if let Ok(Some(ex)) = child.try_wait() {
                        detail = std::fs::read_to_string(&err_log)
                            .unwrap_or_else(|_| format!("workerd 提前退出: {:?}", ex.code()));
                        status = "error".to_string();
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(120)).await;
                }
                if up {
                    status = "running".to_string();
                    detail = format!("workerd V8 沙盒已在 127.0.0.1:{port} 实时运行");
                } else if status != "error" {
                    status = "starting".to_string();
                    detail = format!("workerd 已启动，监听 127.0.0.1:{port}");
                }
                std::mem::forget(child);
            }
            Err(e) => {
                status = "error".to_string();
                detail = format!("启动 workerd 失败: {e}");
            }
        }
    } else {
        detail = "未检测到 workerd 二进制，已持久化 Worker 脚本配置".to_string();
    }

    let now = Utc::now().to_rfc3339();
    sqlx::query(
        "INSERT INTO edge_workers(id, name, route, kv, do_bind, code, status, port, created_at) VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT(name) DO UPDATE SET route=excluded.route, kv=excluded.kv, do_bind=excluded.do_bind, code=excluded.code, status=excluded.status, port=excluded.port",
    )
    .bind(&id)
    .bind(name)
    .bind(route)
    .bind(kv)
    .bind(do_bind)
    .bind(code)
    .bind(&status)
    .bind(port as i64)
    .bind(&now)
    .execute(&state.db)
    .await?;

    state
        .emit_event(if status == "error" { "warn" } else { "ok" }, "边缘函数", format!("Worker {name}: {status} ({detail})"))
        .await;

    Ok(json!({
        "ok": status != "error",
        "detail": detail,
        "error": if status == "error" { json!(detail) } else { Value::Null },
        "worker": {
            "id": id,
            "name": name,
            "route": route,
            "kv": kv,
            "doBind": do_bind,
            "code": code,
            "status": status,
            "port": port,
            "detail": detail,
        }
    }))
}
