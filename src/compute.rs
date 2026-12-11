use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::SocketAddr;
use std::process::Stdio;

use a3s_box_sdk::{A3sBoxClient, ListBoxesOptions};
use anyhow::{anyhow, Context, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::Command;
use tracing::info;

use crate::state::AppState;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstanceDto {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub engine: String,
    pub template_id: String,
    pub image: String,
    pub status: String,
    pub ip: String,
    pub primary_port: u16,
    pub cpus: u32,
    pub memory_mib: u64,
    pub disk_mib: u64,
    pub tenant_id: String,
    pub node_id: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredPortDto {
    pub id: String,
    pub port: u16,
    #[serde(rename = "containerPort")]
    pub container_port: u16,
    #[serde(rename = "hostPort")]
    pub host_port: u16,
    pub proto: String,
    pub protocol: String,
    pub loopback: String,
    pub source: String,
    pub label: String,
    pub online: bool,
    pub policy: String,
    pub subdomain: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeTier {
    /// Bare-metal / non-nested KVM host -> native a3s-box MicroVM
    BareMetalMicroVm,
    /// Nested-virtualization host (e.g. xpbian under PVE) -> a3s-box --isolation sandbox
    NestedSandbox,
    /// Non-KVM host (e.g. remote telecom node) -> Docker engine
    DockerOnly,
}

pub fn detect_runtime_tier() -> RuntimeTier {
    #[cfg(target_os = "linux")]
    {
        if !std::path::Path::new("/dev/kvm").exists() {
            return RuntimeTier::DockerOnly;
        }
        let virt = std::process::Command::new("systemd-detect-virt")
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_ascii_lowercase())
            .unwrap_or_default();
        let cpuinfo_hv = std::fs::read_to_string("/proc/cpuinfo")
            .map(|s| s.contains("hypervisor"))
            .unwrap_or(false);
        if (!virt.is_empty() && virt != "none") || cpuinfo_hv {
            RuntimeTier::NestedSandbox
        } else {
            RuntimeTier::BareMetalMicroVm
        }
    }
    #[cfg(target_os = "windows")]
    {
        RuntimeTier::BareMetalMicroVm
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        RuntimeTier::DockerOnly
    }
}

pub async fn ensure_sandbox_cgroup_delegation() {
    #[cfg(target_os = "linux")]
    {
        let uid = std::process::Command::new("id")
            .arg("-u")
            .output()
            .ok()
            .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<u32>().ok())
            .unwrap_or(1000);
        let user_cg = format!("/sys/fs/cgroup/user.slice/user-{uid}.slice/user@{uid}.service");
        let delegated = format!("{user_cg}/a3s-box-delegated");
        let _ = tokio::fs::create_dir_all(&delegated).await;
        let _ = tokio::fs::write(format!("{user_cg}/cgroup.subtree_control"), "+cpuset +cpu +io +memory +pids\n").await;
        let _ = tokio::fs::write(format!("{delegated}/cgroup.subtree_control"), "+cpuset +cpu +io +memory +pids\n").await;
    }
}

fn apply_sidecar_env(cmd: &mut Command, bin_dir: Option<&std::path::Path>) {
    let sys_launcher = std::path::Path::new("/usr/local/libexec/a3s-box-sandbox-oci-launcher");
    if sys_launcher.is_file() {
        cmd.env("A3S_BOX_SANDBOX_LAUNCHER", sys_launcher);
    } else {
        cmd.env_remove("A3S_BOX_SANDBOX_LAUNCHER");
    }
    if let Some(dir) = bin_dir {
        let dir_str = dir.to_string_lossy().to_string();
        let sep = if cfg!(target_os = "windows") { ";" } else { ":" };
        let cur_path = std::env::var("PATH").unwrap_or_default();
        let next_path = if cur_path.is_empty() { dir_str.clone() } else { format!("{dir_str}{sep}{cur_path}") };
        cmd.env("PATH", next_path);
        #[cfg(target_os = "linux")]
        {
            let cur_ld = std::env::var("LD_LIBRARY_PATH").unwrap_or_default();
            let next_ld = if cur_ld.is_empty() { dir_str } else { format!("{dir_str}:{cur_ld}") };
            cmd.env("LD_LIBRARY_PATH", next_ld);
        }
    }
}

pub async fn resolve_docker_container_name(state: &AppState, inst_name: &str) -> String {
    if let Ok(Some(rt_ref)) = sqlx::query_scalar::<_, String>(
        "SELECT COALESCE(runtime_ref, '') FROM instances WHERE name = ?",
    )
    .bind(inst_name)
    .fetch_optional(&state.db)
    .await
    {
        let r = rt_ref.trim();
        if !r.is_empty() && !r.contains('-') {
            if let Ok((200, _)) = docker_http_json("GET", &format!("/containers/{}/json", urlencoding::encode(r)), None).await {
                return r.to_string();
            }
        } else if !r.is_empty() {
            if let Ok((200, _)) = docker_http_json("GET", &format!("/containers/{}/json", urlencoding::encode(r)), None).await {
                return r.to_string();
            }
        }
    }
    if let Ok((200, _)) = docker_http_json("GET", &format!("/containers/{}/json", urlencoding::encode(inst_name)), None).await {
        return inst_name.to_string();
    }
    let prefixed = format!("cyanbox-{inst_name}");
    if let Ok((200, _)) = docker_http_json("GET", &format!("/containers/{}/json", urlencoding::encode(&prefixed)), None).await {
        return prefixed;
    }
    inst_name.to_string()
}

pub async fn ensure_tenant_bridge_net() {
    let ok = Command::new("docker")
        .args(["network", "inspect", "cyanbox-tenant-br0"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .map(|s| s.success())
        .unwrap_or(false);
    if !ok {
        let _ = Command::new("docker")
            .args([
                "network", "create", "--driver", "bridge",
                "--opt", "com.docker.network.bridge.enable_icc=false",
                "--opt", "com.docker.network.bridge.name=cyanbox-tenant-br0",
                "cyanbox-tenant-br0",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    }
    #[cfg(target_os = "linux")]
    {
        for cidr in ["10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16"] {
            let chk = Command::new("iptables")
                .args(["-C", "DOCKER-USER", "-i", "cyanbox-tenant-br0", "-d", cidr, "-m", "conntrack", "--ctstate", "NEW", "-j", "DROP"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .await
                .map(|s| s.success())
                .unwrap_or(false);
            if !chk {
                let _ = Command::new("iptables")
                    .args(["-I", "DOCKER-USER", "-i", "cyanbox-tenant-br0", "-d", cidr, "-m", "conntrack", "--ctstate", "NEW", "-j", "DROP"])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .await;
            }
        }
    }
}

pub fn has_hardware_virt() -> bool {
    detect_runtime_tier() != RuntimeTier::DockerOnly
}

pub fn a3s_box_client(data_dir: &std::path::Path) -> Option<A3sBoxClient> {
    let box_home = data_dir.join("a3s-box");
    std::fs::create_dir_all(&box_home).ok();
    Some(A3sBoxClient::from_home(&box_home))
}

/// Query Docker Engine HTTP API over /var/run/docker.sock (Linux) or TCP fallback.
pub async fn docker_http_json(method: &str, path: &str, body: Option<Value>) -> Result<(u16, Value)> {
    #[cfg(unix)]
    {
        use tokio::net::UnixStream;
        let sock_path = std::env::var("DOCKER_HOST")
            .ok()
            .and_then(|s| s.strip_prefix("unix://").map(str::to_string))
            .unwrap_or_else(|| "/var/run/docker.sock".to_string());
        let mut stream = UnixStream::connect(&sock_path)
            .await
            .with_context(|| format!("连接容器引擎 Socket 失败: {sock_path}"))?;

        let body_str = body.map(|v| v.to_string()).unwrap_or_default();
        let req_raw = if body_str.is_empty() {
            format!("{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        } else {
            format!(
                "{method} {path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body_str.len(),
                body_str
            )
        };
        stream.write_all(req_raw.as_bytes()).await?;
        let mut resp_bytes = Vec::new();
        stream.read_to_end(&mut resp_bytes).await?;
        let resp_str = String::from_utf8_lossy(&resp_bytes);
        let (head, raw_body) = resp_str
            .split_once("\r\n\r\n")
            .unwrap_or((resp_str.as_ref(), ""));
        let status = head
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|c| c.parse::<u16>().ok())
            .unwrap_or(500);
        // Handle chunked encoding if present
        let decoded_body = if head.to_ascii_lowercase().contains("transfer-encoding: chunked") {
            decode_chunked(raw_body)
        } else {
            raw_body.to_string()
        };
        let parsed = serde_json::from_str::<Value>(&decoded_body)
            .unwrap_or_else(|_| json!({ "raw": decoded_body.trim() }));
        Ok((status, parsed))
    }
    #[cfg(not(unix))]
    {
        let client = reqwest::Client::new();
        let url = format!("http://127.0.0.1:2375{path}");
        let mut req = match method {
            "POST" => client.post(&url),
            "DELETE" => client.delete(&url),
            _ => client.get(&url),
        };
        if let Some(b) = body {
            req = req.json(&b);
        }
        let resp = req.send().await?;
        let status = resp.status().as_u16();
        let val = resp.json::<Value>().await.unwrap_or(Value::Null);
        Ok((status, val))
    }
}

fn decode_chunked(input: &str) -> String {
    let mut out = String::new();
    let mut rest = input;
    loop {
        let Some((len_line, after)) = rest.split_once("\r\n") else {
            break;
        };
        let len_hex = len_line.split(';').next().unwrap_or("").trim();
        let Ok(len) = usize::from_str_radix(len_hex, 16) else {
            break;
        };
        if len == 0 {
            break;
        }
        if after.len() < len {
            out.push_str(after);
            break;
        }
        out.push_str(&after[..len]);
        rest = after[len..].strip_prefix("\r\n").unwrap_or(&after[len..]);
    }
    out
}

pub async fn create_and_start_instance(
    state: &AppState,
    name: &str,
    template_id: &str,
    requested_kind: Option<&str>,
    requested_image: Option<&str>,
    tenant_id: &str,
    custom_ports: Vec<u16>,
) -> Result<InstanceDto> {
    create_and_start_instance_ext(
        state,
        name,
        template_id,
        requested_kind,
        requested_image,
        tenant_id,
        custom_ports,
        HashMap::new(),
        Vec::new(),
    )
    .await
}

pub async fn create_and_start_instance_ext(
    state: &AppState,
    name: &str,
    template_id: &str,
    requested_kind: Option<&str>,
    requested_image: Option<&str>,
    tenant_id: &str,
    custom_ports: Vec<u16>,
    extra_env: HashMap<String, String>,
    volume_binds: Vec<String>,
) -> Result<InstanceDto> {
    let mut tpl = state
        .templates
        .iter()
        .find(|t| t.id == template_id)
        .cloned();

    if tpl.is_none() {
        if let Ok(Some((img, spec_s))) = sqlx::query_as::<_, (String, String)>(
            "SELECT image, spec_json FROM custom_templates WHERE id = ?",
        )
        .bind(template_id)
        .fetch_optional(&state.db)
        .await
        {
            if let Ok(spec) = serde_json::from_str::<Value>(&spec_s) {
                let ports: Vec<u16> = spec["ports"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|x| x.as_u64().map(|p| p as u16)).collect())
                    .unwrap_or_default();
                let env: std::collections::HashMap<String, String> = spec["env"]
                    .as_object()
                    .map(|m| m.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string()))).collect())
                    .unwrap_or_default();
                let command: Vec<String> = spec["command"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
                    .unwrap_or_default();
                tpl = Some(crate::state::TemplateSpec {
                    id: template_id.to_string(),
                    family: spec["family"].as_str().unwrap_or("custom").to_string(),
                    image: if img.is_empty() { spec["image"].as_str().unwrap_or("nginx:alpine").to_string() } else { img },
                    packages: vec![],
                    command,
                    ports,
                    env,
                    cpus: spec["cpus"].as_u64().unwrap_or(2) as u32,
                    memory_mib: spec["memory_mib"].as_u64().unwrap_or(2048),
                    disk_mib: spec["disk_mib"].as_u64().unwrap_or(8192),
                    network: "isolated".to_string(),
                });
            }
        }
    }

    let image = requested_image
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .or_else(|| tpl.as_ref().map(|t| t.image.clone()))
        .unwrap_or_else(|| "nginx:alpine".to_string());

    let tier = detect_runtime_tier();
    let want_sandbox = requested_kind == Some("sandbox");
    let want_a3s = (want_sandbox || requested_kind == Some("microvm"))
        && !image.to_ascii_lowercase().contains("redroid")
        && (want_sandbox || tier != RuntimeTier::DockerOnly);
    let engine = if want_a3s {
        "a3s-box".to_string()
    } else {
        "kiri-docker".to_string()
    };
    let kind = if want_sandbox {
        "sandbox".to_string()
    } else if want_a3s {
        "microvm".to_string()
    } else {
        "container".to_string()
    };

    let cpus = tpl.as_ref().map(|t| t.cpus).unwrap_or(2);
    let memory_mib = tpl.as_ref().map(|t| t.memory_mib).unwrap_or(1024);
    let disk_mib = tpl.as_ref().map(|t| t.disk_mib).unwrap_or(8192);
    let mut template_ports = tpl.as_ref().map(|t| t.ports.clone()).unwrap_or_default();
    for p in custom_ports {
        if !template_ports.contains(&p) {
            template_ports.push(p);
        }
    }
    if template_ports.is_empty() && (image.contains("nginx") || image.contains("caddy")) {
        template_ports.push(80);
    }
    if (image.contains("cyanbox/gui") || image.contains("desktop") || image.contains("browser") || image.contains("kiosk")) && !template_ports.contains(&6080) {
        template_ports.push(6080);
    }

    let mut merged_env = tpl.as_ref().map(|t| t.env.clone()).unwrap_or_default();
    for (k, v) in extra_env {
        if !v.trim().is_empty() {
            merged_env.insert(k, v);
        }
    }
    if let Ok(secret_names) = sqlx::query_scalar::<_, String>("SELECT name FROM secrets").fetch_all(&state.db).await {
        for sname in secret_names {
            let env_key = format!("SECRET_{}", sname.to_ascii_uppercase().replace('-', "_"));
            merged_env.entry(env_key).or_insert_with(|| format!("cyanbox:secret:{sname}"));
        }
    }
    merged_env.entry("CYANBOX_OUTBOUND_PROXY".to_string()).or_insert_with(|| format!("http://{}/api/v1/proxy/outbound", state.config.listen));
    let cmd_vec = tpl.as_ref().map(|t| t.command.clone()).unwrap_or_default();
    let id = format!("inst-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    let now = Utc::now().to_rfc3339();
    let inst_dir = state.config.data_dir.join("instances").join(name);
    let _ = std::fs::create_dir_all(&inst_dir);

    let mut binds = vec![format!("{}:/workspace", inst_dir.display())];
    for vb in &volume_binds {
        if !vb.trim().is_empty() && !binds.contains(vb) {
            binds.push(vb.clone());
        }
    }



    let (runtime_ref, ip) = if engine == "a3s-box" {
        state.emit_progress(name, 10, "解析便携侧车 a3s-box 运行时");
        let (a3s_bin, a3s_bin_dir) = crate::supervisor::resolve_sidecar_binary("a3s-box")
            .ok_or_else(|| anyhow::anyhow!("未找到 a3s-box 侧车二进制（已检查 <exe_dir>/bin, ./bin, ~/.cyanbox/bin, PATH），MicroVM 模式已拒绝回退"))?;
        let cname = format!("cyanbox-{name}");
        state.emit_progress(name, 20, "检查 a3s-box / 本地 OCI 镜像缓存");
        let mut img_cmd = Command::new(&a3s_bin);
        apply_sidecar_env(&mut img_cmd, a3s_bin_dir.as_deref());
        let img_out = img_cmd.arg("images").output().await;
        let has_a3s_img = img_out
            .as_ref()
            .map(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).contains(&image))
            .unwrap_or(false);
        let has_docker_img = Command::new("docker")
            .args(["image", "inspect", &image])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await
            .map(|s| s.success())
            .unwrap_or(false);
        if has_a3s_img {
            state.emit_progress(name, 50, "命中 a3s-box 本地镜像缓存，跳过拉取");
        } else if has_docker_img {
            state.emit_progress(name, 30, &format!("正在从本地 Docker 桥接镜像至 a3s-box: {image}"));
            state.emit_event("info", "MicroVM", format!("正在通过 docker save -> a3s-box load 桥接 {image}")).await;
            let mut save = Command::new("docker")
                .args(["save", &image])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .context("启动 docker save 失败")?;
            let mut load_cmd = Command::new(&a3s_bin);
            apply_sidecar_env(&mut load_cmd, a3s_bin_dir.as_deref());
            let mut load = load_cmd.args(["load", "-i", "/dev/stdin", "-t", &image])
                .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
                .spawn().context("启动 a3s-box load 失败")?;
            let mut source = save.stdout.take().context("无法读取 docker save 输出")?;
            let mut sink = load.stdin.take().context("无法写入 a3s-box load 输入")?;
            let copied = tokio::io::copy(&mut source, &mut sink).await;
            drop(sink);
            drop(source);
            let save_out = save.wait_with_output().await?;
            let load_out = load.wait_with_output().await?;
            if !save_out.status.success() || !load_out.status.success() || copied.is_err() {
                anyhow::bail!("镜像桥接失败: docker={}, a3s-box={}, stream={:?}",
                    String::from_utf8_lossy(&save_out.stderr), String::from_utf8_lossy(&load_out.stderr), copied.err());
            }
            state.emit_progress(name, 58, "Docker -> a3s-box 镜像桥接完成");
        } else if !image.starts_with("cyanbox/") {
            state.emit_progress(name, 35, &format!("正在通过 a3s-box pull 拉取公共镜像: {image}"));
            let mut pull_cmd = Command::new(&a3s_bin);
            apply_sidecar_env(&mut pull_cmd, a3s_bin_dir.as_deref());
            let pull_out = pull_cmd
                .args(["pull", &image])
                .output()
                .await
                .context("执行 a3s-box pull 失败")?;
            if !pull_out.status.success() {
                let err_s = String::from_utf8_lossy(&pull_out.stderr);
                anyhow::bail!("a3s-box pull {image} 失败: {err_s}");
            }
            state.emit_progress(name, 58, "a3s-box 镜像拉取完成");
        }
        let effective_cpus = if cfg!(target_os = "windows") { 1 } else { cpus };
        let use_sandbox = want_sandbox || tier == RuntimeTier::NestedSandbox;
        let mut use_systemd_scope = false;
        if use_sandbox {
            ensure_sandbox_cgroup_delegation().await;
            #[cfg(target_os = "linux")]
            {
                // Clean up stale a3s-box-sandbox-oci-launcher processes from prior paths
                if let Some(ref bdir) = a3s_bin_dir {
                    let expected_launcher = bdir.join("a3s-box-sandbox-oci-launcher").to_string_lossy().to_string();
                    if let Ok(ps_out) = Command::new("pgrep").args(["-af", "a3s-box-sandbox-oci-launcher"]).output().await {
                        for line in String::from_utf8_lossy(&ps_out.stdout).lines() {
                            if let Some((pid_s, cmdline)) = line.split_once(' ') {
                                if !cmdline.contains(&expected_launcher) {
                                    let _ = Command::new("kill").args(["-9", pid_s.trim()]).output().await;
                                }
                            }
                        }
                    }
                }
                use_systemd_scope = Command::new("systemd-run")
                    .args(["--user", "--version"])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .await
                    .map(|s| s.success())
                    .unwrap_or(false);
            }
            state.emit_progress(name, 65, &format!("启动 Sandbox 实例 (a3s-box --isolation sandbox, vCPU={effective_cpus}): {image}"));
        } else {
            state.emit_progress(name, 65, &format!("启动 MicroVM 实例 (a3s-box, vCPU={effective_cpus}): {image}"));
        }
        let mut cmd = if use_sandbox && use_systemd_scope {
            let mut sc = Command::new("systemd-run");
            sc.args(["--user", "--scope", "-p", "Delegate=yes", "--"]);
            sc.arg(&a3s_bin);
            sc
        } else {
            Command::new(&a3s_bin)
        };
        apply_sidecar_env(&mut cmd, a3s_bin_dir.as_deref());
        cmd.arg("run").arg("-d");
        if use_sandbox {
            cmd.args(["--isolation", "sandbox"]);
        }
        cmd.args([
            "--name",
            &cname,
            "--cpus",
            &effective_cpus.to_string(),
            "--memory",
            &format!("{memory_mib}M"),
        ]);
        if !use_sandbox {
            for p in &template_ports {
                cmd.args(["-p", &format!("{p}:{p}")]);
            }
        }
        for (k, v) in &merged_env {
            cmd.args(["-e", &format!("{k}={v}")]);
        }
        for b in &binds {
            cmd.args(["-v", b]);
        }
        cmd.arg(&image);
        if !cmd_vec.is_empty() {
            cmd.arg("--");
            for c in &cmd_vec {
                cmd.arg(c);
            }
        }
        let out = cmd.output().await.context("执行 a3s-box run 失败")?;
        if !out.status.success() {
            let err_txt = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let out_txt = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let mut msg = format!("a3s-box MicroVM 启动失败 (exit {:?}): {err_txt} {out_txt}", out.status.code());
            #[cfg(target_os = "windows")]
            {
                let low = format!("{err_txt} {out_txt}").to_lowercase();
                if low.contains("whpx") || low.contains("hypervisor") || low.contains("krun") {
                    let feat = Command::new("powershell")
                        .args(["-NoProfile", "-Command", "(Get-WindowsOptionalFeature -Online -FeatureName HypervisorPlatform).State"])
                        .output()
                        .await;
                    let feat_state = feat
                        .as_ref()
                        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                        .unwrap_or_else(|_| "Unknown".to_string());
                    msg.push_str(&format!(" | Windows HypervisorPlatform 状态: {feat_state}。请以管理员运行: Enable-WindowsOptionalFeature -Online -FeatureName HypervisorPlatform"));
                }
            }
            state.emit_progress(name, 100, &msg);
            anyhow::bail!("{msg}");
        }
        let vm_ref = String::from_utf8_lossy(&out.stdout).lines().next().unwrap_or(&cname).trim().to_string();
        // Ensure box is actually started (not stuck in created)
        let mut ps_cmd = Command::new(&a3s_bin);
        apply_sidecar_env(&mut ps_cmd, a3s_bin_dir.as_deref());
        if let Ok(ps_out) = ps_cmd.args(["ps", "-a"]).output().await {
            let ps_txt = String::from_utf8_lossy(&ps_out.stdout);
            if ps_txt.lines().any(|l| l.contains(&cname) && l.to_ascii_lowercase().contains("created")) {
                let mut start_cmd = Command::new(&a3s_bin);
                apply_sidecar_env(&mut start_cmd, a3s_bin_dir.as_deref());
                let _ = start_cmd.args(["start", &cname]).output().await;
            }
        }
        let mut sandbox_ip = "127.0.0.1".to_string();
        if use_sandbox {
            let mut insp_cmd = Command::new(&a3s_bin);
            apply_sidecar_env(&mut insp_cmd, a3s_bin_dir.as_deref());
            if let Ok(insp_out) = insp_cmd.args(["inspect", &cname]).output().await {
                if insp_out.status.success() {
                    if let Ok(v) = serde_json::from_slice::<Value>(&insp_out.stdout) {
                        if let Some(ip_s) = v["ip"]
                            .as_str()
                            .or_else(|| v[0]["NetworkSettings"]["IPAddress"].as_str())
                            .or_else(|| v["NetworkSettings"]["IPAddress"].as_str())
                            .filter(|s| !s.trim().is_empty())
                        {
                            sandbox_ip = ip_s.trim().to_string();
                        }
                    }
                }
            }
        }
        (if vm_ref.is_empty() { cname } else { vm_ref }, sandbox_ip)
    } else {
        state.emit_progress(name, 15, "准备拉起容器实例");
        let (cid, ip) = start_docker_container_spec(
            state,
            name,
            &image,
            &template_ports,
            &merged_env,
            &cmd_vec,
            &binds,
        )
        .await?;
        if tenant_id != "default" && !tenant_id.is_empty() {
            ensure_tenant_bridge_net().await;
            let cname = format!("cyanbox-{name}");
            let _ = Command::new("docker").args(["network", "connect", "cyanbox-tenant-br0", &cname]).output().await;
            let _ = Command::new("docker").args(["network", "disconnect", "bridge", &cname]).output().await;
        }
        (cid, ip)
    };
    let status = "running".to_string();
    state.emit_progress(name, 90, "容器已启动，正在探测端口");

    let primary_port = template_ports.first().copied().unwrap_or(8080);
    let env_json = serde_json::to_string(&merged_env).unwrap_or_else(|_| "{}".to_string());
    let cmd_json = serde_json::to_string(&cmd_vec).unwrap_or_else(|_| "[]".to_string());
    let vol_json = serde_json::to_string(&binds).unwrap_or_else(|_| "[]".to_string());
    let ports_json = serde_json::to_string(&template_ports).unwrap_or_else(|_| "[]".to_string());

    sqlx::query(
        r#"INSERT INTO instances
           (id, name, kind, engine, template_id, image, status, ip, primary_port, cpus, memory_mib, disk_mib, tenant_id, node_id, runtime_ref, created_at, env_json, command_json, volumes_json, ports_json)
           VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"#,
    )
    .bind(&id)
    .bind(name)
    .bind(&kind)
    .bind(&engine)
    .bind(template_id)
    .bind(&image)
    .bind(&status)
    .bind(&ip)
    .bind(primary_port as i64)
    .bind(cpus as i64)
    .bind(memory_mib as i64)
    .bind(disk_mib as i64)
    .bind(tenant_id)
    .bind(&state.config.node_id)
    .bind(&runtime_ref)
    .bind(&now)
    .bind(&env_json)
    .bind(&cmd_json)
    .bind(&vol_json)
    .bind(&ports_json)
    .execute(&state.db)
    .await?;

    let dto = InstanceDto {
        id: id.clone(),
        name: name.to_string(),
        kind,
        engine,
        template_id: template_id.to_string(),
        image: image.clone(),
        status,
        ip,
        primary_port,
        cpus,
        memory_mib,
        disk_mib,
        tenant_id: tenant_id.to_string(),
        node_id: state.config.node_id.clone(),
        created_at: now,
    };

    let _ = discover_and_bind_ports(state, &dto, &template_ports, &[]).await;
    state.emit_progress(name, 100, "实例就绪");
    state
        .emit_event("ok", "实例", format!("实例 {name} ({image}) 已创建并完成高位端口发现"))
        .await;
    Ok(dto)
}

pub async fn pull_image_with_progress(state: &AppState, image: &str) -> Result<()> {
    use tokio::io::{AsyncBufReadExt, BufReader};
    if Command::new("docker")
        .args(["image", "inspect", image])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .map(|s| s.success())
        .unwrap_or(false)
    {
        state.emit_progress(image, 70, "命中本地 OCI 基础镜像缓存 (docker image inspect)");
        return Ok(());
    }
    let (img_code, _) = docker_http_json("GET", &format!("/images/{}/json", urlencoding::encode(image)), None).await?;
    if img_code == 200 {
        state.emit_progress(image, 70, "命中本地 OCI 基础镜像缓存");
        return Ok(());
    }
    state.emit_progress(image, 10, &format!("开始拉取镜像 {image}"));
    let mut child = Command::new("docker")
        .args(["pull", image])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("触发 docker pull 失败")?;
    let mut pct: u8 = 15;
    if let Some(out) = child.stdout.take() {
        let mut lines = BufReader::new(out).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let l = line.trim();
            if l.is_empty() {
                continue;
            }
            if l.contains("Downloading") {
                pct = (pct + 6).min(65);
            } else if l.contains("Extracting") {
                pct = (pct + 6).min(85);
            } else if l.contains("Pull complete") || l.contains("Downloaded") {
                pct = (pct + 5).min(92);
            }
            state.emit_progress(image, pct, l);
        }
    }
    let st = child.wait().await?;
    if !st.success() {
        anyhow::bail!("docker pull {image} 失败 (exit {:?})", st.code());
    }
    state.emit_progress(image, 95, &format!("镜像 {image} 拉取完成"));
    Ok(())
}

async fn start_docker_container_spec(
    state: &AppState,
    name: &str,
    image: &str,
    ports: &[u16],
    env_map: &HashMap<String, String>,
    cmd_vec: &[String],
    binds: &[String],
) -> Result<(String, String)> {
    pull_image_with_progress(state, image).await?;

    let mut exposed = BTreeMap::new();
    for p in ports {
        exposed.insert(format!("{p}/tcp"), json!({}));
    }
    let env_vec: Vec<String> = env_map.iter().map(|(k, v)| format!("{k}={v}")).collect();
    let mut body = json!({
        "Image": image,
        "Env": env_vec,
        "ExposedPorts": exposed,
        "HostConfig": {
            "Binds": binds,
            "RestartPolicy": { "Name": "unless-stopped" }
        }
    });
    if !cmd_vec.is_empty() {
        body["Cmd"] = json!(cmd_vec);
    }
    if image.contains("redroid") {
        body["HostConfig"]["Privileged"] = json!(true);
    }

    let cname = format!("cyanbox-{name}");
    let (create_code, create_res) = docker_http_json(
        "POST",
        &format!("/containers/create?name={}", urlencoding::encode(&cname)),
        Some(body),
    )
    .await?;

    if create_code >= 300 {
        return Err(anyhow!("Docker 创建容器失败 ({create_code}): {create_res}"));
    }
    let cid = create_res["Id"].as_str().unwrap_or(&cname).to_string();
    let (start_code, start_res) = docker_http_json("POST", &format!("/containers/{cid}/start"), None).await?;
    if start_code >= 300 {
        return Err(anyhow!("Docker 启动容器失败 ({start_code}): {start_res}"));
    }
    clean_guest_x11_locks(&cname).await;
    let (_, inspect) = docker_http_json("GET", &format!("/containers/{cid}/json"), None).await?;
    let ip = inspect["NetworkSettings"]["IPAddress"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("127.0.0.1")
        .to_string();
    Ok((cid, ip))
}

async fn clean_guest_x11_locks(cname: &str) {
    let _ = tokio::process::Command::new("docker")
        .args(["exec", cname, "sh", "-c", "rm -f /tmp/.X*-lock /tmp/.X11-unix/X*"])
        .status()
        .await;
}

pub async fn instance_lifecycle_action(
    state: &AppState,
    name: &str,
    action: &str,
) -> Result<InstanceDto> {
    let row = get_instance_by_name(state, name)
        .await?
        .context("实例不存在")?;
    let cname = format!("cyanbox-{name}");
    if row.kind == "binary" {
        let home_dir = std::env::var("HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| state.config.data_dir.clone());
        let app_dir = home_dir.join(".cyanbox").join("apps").join(name);
        let db_bin_meta: Option<(Option<String>, String)> = sqlx::query_as(
            "SELECT runtime_ref, command_json FROM instances WHERE name = ?",
        )
        .bind(name)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten();
        let pid_opt = state
            .child_pids
            .read()
            .await
            .get(&format!("bin-{name}"))
            .copied()
            .or_else(|| {
                db_bin_meta
                    .as_ref()
                    .and_then(|(rr, _)| rr.as_deref())
                    .and_then(|s| s.trim().parse::<u32>().ok())
            })
            .filter(|p| *p > 0);
        let stop_bin_pid = |pid: u32| {
            let _ = std::process::Command::new("kill")
                .args(["-TERM", &pid.to_string()])
                .status();
            std::thread::sleep(std::time::Duration::from_millis(250));
            let _ = std::process::Command::new("kill")
                .args(["-9", &pid.to_string()])
                .status();
        };
        let new_status = match action {
            "stop" => {
                if let Some(pid) = pid_opt {
                    stop_bin_pid(pid);
                }
                state.child_pids.write().await.remove(&format!("bin-{name}"));
                "stopped"
            }
            "pause" => {
                if let Some(pid) = pid_opt {
                    let _ = std::process::Command::new("kill")
                        .args(["-STOP", &pid.to_string()])
                        .status();
                }
                "paused"
            }
            "unpause" | "resume" => {
                if let Some(pid) = pid_opt {
                    let _ = std::process::Command::new("kill")
                        .args(["-CONT", &pid.to_string()])
                        .status();
                }
                "running"
            }
            "start" | "restart" => {
                if action == "restart" {
                    if let Some(pid) = pid_opt {
                        stop_bin_pid(pid);
                    }
                }
                let cmds: Vec<String> = db_bin_meta
                    .as_ref()
                    .and_then(|(_, cj)| serde_json::from_str(cj).ok())
                    .unwrap_or_default();
                let cmd_str = cmds
                    .into_iter()
                    .next()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| format!("./{name}"));
                let _ = std::fs::create_dir_all(&app_dir);
                let log_file = app_dir.join("app.log");
                let mut cmd = if cfg!(target_os = "windows") {
                    let mut c = std::process::Command::new("cmd");
                    c.args(["/C", &cmd_str]);
                    c
                } else {
                    let mut c = std::process::Command::new("sh");
                    c.args(["-c", &cmd_str]);
                    c
                };
                cmd.current_dir(&app_dir).stdin(std::process::Stdio::null());
                if let Ok(f) = std::fs::OpenOptions::new().create(true).append(true).open(&log_file) {
                    if let Ok(f2) = f.try_clone() {
                        cmd.stdout(std::process::Stdio::from(f2));
                    }
                    cmd.stderr(std::process::Stdio::from(f));
                }
                let child = cmd.spawn().context("启动单二进制进程失败")?;
                let new_pid = child.id();
                state.child_pids.write().await.insert(format!("bin-{name}"), new_pid);
                let _ = sqlx::query("UPDATE instances SET runtime_ref = ? WHERE name = ?")
                    .bind(new_pid.to_string())
                    .bind(name)
                    .execute(&state.db)
                    .await;
                "running"
            }
            other => anyhow::bail!("不支持的生命周期操作: {other}"),
        };
        sqlx::query("UPDATE instances SET status = ? WHERE name = ?")
            .bind(new_status)
            .bind(name)
            .execute(&state.db)
            .await?;
        let updated = get_instance_by_name(state, name).await?.unwrap_or(row);
        state
            .emit_event("ok", "实例", format!("单二进制实例 {name} 执行 {action} -> {new_status}"))
            .await;
        return Ok(updated);
    }
    let new_status = if row.engine == "a3s-box" {
        let (a3s_bin, a3s_dir) = crate::supervisor::resolve_sidecar_binary("a3s-box")
            .ok_or_else(|| anyhow::anyhow!("未找到 a3s-box 侧车二进制"))?;
        let mut cmd = Command::new(&a3s_bin);
        apply_sidecar_env(&mut cmd, a3s_dir.as_deref());
        let st = match action {
            "start" => {
                let _ = cmd.args(["start", &cname]).output().await;
                "running"
            }
            "stop" => {
                let _ = cmd.args(["stop", &cname]).output().await;
                "stopped"
            }
            "restart" => {
                let _ = cmd.args(["restart", &cname]).output().await;
                "running"
            }
            "pause" => {
                let _ = cmd.args(["pause", &cname]).output().await;
                "paused"
            }
            "unpause" | "resume" => {
                let _ = cmd.args(["unpause", &cname]).output().await;
                "running"
            }
            other => anyhow::bail!("不支持的生命周期操作: {other}"),
        };
        st
    } else {
        match action {
            "start" => {
                let _ = docker_http_json("POST", &format!("/containers/{cname}/start"), None).await;
                clean_guest_x11_locks(&cname).await;
                "running"
            }
            "stop" => {
                let _ = docker_http_json("POST", &format!("/containers/{cname}/stop?t=5"), None).await;
                "stopped"
            }
            "restart" => {
                let _ = docker_http_json("POST", &format!("/containers/{cname}/restart?t=5"), None).await;
                clean_guest_x11_locks(&cname).await;
                "running"
            }
            "pause" => {
                let _ = docker_http_json("POST", &format!("/containers/{cname}/pause"), None).await;
                "paused"
            }
            "unpause" | "resume" => {
                let _ = docker_http_json("POST", &format!("/containers/{cname}/unpause"), None).await;
                "running"
            }
            other => anyhow::bail!("不支持的生命周期操作: {other}"),
        }
    };

    sqlx::query("UPDATE instances SET status = ? WHERE name = ?")
        .bind(new_status)
        .bind(name)
        .execute(&state.db)
        .await?;

    let updated = get_instance_by_name(state, name).await?.unwrap_or(row);
    if new_status == "running" {
        let _ = discover_and_bind_ports(state, &updated, &[], &[]).await;
    }
    state
        .emit_event("ok", "实例", format!("实例 {name} 执行 {action} -> {new_status}"))
        .await;
    Ok(updated)
}

pub async fn delete_instance_by_name(state: &AppState, name: &str) -> Result<()> {
    let Some(inst) = get_instance_by_name(state, name).await? else {
        anyhow::bail!("实例不存在");
    };
    let cname = resolve_docker_container_name(state, name).await;
    if inst.engine == "a3s-box" {
        if let Some((a3s_bin, a3s_dir)) = crate::supervisor::resolve_sidecar_binary("a3s-box") {
            let mut cmd = Command::new(&a3s_bin);
            apply_sidecar_env(&mut cmd, a3s_dir.as_deref());
            let _ = cmd.args(["rm", "-f", &cname]).output().await;
        }
    }
    let _ = docker_http_json("DELETE", &format!("/containers/{cname}?force=true"), None).await;

    // Collect snapshots owned by this instance for GC after DB cleanup
    let inst_snaps: Vec<(String, String)> = sqlx::query_as(
        "SELECT id, path FROM snapshots WHERE instance_id = ?",
    )
    .bind(&inst.id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    // Stop loopback forwarders for this instance
    let port_ids: Vec<String> =
        sqlx::query_scalar("SELECT id FROM port_bindings WHERE instance_id = ?")
            .bind(&inst.id)
            .fetch_all(&state.db)
            .await
            .unwrap_or_default();
    let mut lbs = state.loopbacks.write().await;
    for pid in port_ids {
        if let Some(h) = lbs.remove(&pid) {
            h.abort();
        }
    }
    drop(lbs);

    sqlx::query("DELETE FROM snapshots WHERE instance_id = ?")
        .bind(&inst.id)
        .execute(&state.db)
        .await?;
    sqlx::query("DELETE FROM port_bindings WHERE instance_id = ?")
        .bind(&inst.id)
        .execute(&state.db)
        .await?;
    sqlx::query("DELETE FROM wuyuan_rules WHERE instance_id = ?")
        .bind(&inst.id)
        .execute(&state.db)
        .await?;
    sqlx::query("DELETE FROM storefront_leases WHERE instance_id = ?")
        .bind(&inst.id)
        .execute(&state.db)
        .await?;
    sqlx::query("DELETE FROM instances WHERE id = ?")
        .bind(&inst.id)
        .execute(&state.db)
        .await?;

    // GC snapshot dirs & unreferenced cyanbox-snap/* layers, plus instance workspace dir
    for (sid, spath) in inst_snaps {
        gc_snapshot_artifacts(state, &sid, &spath).await;
    }
    if inst.image.starts_with("cyanbox-snap/") {
        gc_snapshot_artifacts(state, "", &inst.image).await;
    }
    let inst_dir = state.config.data_dir.join("instances").join(name);
    if inst_dir.exists() {
        let _ = std::fs::remove_dir_all(&inst_dir);
    }

    state
        .emit_event("warn", "实例", format!("实例 {name} 已销毁并释放回环端口"))
        .await;
    Ok(())
}

pub async fn get_instance_by_name(state: &AppState, name: &str) -> Result<Option<InstanceDto>> {
    let row = sqlx::query_as::<_, (String, String, String, String, String, String, String, String, i64, i64, i64, i64, String, String, String)>(
        "SELECT id, name, kind, engine, template_id, image, status, ip, primary_port, cpus, memory_mib, disk_mib, tenant_id, node_id, created_at FROM instances WHERE name = ? OR id = ?",
    )
    .bind(name)
    .bind(name)
    .fetch_optional(&state.db)
    .await?;

    Ok(row.map(|r| InstanceDto {
        id: r.0,
        name: r.1,
        kind: r.2,
        engine: r.3,
        template_id: r.4,
        image: r.5,
        status: r.6,
        ip: r.7,
        primary_port: r.8 as u16,
        cpus: r.9 as u32,
        memory_mib: r.10 as u64,
        disk_mib: r.11 as u64,
        tenant_id: r.12,
        node_id: r.13,
        created_at: r.14,
    }))
}

pub async fn discover_and_bind_ports(
    state: &AppState,
    inst: &InstanceDto,
    template_ports: &[u16],
    runtime_ports: &[u16],
) -> Result<Vec<DiscoveredPortDto>> {
    let mut candidates: Vec<(u16, String, String)> = Vec::new();
    let mut seen = HashSet::new();

    // 1. Inspect Docker OCI ExposedPorts + live container NetworkSettings.Ports
    let cname = format!("cyanbox-{}", inst.name);
    let mut target_ip = inst.ip.clone();
    let mut docker_host_ports: std::collections::HashMap<u16, u16> = std::collections::HashMap::new();
    let inspect_res = match docker_http_json("GET", &format!("/containers/{cname}/json"), None).await {
        Ok((200, v)) => Some(v),
        _ => match docker_http_json("GET", &format!("/containers/{}/json", inst.name), None).await {
            Ok((200, v)) => Some(v),
            _ => None,
        },
    };
    if let Some(inspect) = inspect_res {
        if let Some(ip_str) = inspect["NetworkSettings"]["IPAddress"].as_str().filter(|s| !s.is_empty()) {
            target_ip = ip_str.to_string();
        }
        if let Some(obj) = inspect["NetworkSettings"]["Ports"].as_object() {
            for (k, arr_val) in obj {
                if let Some(cport) = k.split('/').next().and_then(|n| n.parse::<u16>().ok()) {
                    if let Some(hp) = arr_val
                        .as_array()
                        .and_then(|a| a.first())
                        .and_then(|b| b["HostPort"].as_str())
                        .and_then(|s| s.parse::<u16>().ok())
                        .filter(|&p| p > 0)
                    {
                        docker_host_ports.insert(cport, hp);
                        if seen.insert(cport) {
                            candidates.push((cport, infer_proto(cport), "Docker 端口映射".to_string()));
                        }
                    }
                }
            }
        }
        if let Some(obj) = inspect["Config"]["ExposedPorts"].as_object() {
            for k in obj.keys() {
                if let Some(p) = k.split('/').next().and_then(|n| n.parse::<u16>().ok()) {
                    if seen.insert(p) {
                        candidates.push((p, infer_proto(p), "OCI ExposedPorts".to_string()));
                    }
                }
            }
        }
    } else if let Ok((200, img_info)) = docker_http_json("GET", &format!("/images/{}/json", urlencoding::encode(&inst.image)), None).await {
        if let Some(obj) = img_info["Config"]["ExposedPorts"].as_object() {
            for k in obj.keys() {
                if let Some(p) = k.split('/').next().and_then(|n| n.parse::<u16>().ok()) {
                    if seen.insert(p) {
                        candidates.push((p, infer_proto(p), "OCI ExposedPorts".to_string()));
                    }
                }
            }
        }
    }

    // 2. Template defaults
    if let Some(tpl) = state.templates.iter().find(|t| t.id == inst.template_id) {
        for &p in &tpl.ports {
            if seen.insert(p) {
                candidates.push((p, infer_proto(p), "模板 ports".to_string()));
            }
        }
    }
    for &p in template_ports {
        if seen.insert(p) {
            candidates.push((p, infer_proto(p), "模板 ports".to_string()));
        }
    }
    for &p in runtime_ports {
        if seen.insert(p) {
            candidates.push((p, infer_proto(p), "运行监听".to_string()));
        }
    }

    for (cport, proto, source) in candidates {
        let _ = ensure_port_binding(state, inst, &target_ip, cport, &proto, &source, infer_label(cport)).await;
        if let Some(&actual_hp) = docker_host_ports.get(&cport) {
            let lb = format!("127.0.0.1:{actual_hp}");
            let _ = sqlx::query(
                "UPDATE port_bindings SET host_port = ?, loopback = ? WHERE instance_id = ? AND container_port = ? AND proto = ?",
            )
            .bind(actual_hp as i64)
            .bind(&lb)
            .bind(&inst.id)
            .bind(cport as i64)
            .bind(&proto)
            .execute(&state.db)
            .await;
        }
    }

    list_instance_ports(state, &inst.id).await
}

pub async fn ensure_port_binding(
    state: &AppState,
    inst: &InstanceDto,
    target_ip: &str,
    container_port: u16,
    proto: &str,
    source: &str,
    label: &str,
) -> Result<DiscoveredPortDto> {
    let existing: Option<(String, i64, String)> = sqlx::query_as(
        "SELECT id, host_port, loopback FROM port_bindings WHERE instance_id = ? AND container_port = ? AND proto = ?",
    )
    .bind(&inst.id)
    .bind(container_port as i64)
    .bind(proto)
    .fetch_optional(&state.db)
    .await?;

    let (bind_id, host_port, loopback) = if let Some((id, hp, lb)) = existing {
        if hp >= 30000 && hp <= 60000 {
            (id, hp as u16, lb)
        } else {
            let new_hp = allocate_loopback_port(state, container_port).await;
            let new_lb = format!("127.0.0.1:{new_hp}");
            let _ = sqlx::query("UPDATE port_bindings SET host_port = ?, loopback = ? WHERE id = ?")
                .bind(new_hp as i64)
                .bind(&new_lb)
                .bind(&id)
                .execute(&state.db)
                .await;
            (id, new_hp, new_lb)
        }
    } else {
        let host_port = allocate_loopback_port(state, container_port).await;
        let loopback = format!("127.0.0.1:{host_port}");
        let id = format!("pb-{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
        sqlx::query(
            "INSERT INTO port_bindings(id, instance_id, container_port, host_port, proto, loopback, source, label) VALUES(?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(&inst.id)
        .bind(container_port as i64)
        .bind(host_port as i64)
        .bind(proto)
        .bind(&loopback)
        .bind(source)
        .bind(label)
        .execute(&state.db)
        .await?;
        (id, host_port, loopback)
    };

    // Start background TCP loopback forwarder on 30000-60000 high port
    if !(target_ip == "127.0.0.1" && host_port == container_port) {
        let remote_addr = format!("{target_ip}:{container_port}");
        let _ = ensure_loopback_forwarder(state, &bind_id, host_port, &remote_addr).await;
    }

    Ok(DiscoveredPortDto {
        id: bind_id,
        port: host_port,
        container_port,
        host_port,
        proto: proto.to_string(),
        protocol: proto.to_string(),
        loopback,
        source: source.to_string(),
        label: label.to_string(),
        online: false,
        policy: "protected".to_string(),
        subdomain: String::new(),
    })
}

pub async fn ensure_loopback_forwarder(
    state: &AppState,
    key: &str,
    host_port: u16,
    remote_addr: &str,
) -> Result<()> {
    let mut lbs = state.loopbacks.write().await;
    if let Some(old) = lbs.remove(key) {
        old.abort();
        drop(lbs);
        tokio::task::yield_now().await;
        lbs = state.loopbacks.write().await;
    }
    let listener = match TcpListener::bind(("127.0.0.1", host_port)).await {
        Ok(l) => l,
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            TcpListener::bind(("127.0.0.1", host_port))
                .await
                .with_context(|| format!("绑定高位回环端口 127.0.0.1:{host_port} 失败"))?
        }
        Err(e) => {
            return Err(e).with_context(|| format!("绑定高位回环端口 127.0.0.1:{host_port} 失败"));
        }
    };
    let target = remote_addr.to_string();
    let handle = tokio::spawn(async move {
        loop {
            let Ok((mut inbound, _)) = listener.accept().await else {
                break;
            };
            let raddr = target.clone();
            tokio::spawn(async move {
                if let Ok(mut outbound) = TcpStream::connect(&raddr).await {
                    let _ = tokio::io::copy_bidirectional(&mut inbound, &mut outbound).await;
                }
            });
        }
    });
    lbs.insert(key.to_string(), handle);
    Ok(())
}

pub async fn restore_loopback_forwarders(state: &AppState) -> Result<()> {
    let rows: Vec<(String, String, i64, i64)> = sqlx::query_as(
        "SELECT p.id, i.name, p.container_port, p.host_port FROM port_bindings p JOIN instances i ON i.id = p.instance_id WHERE i.status = 'running'",
    ).fetch_all(&state.db).await?;
    for (id, name, container_port, host_port) in rows {
        let (status, info) = docker_http_json("GET", &format!("/containers/cyanbox-{}/json", urlencoding::encode(&name)), None).await?;
        if status != 200 || !info["State"]["Running"].as_bool().unwrap_or(false) { continue; }
        let ip = info["NetworkSettings"]["IPAddress"].as_str().unwrap_or("");
        if ip.is_empty() { continue; }
        let target = format!("{ip}:{container_port}");
        if let Err(e) = ensure_loopback_forwarder(state, &id, host_port as u16, &target).await {
            tracing::warn!("恢复实例 {name} 回环端口 {host_port} 失败: {e}");
        }
    }
    Ok(())
}

pub async fn allocate_loopback_port(state: &AppState, preferred: u16) -> u16 {
    let used: HashSet<i64> = sqlx::query_scalar("SELECT host_port FROM port_bindings")
        .fetch_all(&state.db)
        .await
        .unwrap_or_default()
        .into_iter()
        .chain(
            sqlx::query_scalar::<_, i64>("SELECT port FROM wuyuan_rules")
                .fetch_all(&state.db)
                .await
                .unwrap_or_default(),
        )
        .collect();

    if preferred >= 30000
        && preferred <= 60000
        && !used.contains(&(preferred as i64))
        && TcpListener::bind(("127.0.0.1", preferred)).await.is_ok()
    {
        return preferred;
    }
    let start = 30000u16 + (preferred % 25000);
    for cand in (start..=60000).chain(30000..start) {
        if !used.contains(&(cand as i64)) && TcpListener::bind(("127.0.0.1", cand)).await.is_ok() {
            return cand;
        }
    }
    TcpListener::bind(("127.0.0.1", 0))
        .await
        .ok()
        .and_then(|l| l.local_addr().ok())
        .map(|a: SocketAddr| a.port())
        .unwrap_or(38080)
}

pub async fn list_instance_ports(state: &AppState, instance_id: &str) -> Result<Vec<DiscoveredPortDto>> {
    let rows: Vec<(String, i64, i64, String, String, String, String)> = sqlx::query_as(
        "SELECT id, container_port, host_port, proto, loopback, source, label FROM port_bindings WHERE instance_id = ? ORDER BY container_port ASC",
    )
    .bind(instance_id)
    .fetch_all(&state.db)
    .await?;

    let rules: Vec<(i64, String, String, i64)> = sqlx::query_as(
        "SELECT port, policy, subdomain, enabled FROM wuyuan_rules WHERE instance_id = ?",
    )
    .bind(instance_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    Ok(rows
        .into_iter()
        .map(|(id, cport, hport, proto, loopback, source, label)| {
            let matched = rules.iter().find(|r| r.0 == hport || r.0 == cport);
            DiscoveredPortDto {
                id,
                port: hport as u16,
                container_port: cport as u16,
                host_port: hport as u16,
                protocol: proto.clone(),
                proto,
                loopback,
                source,
                label,
                online: matched.map(|m| m.3 != 0).unwrap_or(false),
                policy: matched.map(|m| m.1.clone()).unwrap_or_else(|| "protected".to_string()),
                subdomain: matched.map(|m| m.2.clone()).unwrap_or_default(),
            }
        })
        .collect())
}

fn infer_proto(port: u16) -> String {
    match port {
        22 | 3306 | 3389 | 5432 | 5555 | 5900 | 5901 | 6379 => "tcp".to_string(),
        _ => "http".to_string(),
    }
}

fn infer_label(port: u16) -> &'static str {
    match port {
        22 => "SSH 远程终端",
        80 | 8080 | 3000 => "Web 服务",
        5900 | 5901 | 6080 | 6901 => "VNC / 远程桌面",
        5555 => "Android ADB",
        3389 => "Windows RDP",
        3306 | 5432 | 6379 => "数据库端口",
        _ => "应用端口",
    }
}

fn copy_dir_cow(src: &std::path::Path, dst: &std::path::Path) -> Result<()> {
    if !src.is_dir() {
        anyhow::bail!("快照目录不存在: {}", src.display());
    }
    if dst.exists() { std::fs::remove_dir_all(dst)?; }
    std::fs::create_dir_all(dst)?;
    let status = std::process::Command::new("cp")
        .args(["-a", "--reflink=auto"])
        .arg(format!("{}/.", src.display()))
        .arg(dst)
        .status()?;
    if !status.success() { anyhow::bail!("快照目录复制失败: {status}"); }
    Ok(())
}

pub async fn create_cow_snapshot(state: &AppState, inst_name: &str, custom_name: Option<&str>) -> Result<Value> {
    let inst = get_instance_by_name(state, inst_name)
        .await?
        .context("实例不存在")?;
    let snap_id = format!("snap-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    let snap_name = custom_name
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("{}-{}", inst.name, &snap_id[5..]));

    let cname = resolve_docker_container_name(state, &inst.name).await;
    let snap_ref = format!("cyanbox-snap/{}:{}", inst.name.to_lowercase(), snap_id);
    let mut size_mb: i64 = 16;

    let backend = if inst.engine == "a3s-box" {
        let (a3s_bin, a3s_dir) = crate::supervisor::resolve_sidecar_binary("a3s-box")
            .ok_or_else(|| anyhow::anyhow!("未找到 a3s-box 侧车二进制"))?;
        let mut cmd = Command::new(&a3s_bin);
        apply_sidecar_env(&mut cmd, a3s_dir.as_deref());
        let out = cmd.args(["commit", &cname, &snap_ref]).output().await?;
        if !out.status.success() {
            anyhow::bail!("a3s-box 快照失败: {}", String::from_utf8_lossy(&out.stderr));
        }
        "a3s-box-cow"
    } else {
        // Flush dirty page cache & clean stale X11 locks before paused commit
        clean_guest_x11_locks(&cname).await;
        if inst.status == "running" {
            let _ = Command::new("docker")
                .args(["exec", &cname, "sync"])
                .output()
                .await;
        }

        // Commit incremental CoW layer from running/stopped Docker container (with --pause=true)
        let commit_out = Command::new("docker")
            .args(["commit", "--pause=true", &cname, &snap_ref])
            .output()
            .await;
        match commit_out {
            Ok(o) if o.status.success() => {
                if let Ok((200, info)) = docker_http_json("GET", &format!("/images/{}/json", urlencoding::encode(&snap_ref)), None).await {
                    if let Some(sz) = info["Size"].as_i64() {
                        size_mb = (sz / (1024 * 1024)).max(1);
                    }
                }
                "overlay2-cow"
            }
            Ok(o) => anyhow::bail!("Docker 快照失败: {}", String::from_utf8_lossy(&o.stderr)),
            Err(e) => return Err(e.into()),
        }
    };

    // Snapshot /workspace directory via CoW reflink if supported
    let inst_dir = state.config.data_dir.join("instances").join(&inst.name);
    let _ = std::fs::create_dir_all(&inst_dir);
    let ws_snap = state.config.data_dir.join("snapshots").join(&snap_id);
    copy_dir_cow(&inst_dir, &ws_snap)?;

    let now = Utc::now().to_rfc3339();
    sqlx::query(
        "INSERT INTO snapshots(id, instance_id, name, size_mb, backend, path, created_at) VALUES(?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&snap_id)
    .bind(&inst.id)
    .bind(&snap_name)
    .bind(size_mb)
    .bind(backend)
    .bind(&snap_ref)
    .bind(&now)
    .execute(&state.db)
    .await?;

    state
        .emit_event("ok", "快照", format!("已为 {} 创建 CoW 快照 {} ({})", inst.name, snap_name, snap_id))
        .await;

    Ok(json!({
        "id": snap_id,
        "instanceId": inst.id,
        "instanceName": inst.name,
        "name": snap_name,
        "sizeMb": size_mb,
        "backend": backend,
        "imageRef": snap_ref,
        "createdAt": now,
    }))
}

pub async fn clone_from_snapshot(state: &AppState, snap_id: &str, new_name: &str) -> Result<InstanceDto> {
    let snap_row: Option<(String, String, String)> = sqlx::query_as(
        "SELECT instance_id, name, path FROM snapshots WHERE id = ? OR name = ?",
    )
    .bind(snap_id)
    .bind(snap_id)
    .fetch_optional(&state.db)
    .await?;
    let (orig_inst_id, _snap_name, snap_image) = snap_row.context("快照不存在")?;

    let orig_meta: Option<(String, String, String, String, String, String, i64, i64, i64, String)> = sqlx::query_as(
        "SELECT name, kind, template_id, image, env_json, command_json, cpus, memory_mib, disk_mib, ports_json FROM instances WHERE id = ?",
    )
    .bind(&orig_inst_id)
    .fetch_optional(&state.db)
    .await?;
    let (_orig_name, kind, template_id, orig_image, env_json, cmd_json, cpus, memory_mib, disk_mib, ports_json) =
        orig_meta.context("原实例元数据缺失")?;

    let env_map: HashMap<String, String> = serde_json::from_str(&env_json).unwrap_or_default();
    let mut cmd_vec: Vec<String> = serde_json::from_str(&cmd_json).unwrap_or_default();
    let mut ports_vec: Vec<u16> = serde_json::from_str(&ports_json).unwrap_or_default();
    if let Some(tpl) = state.templates.iter().find(|t| t.id == template_id) {
        if cmd_vec.is_empty() {
            cmd_vec = tpl.command.clone();
        }
        if ports_vec.is_empty() {
            ports_vec = tpl.ports.clone();
        }
    }

    let image_to_use = if !snap_image.is_empty()
        && docker_http_json("GET", &format!("/images/{}/json", urlencoding::encode(&snap_image)), None)
            .await
            .map(|(c, _)| c == 200)
            .unwrap_or(false)
    {
        snap_image
    } else {
        anyhow::bail!("快照镜像不可用: {snap_image} (原镜像 {orig_image})")
    };

    let new_inst_dir = state.config.data_dir.join("instances").join(new_name);
    let ws_snap = state.config.data_dir.join("snapshots").join(snap_id);
    if ws_snap.is_dir() {
        copy_dir_cow(&ws_snap, &new_inst_dir)?;
    } else { anyhow::bail!("快照目录不存在: {}", ws_snap.display()); }
    let _ = std::fs::create_dir_all(&new_inst_dir);

    let orig_vol_json: String = sqlx::query_scalar("SELECT volumes_json FROM instances WHERE id = ?")
        .bind(&orig_inst_id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten()
        .unwrap_or_else(|| "[]".to_string());
    let orig_binds: Vec<String> = serde_json::from_str(&orig_vol_json).unwrap_or_default();
    let mut binds = vec![format!("{}:/workspace", new_inst_dir.display())];
    for b in orig_binds {
        if !b.ends_with(":/workspace") && !binds.contains(&b) {
            binds.push(b);
        }
    }

    let (runtime_ref, ip) = start_docker_container_spec(
        state,
        new_name,
        &image_to_use,
        &ports_vec,
        &env_map,
        &cmd_vec,
        &binds,
    )
    .await?;
    let status = "running".to_string();

    let new_id = format!("inst-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    let now = Utc::now().to_rfc3339();
    let primary_port = ports_vec.first().copied().unwrap_or(8080);

    sqlx::query(
        r#"INSERT INTO instances
           (id, name, kind, engine, template_id, image, status, ip, primary_port, cpus, memory_mib, disk_mib, tenant_id, node_id, runtime_ref, created_at, env_json, command_json, volumes_json, ports_json)
           VALUES(?, ?, ?, 'kiri-docker', ?, ?, ?, ?, ?, ?, ?, ?, 'default', ?, ?, ?, ?, ?, ?, ?)"#,
    )
    .bind(&new_id)
    .bind(new_name)
    .bind(&kind)
    .bind(&template_id)
    .bind(&image_to_use)
    .bind(&status)
    .bind(&ip)
    .bind(primary_port as i64)
    .bind(cpus)
    .bind(memory_mib)
    .bind(disk_mib)
    .bind(&state.config.node_id)
    .bind(&runtime_ref)
    .bind(&now)
    .bind(&env_json)
    .bind(&serde_json::to_string(&cmd_vec).unwrap_or_else(|_| "[]".to_string()))
    .bind(&serde_json::to_string(&binds).unwrap_or_else(|_| "[]".to_string()))
    .bind(&serde_json::to_string(&ports_vec).unwrap_or_else(|_| "[]".to_string()))
    .execute(&state.db)
    .await?;

    let dto = InstanceDto {
        id: new_id,
        name: new_name.to_string(),
        kind,
        engine: "kiri-docker".to_string(),
        template_id,
        image: image_to_use,
        status,
        ip,
        primary_port,
        cpus: cpus as u32,
        memory_mib: memory_mib as u64,
        disk_mib: disk_mib as u64,
        tenant_id: "default".to_string(),
        node_id: state.config.node_id.clone(),
        created_at: now,
    };

    let _ = discover_and_bind_ports(state, &dto, &ports_vec, &[]).await;
    state
        .emit_event("ok", "快照", format!("已从快照 {snap_id} 克隆实例 {new_name} 并继承配置与端口转发"))
        .await;
    Ok(dto)
}

pub async fn rollback_instance_snapshot(state: &AppState, inst_name: &str, snap_id: &str) -> Result<InstanceDto> {
    let inst = get_instance_by_name(state, inst_name)
        .await?
        .context("实例不存在")?;
    let snap_row: Option<(String, String)> = sqlx::query_as(
        "SELECT path, name FROM snapshots WHERE (id = ? OR name = ?) AND instance_id = ?",
    )
    .bind(snap_id)
    .bind(snap_id)
    .bind(&inst.id)
    .fetch_optional(&state.db)
    .await?;
    let (snap_image, snap_label) = snap_row.context("未找到对应实例的快照")?;

    let meta: (String, String, String, String) = sqlx::query_as(
        "SELECT env_json, command_json, volumes_json, ports_json FROM instances WHERE id = ?",
    )
    .bind(&inst.id)
    .fetch_one(&state.db)
    .await?;
    let env_map: HashMap<String, String> = serde_json::from_str(&meta.0).unwrap_or_default();
    let mut cmd_vec: Vec<String> = serde_json::from_str(&meta.1).unwrap_or_default();
    let mut binds: Vec<String> = serde_json::from_str(&meta.2).unwrap_or_default();
    let mut ports_vec: Vec<u16> = serde_json::from_str(&meta.3).unwrap_or_default();
    if let Some(tpl) = state.templates.iter().find(|t| t.id == inst.template_id) {
        if cmd_vec.is_empty() {
            cmd_vec = tpl.command.clone();
        }
        if ports_vec.is_empty() {
            ports_vec = tpl.ports.clone();
        }
    }

    let ws_snap = state.config.data_dir.join("snapshots").join(snap_id);
    if !ws_snap.is_dir() { anyhow::bail!("快照目录不存在: {}", ws_snap.display()); }
    let (image_status, _) = docker_http_json("GET", &format!("/images/{}/json", urlencoding::encode(&snap_image)), None).await?;
    if image_status != 200 { anyhow::bail!("快照镜像不可用: {snap_image}"); }
    let cname = format!("cyanbox-{}", inst.name);
    let _ = docker_http_json("POST", &format!("/containers/{cname}/stop?t=3"), None).await;
    let _ = docker_http_json("DELETE", &format!("/containers/{cname}?force=true"), None).await;

    // Restore /workspace CoW snapshot directory (discard dirty writes)
    let inst_dir = state.config.data_dir.join("instances").join(&inst.name);
    if ws_snap.is_dir() {
        copy_dir_cow(&ws_snap, &inst_dir)?;
    }
    if binds.is_empty() {
        binds.push(format!("{}:/workspace", inst_dir.display()));
    }

    let image_to_use = snap_image;

    let (cid, new_ip) = start_docker_container_spec(
        state,
        &inst.name,
        &image_to_use,
        &ports_vec,
        &env_map,
        &cmd_vec,
        &binds,
    )
    .await?;

    sqlx::query("UPDATE instances SET status = 'running', ip = ?, runtime_ref = ? WHERE id = ?")
        .bind(&new_ip)
        .bind(&cid)
        .bind(&inst.id)
        .execute(&state.db)
        .await?;

    // Refresh existing PortBindings loopback forwarders to point at new_ip without losing host_port or wuyuan_rules
    let pb_rows: Vec<(String, i64, i64)> = sqlx::query_as(
        "SELECT id, container_port, host_port FROM port_bindings WHERE instance_id = ?",
    )
    .bind(&inst.id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    for (pb_id, cport, hport) in pb_rows {
        let remote = format!("{new_ip}:{cport}");
        let _ = ensure_loopback_forwarder(state, &pb_id, hport as u16, &remote).await;
    }

    let updated = get_instance_by_name(state, &inst.name).await?.unwrap_or(inst);
    state
        .emit_event("ok", "快照", format!("实例 {} 已原地回滚至快照 {} ({snap_id})", updated.name, snap_label))
        .await;
    Ok(updated)
}

pub async fn gc_snapshot_artifacts(state: &AppState, snap_id: &str, snap_image: &str) {
    if !snap_id.is_empty() {
        let ws_snap = state.config.data_dir.join("snapshots").join(snap_id);
        if ws_snap.exists() {
            let _ = std::fs::remove_dir_all(&ws_snap);
        }
    }
    if snap_image.starts_with("cyanbox-snap/") {
        let inst_refs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM instances WHERE image = ?")
            .bind(snap_image)
            .fetch_one(&state.db)
            .await
            .unwrap_or(0);
        let snap_refs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM snapshots WHERE path = ?")
            .bind(snap_image)
            .fetch_one(&state.db)
            .await
            .unwrap_or(0);
        if inst_refs == 0 && snap_refs == 0 {
            let _ = docker_http_json(
                "DELETE",
                &format!("/images/{}?force=true", urlencoding::encode(snap_image)),
                None,
            )
            .await;
            let _ = docker_http_json("POST", "/images/prune?filters=%7B%22dangling%22%3A%5B%22true%22%5D%7D", None).await;
        }
    }
}

pub async fn list_volumes(state: &AppState) -> Vec<Value> {
    let rows: Vec<(String, String, String, String, String, i64, String, String)> = sqlx::query_as(
        "SELECT id, name, driver, mount_path, host_path, quota_gb, instance_name, created_at FROM volumes ORDER BY created_at DESC",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    rows.into_iter()
        .map(|r| {
            let used_mb = dir_size_bytes(std::path::Path::new(&r.4)) / (1024 * 1024);
            json!({
                "id": r.0,
                "name": r.1,
                "driver": r.2,
                "mount": r.3,
                "hostPath": r.4,
                "used": format!("{used_mb} MB"),
                "quota": format!("{} GiB", r.5),
                "quotaGb": r.5,
                "instanceName": r.6,
                "createdAt": r.7,
            })
        })
        .collect()
}

pub async fn create_volume(
    state: &AppState,
    name: &str,
    mount_path: &str,
    quota_gb: i64,
    instance_name: &str,
) -> Result<Value> {
    let clean = name.trim().to_string();
    if clean.is_empty() || !clean.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        anyhow::bail!("存储卷名称仅支持字母、数字、连字符和下划线");
    }
    if !mount_path.starts_with('/') || mount_path.contains(':') || mount_path.split('/').any(|part| part == "..") {
        anyhow::bail!("存储卷挂载路径必须是容器内的绝对路径");
    }
    let id = format!("vol-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    let host_path = state.config.data_dir.join("volumes").join(&clean);
    std::fs::create_dir_all(&host_path)?;
    let now = Utc::now().to_rfc3339();
    sqlx::query(
        "INSERT INTO volumes(id, name, driver, mount_path, host_path, quota_gb, instance_name, created_at) VALUES(?, ?, 'local-cow', ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&clean)
    .bind(mount_path)
    .bind(host_path.to_string_lossy().as_ref())
    .bind(quota_gb.max(1))
    .bind(instance_name)
    .bind(&now)
    .execute(&state.db)
    .await?;

    state
        .emit_event("ok", "存储", format!("已创建持久化存储卷 {clean} ({mount_path})"))
        .await;
    Ok(json!({
        "id": id,
        "name": clean,
        "driver": "local-cow",
        "mount": mount_path,
        "hostPath": host_path.to_string_lossy(),
        "used": "0 MB",
        "quota": format!("{quota_gb} GiB"),
        "instanceName": instance_name,
        "createdAt": now,
    }))
}

pub async fn delete_volume(state: &AppState, id_or_name: &str) -> Result<()> {
    sqlx::query("DELETE FROM volumes WHERE id = ? OR name = ?")
        .bind(id_or_name)
        .bind(id_or_name)
        .execute(&state.db)
        .await?;
    Ok(())
}

fn dir_size_bytes(path: &std::path::Path) -> u64 {
    let mut total = 0u64;
    if let Ok(rd) = std::fs::read_dir(path) {
        for e in rd.flatten() {
            if let Ok(m) = e.metadata() {
                if m.is_dir() {
                    total += dir_size_bytes(&e.path());
                } else {
                    total += m.len();
                }
            }
        }
    }
    total
}

pub async fn get_instance_logs(state: &AppState, name: &str) -> Result<String> {
    get_instance_logs_tail(state, name, 150).await
}

pub async fn get_instance_logs_tail(state: &AppState, name: &str, tail: usize) -> Result<String> {
    let inst = get_instance_by_name(state, name).await?.context("实例不存在")?;
    let tail_str = tail.clamp(1, 2000).to_string();
    if inst.kind == "binary" {
        let home_dir = std::env::var("HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| state.config.data_dir.clone());
        let app_log = home_dir.join(".cyanbox").join("apps").join(&inst.name).join("app.log");
        if let Ok(txt) = tokio::fs::read_to_string(&app_log).await {
            let lines: Vec<&str> = txt.lines().collect();
            let n = tail.clamp(1, 2000);
            let slice = if lines.len() > n { &lines[lines.len() - n..] } else { &lines[..] };
            return Ok(slice.join("\n"));
        }
        return Ok(String::new());
    }
    if inst.engine == "a3s-box" {
        if let Some((a3s_bin, a3s_dir)) = crate::supervisor::resolve_sidecar_binary("a3s-box") {
            let mut cmd = Command::new(&a3s_bin);
            apply_sidecar_env(&mut cmd, a3s_dir.as_deref());
            if let Ok(out) = cmd.args(["logs", "--tail", &tail_str, &format!("cyanbox-{}", inst.name)]).output().await {
                let mut txt = String::from_utf8_lossy(&out.stdout).to_string();
                let err = String::from_utf8_lossy(&out.stderr);
                if !err.is_empty() {
                    if !txt.is_empty() { txt.push('\n'); }
                    txt.push_str(&err);
                }
                if !txt.trim().is_empty() {
                    return Ok(txt);
                }
            }
        }
    }
    for cname in [format!("cyanbox-{}", inst.name), inst.name.clone()] {
        if let Ok(out) = crate::logging::run_logged_command(
            "docker",
            None,
            &["logs", "--tail", &tail_str, &cname],
            &[],
            None,
        )
        .await
        {
            if out.status.success() || !out.stdout.is_empty() || !out.stderr.is_empty() {
                let mut txt = String::from_utf8_lossy(&out.stdout).to_string();
                let err = String::from_utf8_lossy(&out.stderr);
                if !err.is_empty() {
                    if !txt.is_empty() { txt.push('\n'); }
                    txt.push_str(&err);
                }
                if !txt.trim().is_empty() {
                    return Ok(txt);
                }
            }
        }
    }
    let home_dir = std::env::var("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| state.config.data_dir.clone());
    let app_log = home_dir.join(".cyanbox").join("apps").join(&inst.name).join("app.log");
    let console_log = state.config.data_dir.join("instances").join(&inst.name).join("console.log");
    for log_file in [&app_log, &console_log] {
        if let Ok(txt) = tokio::fs::read_to_string(log_file).await {
            if !txt.trim().is_empty() {
                let lines: Vec<&str> = txt.lines().collect();
                let n = tail.clamp(1, 2000);
                let slice = if lines.len() > n { &lines[lines.len() - n..] } else { &lines[..] };
                return Ok(slice.join("\n"));
            }
        }
    }
    Ok(format!("[{}] 实例 {} ({} / {}) 状态: {}", chrono::Utc::now().to_rfc3339(), inst.name, inst.kind, inst.engine, inst.status))
}

pub async fn get_instance_stats(state: &AppState, name: &str) -> Result<Value> {
    let inst = get_instance_by_name(state, name).await?.context("实例不存在")?;
    let cname = format!("cyanbox-{}", inst.name);
    let inst_dir = state.config.data_dir.join("instances").join(&inst.name);
    let disk_used_mib = (dir_size_bytes(&inst_dir) as f64) / (1024.0 * 1024.0);
    let mut cpu_pct = 0.0_f64;
    let mut mem_used_mib = 0.0_f64;

    if let Ok((code, val)) = docker_http_json("GET", &format!("/containers/{cname}/stats?stream=false"), None).await {
        if (200..300).contains(&code) {
            let cpu_delta = val["cpu_stats"]["cpu_usage"]["total_usage"].as_f64().unwrap_or(0.0)
                - val["precpu_stats"]["cpu_usage"]["total_usage"].as_f64().unwrap_or(0.0);
            let sys_delta = val["cpu_stats"]["system_cpu_usage"].as_f64().unwrap_or(0.0)
                - val["precpu_stats"]["system_cpu_usage"].as_f64().unwrap_or(0.0);
            let cpus = val["cpu_stats"]["online_cpus"].as_f64().unwrap_or(inst.cpus as f64).max(1.0);
            if sys_delta > 0.0 && cpu_delta >= 0.0 {
                cpu_pct = ((cpu_delta / sys_delta) * cpus * 1000.0).round() / 10.0;
            }
            let mem_usage = val["memory_stats"]["usage"].as_f64().unwrap_or(0.0);
            mem_used_mib = (mem_usage / (1024.0 * 1024.0) * 10.0).round() / 10.0;
        }
    }

    Ok(json!({
        "ok": true,
        "name": inst.name,
        "status": inst.status,
        "cpuPct": cpu_pct,
        "memUsedMib": mem_used_mib,
        "memTotalMib": inst.memory_mib,
        "diskUsedMib": (disk_used_mib * 10.0).round() / 10.0,
        "diskTotalMib": inst.disk_mib,
    }))
}

pub async fn export_instance_oci_tar_gz(state: &AppState, name: &str) -> Result<Vec<u8>> {
    let inst = get_instance_by_name(state, name).await?.context("实例不存在")?;
    let export_dir = state.config.data_dir.join("exports");
    let _ = tokio::fs::create_dir_all(&export_dir).await;
    let out_path = export_dir.join(format!("{}.oci.tar.gz", inst.name));
    let cname = format!("cyanbox-{}", inst.name);
    let snap_tag = format!("cyanbox-export/{}:latest", inst.name);

    // If Docker container exists, commit + docker save | gzip
    let committed = tokio::process::Command::new("docker")
        .args(["commit", &cname, &snap_tag])
        .output()
        .await;
    if committed.as_ref().map(|o| o.status.success()).unwrap_or(false) {
        let cmd = format!(
            "docker save '{}' | gzip -c > '{}'",
            snap_tag.replace('\'', ""),
            out_path.display()
        );
        let st = tokio::process::Command::new("sh").args(["-c", &cmd]).status().await?;
        if st.success() {
            return Ok(tokio::fs::read(&out_path).await?);
        }
    }

    // Fallback / MicroVM rootfs archive: create valid gzipped tar containing OCI manifest + instance workspace
    let inst_dir = state.config.data_dir.join("instances").join(&inst.name);
    let _ = tokio::fs::create_dir_all(&inst_dir).await;
    let meta_path = inst_dir.join("oci-manifest.json");
    let _ = tokio::fs::write(
        &meta_path,
        serde_json::to_string_pretty(&json!({
            "schemaVersion": 2,
            "name": inst.name,
            "image": inst.image,
            "kind": inst.kind,
            "templateId": inst.template_id,
            "cpus": inst.cpus,
            "memoryMib": inst.memory_mib,
            "diskMib": inst.disk_mib
        }))?,
    )
    .await;
    let file = std::fs::File::create(&out_path)?;
    let enc = flate2::write::GzEncoder::new(file, flate2::Compression::default());
    let mut tar = tar::Builder::new(enc);
    tar.append_dir_all(".", &inst_dir)?;
    let enc = tar.into_inner()?;
    enc.finish()?;
    Ok(tokio::fs::read(&out_path).await?)
}

pub async fn import_instance_oci_tar_gz(
    state: &AppState,
    name: &str,
    tar_bytes: &[u8],
    tenant_id: &str,
) -> Result<InstanceDto> {
    let clean: String = name.trim().chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c.to_ascii_lowercase() } else { '-' }).collect();
    if clean.is_empty() {
        anyhow::bail!("无效的实例名称");
    }
    let import_dir = state.config.data_dir.join("imports");
    let _ = tokio::fs::create_dir_all(&import_dir).await;
    let tar_path = import_dir.join(format!("{clean}.tar.gz"));
    tokio::fs::write(&tar_path, tar_bytes).await?;

    let mut image_ref = format!("cyanbox-import/{clean}:latest");
    // Try docker load first if valid docker save tarball
    if let Ok(out) = tokio::process::Command::new("docker")
        .args(["load", "-i"])
        .arg(&tar_path)
        .output()
        .await
    {
        if out.status.success() {
            let txt = String::from_utf8_lossy(&out.stdout);
            if let Some(line) = txt.lines().find(|l| l.contains("Loaded image:")) {
                if let Some(img) = line.split("Loaded image:").nth(1) {
                    image_ref = img.trim().to_string();
                }
            }
        }
    }

    // Also extract workspace/manifest to instances/<clean>
    let inst_dir = state.config.data_dir.join("instances").join(&clean);
    let _ = tokio::fs::create_dir_all(&inst_dir).await;
    if let Ok(f) = std::fs::File::open(&tar_path) {
        let dec = flate2::read::GzDecoder::new(f);
        let mut archive = tar::Archive::new(dec);
        let _ = archive.unpack(&inst_dir);
    }

    let mut tpl_id = "custom".to_string();
    if let Ok(m_txt) = tokio::fs::read_to_string(inst_dir.join("oci-manifest.json")).await {
        if let Ok(mv) = serde_json::from_str::<Value>(&m_txt) {
            if let Some(t) = mv["templateId"].as_str().filter(|s| !s.is_empty()) {
                tpl_id = t.to_string();
            }
            if image_ref.starts_with("cyanbox-import/") {
                if let Some(im) = mv["image"].as_str().filter(|s| !s.is_empty()) {
                    image_ref = im.to_string();
                }
            }
        }
    }

    create_and_start_instance(
        state,
        &clean,
        &tpl_id,
        Some("container"),
        Some(&image_ref),
        tenant_id,
        vec![80],
    )
    .await
}
