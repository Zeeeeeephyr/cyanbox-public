use std::time::Duration;

use anyhow::{Context, Result};
use base64::Engine;
use chrono::Utc;
use ed25519_dalek::Signer;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tracing::{info, warn};

use crate::auth::sha256_hex;
use crate::config::NodeRole;
use crate::db::{get_setting, set_setting};
use crate::state::AppState;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WuYuanRuleDto {
    pub id: String,
    #[serde(rename = "instanceId")]
    pub instance_id: String,
    pub port: u16,
    pub name: String,
    pub proto: String,
    pub target: String,
    pub subdomain: String,
    pub policy: String,
    pub cli: String,
    pub enabled: bool,
    pub node_id: String,
}

pub fn wuyuan_base(port: u16) -> String {
    format!("http://127.0.0.1:{port}")
}

pub async fn get_wuyuan_mode(state: &AppState) -> String {
    get_setting(&state.db, "wuyuan_mode")
        .await
        .unwrap_or_else(|| "direct2053".to_string())
}

pub async fn get_wuyuan_prefix(state: &AppState) -> String {
    get_setting(&state.db, "wuyuan_prefix")
        .await
        .unwrap_or_else(|| {
            if state.config.role == NodeRole::SuperAdmin {
                state.config.hub_prefix.clone()
            } else {
                format!("cb-{}", &state.config.node_id[5..11.min(state.config.node_id.len())])
            }
        })
}

pub async fn fetch_daemon_status(state: &AppState) -> Value {
    let base = wuyuan_base(state.config.wuyuan_port);
    match state.http.get(format!("{base}/api/status")).send().await {
        Ok(resp) if resp.status().is_success() => {
            resp.json::<Value>().await.unwrap_or_else(|_| json!({"running": false}))
        }
        _ => json!({ "running": false }),
    }
}

pub async fn ensure_gateway_up(state: &AppState, prefix: &str, mode: &str) -> Result<Value> {
    let _ = set_setting(&state.db, "wuyuan_prefix", prefix).await;
    let _ = set_setting(&state.db, "wuyuan_mode", mode).await;
    let base = wuyuan_base(state.config.wuyuan_port);
    let gw_mode = if mode == "direct2053" { "ipv4" } else { "tunnel" };

    for _ in 0..40 {
        if tokio::net::TcpStream::connect(("127.0.0.1", state.config.wuyuan_port)).await.is_ok() { break; }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }

    let res = state
        .http
        .post(format!("{base}/api/up"))
        .json(&json!({ "prefix": prefix, "mode": gw_mode }))
        .send()
        .await;

    match res {
        Ok(r) => {
            let status = r.status();
            let val = r.json::<Value>().await.unwrap_or(Value::Null);
            if status.is_success() {
                state
                    .emit_event("ok", "网关", format!("无垣网关上线前缀 {prefix} ({gw_mode})"))
                    .await;
                Ok(val)
            } else {
                Ok(json!({ "ok": false, "prefix": prefix, "mode": mode, "daemon": val }))
            }
        }
        Err(e) => Ok(json!({ "ok": false, "prefix": prefix, "mode": mode, "error": e.to_string() })),
    }
}

pub async fn expose_port_rule(
    state: &AppState,
    instance_id: &str,
    port: u16,
    proto: &str,
    target: &str,
    label: &str,
    policy: &str,
    tenant_id: &str,
    custom_prefix: Option<&str>,
) -> Result<WuYuanRuleDto> {
    let prefix = match custom_prefix {
        Some(p) if !p.trim().is_empty() => p.trim().to_lowercase(),
        _ => get_wuyuan_prefix(state).await,
    };
    let proto_norm = if proto.eq_ignore_ascii_case("tcp") { "tcp" } else { "http" };
    let policy_norm = if policy == "public" { "public" } else { "protected" };

    let resolved_inst: Option<(String, String)> = if instance_id.is_empty() {
        None
    } else {
        sqlx::query_as("SELECT id, name FROM instances WHERE id = ? OR name = ? LIMIT 1")
            .bind(instance_id)
            .bind(instance_id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten()
    };
    let effective_inst_id = resolved_inst
        .as_ref()
        .map(|r| r.0.as_str())
        .unwrap_or(instance_id);
    let effective_inst_name = resolved_inst
        .as_ref()
        .map(|r| r.1.as_str())
        .unwrap_or(instance_id);

    let mut upstream_target = if target.trim().is_empty() {
        format!("127.0.0.1:{port}")
    } else {
        target.trim().to_string()
    };

    // Resolve or allocate a 30000-60000 high loopback port compliant with WuYuan commons rules (HTTP >= 3000)
    let id = format!("wy-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    let existing_row: Option<(String, i64)> = sqlx::query_as(
        "SELECT id, port FROM wuyuan_rules WHERE (port = ? OR target = ?) AND instance_id = ?",
    )
    .bind(port as i64)
    .bind(&upstream_target)
    .bind(effective_inst_id)
    .fetch_optional(&state.db)
    .await?;

    let final_id = existing_row.as_ref().map(|r| r.0.clone()).unwrap_or(id);

    let target_port_opt = upstream_target
        .strip_prefix("127.0.0.1:")
        .or_else(|| upstream_target.strip_prefix("localhost:"))
        .and_then(|s| s.parse::<u16>().ok());

    let mut inspected_hp: Option<u16> = None;
    if !effective_inst_id.is_empty() {
        if let Some(pb_hp) = sqlx::query_scalar::<_, i64>(
            "SELECT host_port FROM port_bindings WHERE instance_id = ? AND (container_port = ? OR host_port = ?) ORDER BY (host_port >= 30000) DESC, host_port DESC LIMIT 1",
        )
        .bind(effective_inst_id)
        .bind(port as i64)
        .bind(port as i64)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten()
        {
            if pb_hp > 0 {
                inspected_hp = Some(pb_hp as u16);
            }
        }
        if inspected_hp.is_none() {
            let cname = crate::compute::resolve_docker_container_name(state, effective_inst_name).await;
            let live_ports = crate::gitci::inspect_container_host_ports(&cname).await;
            if let Some((_, hp, _)) = live_ports.into_iter().find(|(cp, _, _)| *cp == port) {
                if hp > 0 {
                    inspected_hp = Some(hp);
                }
            }
        }
    }

    let expose_port: u16 = if let Some(hp) = inspected_hp {
        upstream_target = format!("127.0.0.1:{hp}");
        hp
    } else if let Some(tp) = target_port_opt.filter(|&p| (30000..=60000).contains(&p)) {
        tp
    } else if instance_id.is_empty() && port >= 3000 && target_port_opt == Some(port) {
        // Control plane self-registration (e.g. 127.0.0.1:8090)
        port
    } else if let Some(prev_hp) = existing_row.as_ref().map(|r| r.1 as u16).filter(|&p| (30000..=60000).contains(&p)) {
        crate::compute::ensure_loopback_forwarder(state, &format!("wy-fwd-{final_id}"), prev_hp, &upstream_target).await?;
        prev_hp
    } else {
        let hp = crate::compute::allocate_loopback_port(state, port).await;
        crate::compute::ensure_loopback_forwarder(state, &format!("wy-fwd-{final_id}"), hp, &upstream_target).await?;
        hp
    };

    // Check the service and the forwarding endpoint before publishing any URL.
    let direct_target: Option<(String, i64)> = sqlx::query_as(
        "SELECT i.ip, p.container_port FROM port_bindings p JOIN instances i ON i.id = p.instance_id WHERE i.id = ? AND p.host_port = ?",
    ).bind(effective_inst_id).bind(expose_port as i64).fetch_optional(&state.db).await?;
    let probe_target = if inspected_hp.is_some() { upstream_target.clone() } else { direct_target.map(|(ip, p)| format!("{ip}:{p}")).unwrap_or_else(|| upstream_target.clone()) };
    let mut upstream_ready = false;
    let mut last_tcp_err = String::new();
    for _ in 0..10 {
        match tokio::time::timeout(Duration::from_secs(1), tokio::net::TcpStream::connect(&probe_target)).await {
            Ok(Ok(_)) => {
                upstream_ready = true;
                break;
            }
            Ok(Err(e)) => last_tcp_err = e.to_string(),
            Err(_) => last_tcp_err = "TCP connect timeout (1s)".to_string(),
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    if !upstream_ready {
        if let Some(h) = state.loopbacks.write().await.remove(&format!("wy-fwd-{final_id}")) { h.abort(); }
        let diag = diagnose_upstream_failure(state, instance_id, &probe_target, &last_tcp_err).await;
        anyhow::bail!("{diag}");
    }
    if proto_norm == "http" {
        let client = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(3)).build()?;
        let http_url = format!("http://127.0.0.1:{expose_port}/");
        match client.get(&http_url).send().await {
            Ok(response) if response.status().is_server_error() => {
                let diag = diagnose_upstream_failure(state, instance_id, &probe_target, &format!("HTTP {}", response.status())).await;
                anyhow::bail!("{diag}");
            }
            Err(e) => {
                let diag = diagnose_upstream_failure(state, instance_id, &probe_target, &format!("HTTP probe error: {e}")).await;
                anyhow::bail!("{diag}");
            }
            Ok(_) => {}
        }
    } else {
        if let Err(e) = tokio::time::timeout(Duration::from_secs(2), tokio::net::TcpStream::connect(("127.0.0.1", expose_port))).await {
            let diag = diagnose_upstream_failure(state, instance_id, &probe_target, &format!("回环 TCP 探活超时: {e}")).await;
            anyhow::bail!("{diag}");
        }
    }
    crate::logging::log_event("upstream_probe", "info", json!({
        "instance_id": instance_id,
        "probe_target": probe_target,
        "expose_port": expose_port,
        "proto": proto_norm,
        "ready": true
    }));

    let cli = if proto_norm == "tcp" {
        format!("commons expose {expose_port} --type tcp")
    } else if policy_norm == "public" {
        format!("commons expose {expose_port} --public")
    } else {
        format!("commons expose {expose_port}")
    };

    let base = wuyuan_base(state.config.wuyuan_port);
    let mut subdomain = if custom_prefix.is_some() && (expose_port == 80 || expose_port == 8080 || expose_port == 8090) {
        format!("{prefix}-commons.3417087.xyz")
    } else {
        format!("{expose_port}-{prefix}-commons.3417087.xyz")
    };

    // Call real WuYuan commons daemon 127.0.0.1:19527 with 30000+ high loopback port
    let resp = state
        .http
        .post(format!("{base}/api/expose"))
        .json(&json!({
            "port": expose_port,
            "type": proto_norm,
            "public": policy_norm == "public",
            "target": format!("127.0.0.1:{expose_port}"),
        }))
        .send()
        .await.context("无法连接无垣网关")?;
    if !resp.status().is_success() {
        let status = resp.status();
        let detail = resp.text().await.unwrap_or_default();
        anyhow::bail!("无垣网关曝光失败 ({status}): {detail}");
    }
    {
            if let Ok(v) = resp.json::<Value>().await {
                if let Some(host) = v["hostname"]
                    .as_str()
                    .or_else(|| v["proxyUrl"].as_str().and_then(|u| u.strip_prefix("https://")))
                {
                    if !host.is_empty() {
                        subdomain = host.to_string();
                    }
                }
            }
    }

    sqlx::query(
        r#"INSERT INTO wuyuan_rules
           (id, instance_id, port, name, proto, target, subdomain, policy, cli, enabled, tenant_id, node_id)
           VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, 1, ?, ?)
           ON CONFLICT(id) DO UPDATE SET
             port = excluded.port, name = excluded.name, proto = excluded.proto, target = excluded.target,
             subdomain = excluded.subdomain, policy = excluded.policy, cli = excluded.cli, enabled = 1"#,
    )
    .bind(&final_id)
    .bind(instance_id)
    .bind(expose_port as i64)
    .bind(label)
    .bind(proto_norm)
    .bind(&upstream_target)
    .bind(&subdomain)
    .bind(policy_norm)
    .bind(&cli)
    .bind(tenant_id)
    .bind(&state.config.node_id)
    .execute(&state.db)
    .await?;

    state
        .emit_event("ok", "网关", format!("已上线 {label} (127.0.0.1:{expose_port} -> {upstream_target}) -> https://{subdomain}"))
        .await;

    Ok(WuYuanRuleDto {
        id: final_id,
        instance_id: instance_id.to_string(),
        port: expose_port,
        name: label.to_string(),
        proto: proto_norm.to_string(),
        target: upstream_target,
        subdomain,
        policy: policy_norm.to_string(),
        cli,
        enabled: true,
        node_id: state.config.node_id.clone(),
    })
}

pub async fn update_rule_policy(state: &AppState, id_or_port: &str, policy: &str) -> Result<String> {
    let policy_norm = if policy == "public" { "public" } else { "protected" };
    let port_num: Option<i64> = id_or_port.parse().ok();

    let row: Option<(String, i64)> = if let Some(p) = port_num {
        sqlx::query_as("SELECT id, port FROM wuyuan_rules WHERE id = ? OR port = ?")
            .bind(id_or_port)
            .bind(p)
            .fetch_optional(&state.db)
            .await?
    } else {
        sqlx::query_as("SELECT id, port FROM wuyuan_rules WHERE id = ?")
            .bind(id_or_port)
            .fetch_optional(&state.db)
            .await?
    };

    let (rule_id, port) = row.context("未找到对应穿透规则")?;
    let cli = format!("commons policy {port} {policy_norm}");

    let base = wuyuan_base(state.config.wuyuan_port);
    let _ = state
        .http
        .post(format!("{base}/api/policy"))
        .json(&json!({ "port": port, "auth": policy_norm }))
        .send()
        .await;

    sqlx::query("UPDATE wuyuan_rules SET policy = ? WHERE id = ?")
        .bind(policy_norm)
        .bind(&rule_id)
        .execute(&state.db)
        .await?;

    state
        .emit_event("ok", "网关", format!("端口 {port} 策略切换为 {policy_norm}"))
        .await;
    Ok(cli)
}

pub async fn delete_rule(state: &AppState, id: &str) -> Result<()> {
    let port: Option<i64> = sqlx::query_scalar("SELECT port FROM wuyuan_rules WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    if let Some(h) = state.loopbacks.write().await.remove(&format!("wy-fwd-{id}")) {
        h.abort();
    }
    if let Some(p) = port {
        let base = wuyuan_base(state.config.wuyuan_port);
        let _ = state
            .http
            .post(format!("{base}/api/unexpose"))
            .json(&json!({ "id": id, "port": p }))
            .send()
            .await;
    }
    sqlx::query("DELETE FROM wuyuan_rules WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await?;
    Ok(())
}

pub fn spawn_cluster_hub_and_heartbeat(state: AppState) {
    tokio::spawn(async move {
        // Brief startup wait for commons & local server bind
        tokio::time::sleep(Duration::from_secs(2)).await;

        let listen_port = state
            .config
            .listen
            .rsplit(':')
            .next()
            .and_then(|p| p.parse::<u16>().ok())
            .unwrap_or(8090);

        if state.config.role == NodeRole::SuperAdmin {
            // SuperAdmin master node: register self + expose master hub prefix via WuYuan
            let prefix = state.config.hub_prefix.clone();
            let _ = ensure_gateway_up(&state, &prefix, "tunnel").await;
            let _ = expose_port_rule(
                &state,
                "",
                listen_port,
                "http",
                &format!("127.0.0.1:{listen_port}"),
                "CyanBox SuperAdmin 主控",
                "protected",
                "default",
                Some(&prefix),
            )
            .await;

            // Register self in cluster_nodes
            let now = Utc::now().to_rfc3339();
            let _ = sqlx::query(
                r#"INSERT INTO cluster_nodes(node_id, name, pubkey, endpoint_url, wuyuan_url, status, role, last_seen, meta_json)
                   VALUES(?, ?, ?, ?, ?, 'online', 'SuperAdmin', ?, ?)
                   ON CONFLICT(node_id) DO UPDATE SET status='online', last_seen=excluded.last_seen, wuyuan_url=excluded.wuyuan_url"#,
            )
            .bind(&state.config.node_id)
            .bind(&state.config.node_name)
            .bind(&state.config.ed25519_pubkey_b64)
            .bind(format!("http://127.0.0.1:{listen_port}"))
            .bind(&state.config.hub_url)
            .bind(&now)
            .bind(json!({ "hub_prefix": prefix, "os": std::env::consts::OS }).to_string())
            .execute(&state.db)
            .await;
            info!("SuperAdmin 主控已启用，默认汇聚地址: {}", state.config.hub_url);
            return;
        }

        // Default Admin node: periodically heartbeat to SuperAdmin Hub with Ed25519 signature
        let prefix = get_wuyuan_prefix(&state).await;
        let _ = ensure_gateway_up(&state, &prefix, &get_wuyuan_mode(&state).await).await;
        let _ = expose_port_rule(
            &state,
            "",
            listen_port,
            "http",
            &format!("127.0.0.1:{listen_port}"),
            "CyanBox 节点控制台",
            "protected",
            "default",
            Some(&prefix),
        )
        .await;

        let mut interval = tokio::time::interval(Duration::from_secs(20));
        loop {
            interval.tick().await;
            if let Err(e) = send_node_heartbeat(&state, listen_port).await {
                warn!("节点向主控 {} 发送心跳暂不可达: {e}", state.config.hub_url);
            }
        }
    });
}

pub async fn send_node_heartbeat(state: &AppState, listen_port: u16) -> Result<()> {
    let daemon = fetch_daemon_status(state).await;
    let fallback_prefix = get_wuyuan_prefix(state).await;
    let wuyuan_url = daemon["proxyUrl"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("https://{fallback_prefix}-commons.3417087.xyz"));

    let instances: Vec<(String, String, String, String, String, String, String, String, i64, i64, i64, i64)> = sqlx::query_as(
        "SELECT id, name, kind, engine, template_id, image, status, ip, primary_port, cpus, memory_mib, disk_mib FROM instances",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let rules: Vec<(String, i64, String, String, String)> = sqlx::query_as(
        "SELECT id, port, name, subdomain, policy FROM wuyuan_rules",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let ts = Utc::now().timestamp();
    let sys_snap = crate::ops::collect_system_snapshot(state);
    let node_ip = state
        .config
        .public_ip
        .clone()
        .or_else(|| std::env::var("CYANBOX_PUBLIC_IP").ok().filter(|s| !s.trim().is_empty()))
        .or_else(|| {
            std::process::Command::new("sh")
                .args(["-c", "ip -4 route get 1.1.1.1 2>/dev/null | awk '{for(i=1;i<=NF;i++) if($i==\"src\"){print $(i+1); exit}}'"])
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .filter(|s| !s.is_empty() && s != "127.0.0.1")
        })
        .unwrap_or_else(|| "127.0.0.1".to_string());
    let payload = json!({
        "node_id": state.config.node_id,
        "name": state.config.node_name,
        "pubkey": state.config.ed25519_pubkey_b64,
        "hub_key": state.config.hub_key.clone().unwrap_or_default(),
        "endpoint_url": format!("http://{node_ip}:{listen_port}"),
        "wuyuan_url": wuyuan_url,
        "role": "Admin",
        "timestamp": ts,
        "meta": {
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "cpuPct": sys_snap["cpuPct"],
            "memPct": sys_snap["memPct"],
            "diskPct": sys_snap["diskPct"],
            "netRxMbps": sys_snap["io"]["netRxMbps"],
            "netTxMbps": sys_snap["io"]["netTxMbps"],
            "powerWatts": sys_snap["powerWatts"],
        },
        "instances": instances.into_iter().map(|i| json!({
            "id": i.0,
            "name": i.1,
            "kind": i.2,
            "engine": i.3,
            "templateId": i.4,
            "image": i.5,
            "status": i.6,
            "ip": i.7,
            "primaryPort": i.8,
            "vcpu": i.9,
            "ramGiB": (i.10 as f64 / 1024.0 * 10.0).round() / 10.0,
            "cowGiB": (i.11 as f64 / 1024.0 * 10.0).round() / 10.0,
        })).collect::<Vec<_>>(),
        "rules": rules.into_iter().map(|r| json!({
            "id": r.0, "port": r.1, "name": r.2, "subdomain": r.3, "policy": r.4
        })).collect::<Vec<_>>(),
    });

    let body_str = serde_json::to_string(&payload)?;
    let msg = format!("{}:{ts}:{}", state.config.node_id, sha256_hex(body_str.as_bytes()));
    let sig = state.config.ed25519_signing_key.sign(msg.as_bytes());
    let sig_b64 = base64::engine::general_purpose::STANDARD.encode(sig.to_bytes());

    let (hub_base, hub_query) = state
        .config
        .hub_url
        .split_once('?')
        .map(|(b, q)| (b.trim_end_matches('/'), Some(q)))
        .unwrap_or((state.config.hub_url.trim_end_matches('/'), None));
    let hub_endpoint = match hub_query {
        Some(q) if !q.is_empty() => format!("{hub_base}/api/v1/cluster/heartbeat?{q}"),
        _ => format!("{hub_base}/api/v1/cluster/heartbeat"),
    };
    let mut req_builder = state
        .http
        .post(&hub_endpoint)
        .header("Content-Type", "application/json")
        .header("X-CyanBox-Signature", sig_b64);
    if let Some(q) = hub_query {
        if let Some(tok) = q.strip_prefix("token=") {
            req_builder = req_builder.bearer_auth(tok);
        }
    }
    let resp = req_builder
        .body(body_str)
        .send()
        .await?;

    if !resp.status().is_success() {
        anyhow::bail!("HTTP {}", resp.status());
    }
    if let Ok(v) = resp.json::<Value>().await {
        if let Some(tok) = v["wuyuanConfig"]["hubToken"].as_str().filter(|s| !s.trim().is_empty()) {
            let _ = set_setting(&state.db, "wuyuan_hub_token", tok.trim()).await;
            if let Ok(home) = std::env::var("HOME") {
                let env_dir = std::path::PathBuf::from(home).join(".cyanbox");
                let _ = std::fs::create_dir_all(&env_dir);
                let env_path = env_dir.join(".env");
                let existing = std::fs::read_to_string(&env_path).unwrap_or_default();
                if !existing.contains(&format!("WUYUAN_HUB_TOKEN={}", tok.trim())) {
                    let mut lines: Vec<String> = existing
                        .lines()
                        .filter(|l| !l.starts_with("WUYUAN_HUB_TOKEN="))
                        .map(str::to_string)
                        .collect();
                    lines.push(format!("WUYUAN_HUB_TOKEN={}", tok.trim()));
                    let _ = std::fs::write(&env_path, format!("{}\n", lines.join("\n")));
                }
            }
        }
        if let Some(mode) = v["wuyuanConfig"]["mode"].as_str().filter(|s| !s.trim().is_empty()) {
            let cur_mode = get_wuyuan_mode(state).await;
            if cur_mode != mode {
                let prefix = get_wuyuan_prefix(state).await;
                let _ = ensure_gateway_up(state, &prefix, mode).await;
            }
        }
    }
    Ok(())
}

pub async fn diagnose_upstream_failure(
    state: &AppState,
    instance_id: &str,
    probe_target: &str,
    raw_err: &str,
) -> String {
    let inst_name: Option<String> = sqlx::query_scalar(
        "SELECT name FROM instances WHERE id = ? OR name = ? LIMIT 1",
    )
    .bind(instance_id)
    .bind(instance_id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();

    let mut container_state = "Unknown".to_string();
    let mut docker_tail = String::new();
    if let Some(name) = inst_name {
        for cname in [format!("cyanbox-{name}"), name.clone()] {
            if let Ok(out) = tokio::process::Command::new("docker")
                .args(["inspect", "--format", "{{.State.Status}}", &cname])
                .output()
                .await
            {
                if out.status.success() {
                    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if !s.is_empty() {
                        container_state = match s.as_str() {
                            "running" => "Up".to_string(),
                            "restarting" => "Restarting".to_string(),
                            "exited" | "dead" => "Exited".to_string(),
                            other => other.to_string(),
                        };
                    }
                    if let Ok(lout) = tokio::process::Command::new("docker")
                        .args(["logs", "--tail", "30", &cname])
                        .output()
                        .await
                    {
                        let mut txt = String::from_utf8_lossy(&lout.stdout).to_string();
                        let err = String::from_utf8_lossy(&lout.stderr);
                        if !err.is_empty() {
                            if !txt.is_empty() {
                                txt.push('\n');
                            }
                            txt.push_str(&err);
                        }
                        docker_tail = txt.trim().to_string();
                    }
                    break;
                }
            }
        }
    }

    crate::logging::log_event(
        "upstream_probe",
        "error",
        json!({
            "instance_id": instance_id,
            "probe_target": probe_target,
            "container_state": container_state,
            "raw_error": raw_err,
            "docker_logs_tail30": docker_tail,
        }),
    );

    if docker_tail.is_empty() {
        format!("上游 {probe_target} 未就绪 | 容器状态: {container_state} | 错误: {raw_err}")
    } else {
        format!(
            "上游 {probe_target} 未就绪 | 容器状态: {container_state} | 错误: {raw_err}\n--- docker logs --tail 30 ---\n{docker_tail}"
        )
    }
}
