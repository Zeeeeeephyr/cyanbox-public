use std::convert::Infallible;
use std::process::Stdio;

use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{
        sse::{Event, KeepAlive, Sse},
        Html, IntoResponse, Response,
    },
    Json,
};
use chrono::Utc;
use futures_util::stream::Stream;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::process::Command;

use crate::auth::{sha256_hex, verify_ed25519_b64, AuthContext};
use crate::compute::{
    clone_from_snapshot, create_and_start_instance, create_and_start_instance_ext,
    create_cow_snapshot, create_volume, delete_instance_by_name, delete_volume,
    discover_and_bind_ports, docker_http_json, ensure_port_binding, gc_snapshot_artifacts,
    get_instance_by_name, instance_lifecycle_action, list_instance_ports, list_volumes,
    pull_image_with_progress, rollback_instance_snapshot,
};
use crate::config::NodeRole;
use crate::db::{get_setting, set_setting};
use crate::openapi::build_openapi_doc;
use crate::ops::{
    build_full_system_status, create_backup_archive, deploy_workerd_worker, kill_process_guarded,
    list_processes_with_dict, provision_database, run_clamav_scan, BackupReq,
};
use crate::state::{load_catalog_json, AppState};
use crate::storefront::{
    admin_decide_storefront_lease, apply_storefront, approve_storefront, build_status_payload,
    render_markdown_guide, StorefrontApplyReq,
};
use crate::wuyuan::{
    delete_rule, ensure_gateway_up, expose_port_rule, get_wuyuan_mode, get_wuyuan_prefix,
    update_rule_policy,
};

fn err_resp(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(json!({ "ok": false, "error": msg.into() }))).into_response()
}

fn serve_html_asset(filename: &str, embedded: &'static str) -> Response {
    if let Ok(web_dir) = std::env::var("CYANBOX_WEB_DIR") {
        let p = std::path::Path::new(&web_dir).join(filename);
        if p.is_file() {
            if let Ok(content) = std::fs::read_to_string(&p) {
                return Html(content).into_response();
            }
        }
    }
    Html(embedded).into_response()
}

pub async fn serve_index_html() -> Response {
    serve_html_asset("index.html", include_str!("../cyanbox/index.html"))
}

pub async fn serve_mobile_html() -> Response {
    serve_html_asset("mobile.html", include_str!("../cyanbox/mobile.html"))
}

#[derive(Deserialize, Default)]
pub struct NodeQuery {
    #[serde(rename = "nodeId")]
    pub node_id: Option<String>,
}

fn auth_hdr_str(headers: &HeaderMap) -> Option<&str> {
    headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok())
}

fn is_cyanbox_endpoint(ep: &str) -> bool {
    let ep = ep.trim();
    !ep.is_empty() && !ep.trim_end_matches('/').ends_with(":8120")
}

pub async fn resolve_remote_endpoint(state: &AppState, node_id: &str) -> Option<String> {
    let nid = node_id.trim();
    if nid.is_empty() || nid == "host" || nid == "local" || nid == state.config.node_id {
        return None;
    }
    let alt = nid.strip_prefix("node-").map(str::to_string).unwrap_or_else(|| format!("node-{nid}"));
    let ep: Option<String> = sqlx::query_scalar(
        "SELECT endpoint_url FROM cluster_nodes WHERE (node_id = ? OR node_id = ?) AND node_id != ?",
    )
    .bind(nid)
    .bind(&alt)
    .bind(&state.config.node_id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();
    ep.filter(|u| is_cyanbox_endpoint(u))
}

pub async fn resolve_remote_for_instance(
    state: &AppState,
    name: &str,
    node_id_hint: Option<&str>,
) -> Option<(String, String)> {
    if let Some(nid) = node_id_hint {
        if nid == state.config.node_id {
            return None;
        }
        if let Some(ep) = resolve_remote_endpoint(state, nid).await {
            return Some((nid.to_string(), ep));
        }
    }
    if matches!(get_instance_by_name(state, name).await, Ok(Some(_))) {
        return None;
    }
    let nodes: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT node_id, endpoint_url, instances_json FROM cluster_nodes WHERE node_id != ?",
    )
    .bind(&state.config.node_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    for (nid, ep, inst_json) in &nodes {
        if !is_cyanbox_endpoint(ep) {
            continue;
        }
        if let Ok(arr) = serde_json::from_str::<Vec<Value>>(inst_json) {
            if arr.iter().any(|x| x["name"].as_str() == Some(name) || x["id"].as_str() == Some(name)) {
                return Some((nid.clone(), ep.clone()));
            }
        }
    }
    for (nid, ep, _) in nodes {
        if !is_cyanbox_endpoint(&ep) {
            continue;
        }
        let probe = format!("{}/api/v1/instances/{}", ep.trim_end_matches('/'), urlencoding::encode(name));
        if let Ok(resp) = state.http.get(&probe).timeout(std::time::Duration::from_millis(1200)).send().await {
            if resp.status().is_success() {
                return Some((nid, ep));
            }
        }
    }
    None
}

async fn proxy_json_request(
    state: &AppState,
    endpoint: &str,
    method: reqwest::Method,
    path_and_query: &str,
    auth_header: Option<&str>,
    body: Option<Value>,
) -> Response {
    let url = format!("{}{}", endpoint.trim_end_matches('/'), path_and_query);
    let method_str = method.to_string();
    let mut req = state.http.request(method, &url).timeout(std::time::Duration::from_secs(15));
    if let Some(auth) = auth_header {
        req = req.header(header::AUTHORIZATION, auth);
    }
    if let Some(b) = body {
        req = req.json(&b);
    }
    match req.send().await {
        Ok(resp) => {
            let status = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
            crate::logging::log_event(
                "cluster_proxy",
                if status.is_success() { "info" } else { "warn" },
                json!({ "method": method_str, "url": url, "status": status.as_u16() }),
            );
            match resp.bytes().await {
                Ok(bytes) => {
                    if let Ok(val) = serde_json::from_slice::<Value>(&bytes) {
                        (status, Json(val)).into_response()
                    } else {
                        (status, bytes.to_vec()).into_response()
                    }
                }
                Err(e) => err_resp(StatusCode::BAD_GATEWAY, format!("读取远端响应失败: {e}")),
            }
        }
        Err(e) => {
            crate::logging::log_event(
                "cluster_proxy",
                "error",
                json!({ "method": method_str, "url": url, "error": e.to_string() }),
            );
            err_resp(StatusCode::BAD_GATEWAY, format!("远端节点代理失败: {e}"))
        }
    }
}

pub async fn get_openapi() -> Json<Value> {
    Json(build_openapi_doc())
}

pub async fn auth_session(
    axum::extract::ConnectInfo(addr): axum::extract::ConnectInfo<std::net::SocketAddr>,
    headers: axum::http::HeaderMap,
    State(state): State<AppState>,
) -> Json<Value> {
    let peer_is_loopback = addr.ip().is_loopback();
    if let Some(ctx) = crate::auth::resolve_optional_auth(peer_is_loopback, &headers, &state).await {
        Json(json!({
            "ok": true,
            "authenticated": true,
            "isLoopback": ctx.is_loopback_agent,
            "mode": "live",
            "role": ctx.role.as_str(),
            "roleZh": ctx.role.zh_label(),
            "tenantId": ctx.tenant_id
        }))
    } else {
        Json(json!({
            "ok": true,
            "authenticated": false,
            "isLoopback": false,
            "mode": "demo",
            "role": "Guest",
            "roleZh": "只读访客 (Demo)",
            "tenantId": "demo"
        }))
    }
}

pub async fn get_free_port(_auth: AuthContext) -> Json<Value> {
    let port = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .ok()
        .and_then(|l| l.local_addr().ok())
        .map(|a| a.port())
        .unwrap_or_else(|| 20000 + (rand::random::<u16>() % 20000));
    Json(json!({ "ok": true, "port": port }))
}

pub async fn get_resend_setting(_auth: AuthContext, State(state): State<AppState>) -> Json<Value> {
    let key = crate::db::get_setting(&state.db, "resend_api_key")
        .await
        .or_else(|| std::env::var("RESEND_API_KEY").ok())
        .unwrap_or_default();
    let configured = !key.trim().is_empty();
    let masked = if key.len() > 8 {
        format!("{}...{}", &key[..4], &key[key.len() - 4..])
    } else if configured {
        "****".to_string()
    } else {
        String::new()
    };
    Json(json!({ "ok": true, "configured": configured, "masked": masked }))
}

pub async fn put_resend_setting(
    _auth: AuthContext,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Json<Value> {
    let key = v["apiKey"].as_str().or_else(|| v["resendApiKey"].as_str()).unwrap_or("").trim().to_string();
    let _ = crate::db::set_setting(&state.db, "resend_api_key", &key).await;
    if !key.is_empty() {
        unsafe {
            std::env::set_var("RESEND_API_KEY", &key);
        }
    }
    Json(json!({ "ok": true, "configured": !key.is_empty() }))
}

pub async fn get_system(_auth: AuthContext, State(state): State<AppState>) -> Json<Value> {
    Json(build_full_system_status(&state).await)
}

// ============================================================================
// Cluster, Heartbeat & Tokens
// ============================================================================
pub async fn list_cluster_nodes(auth: AuthContext, State(state): State<AppState>) -> Json<Value> {
    if auth.is_super_admin() && state.config.role == NodeRole::SuperAdmin {
        // Deduplicate stale nodes (cyanbox-node-8, duplicate cyanbox-node-6) and ensure local node is named localhost
        let _ = sqlx::query("DELETE FROM cluster_nodes WHERE name IN ('cyanbox-node-8') OR (name = 'cyanbox-node-6' AND node_id != ?)")
            .bind(&state.config.node_id)
            .execute(&state.db)
            .await;
        let _ = sqlx::query("UPDATE cluster_nodes SET name = 'localhost' WHERE node_id = ?")
            .bind(&state.config.node_id)
            .execute(&state.db)
            .await;

        let local_snap = crate::ops::collect_system_snapshot(&state);
        let rows: Vec<(String, String, String, String, String, String, String, String, String, String, String, String)> = sqlx::query_as(
            "SELECT node_id, name, pubkey, endpoint_url, wuyuan_url, status, role, last_seen, meta_json, instances_json, rules_json, remark FROM cluster_nodes ORDER BY last_seen DESC",
        )
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();

        let mut nodes: Vec<Value> = Vec::with_capacity(rows.len());
        for r in rows {
            let mut meta = serde_json::from_str::<Value>(&r.8).unwrap_or(json!({}));
            if r.0 == state.config.node_id {
                meta["cpuPct"] = local_snap["cpuPct"].clone();
                meta["memPct"] = local_snap["memPct"].clone();
                meta["diskPct"] = local_snap["diskPct"].clone();
                meta["netRxMbps"] = local_snap["io"]["netRxMbps"].clone();
                meta["netTxMbps"] = local_snap["io"]["netTxMbps"].clone();
                meta["powerWatts"] = local_snap["powerWatts"].clone();
                meta["gpu"] = local_snap["gpu"].clone();
            } else if is_cyanbox_endpoint(&r.3) {
                let ep = r.3.trim_end_matches('/');
                if let Ok(Ok(resp)) = tokio::time::timeout(
                    std::time::Duration::from_millis(1800),
                    state.http.get(format!("{ep}/api/v1/system")).send(),
                )
                .await
                {
                    if let Ok(sys_val) = resp.json::<Value>().await {
                        if sys_val["ok"].as_bool().unwrap_or(false) {
                            meta["cpuPct"] = sys_val["cpuPct"].clone();
                            meta["memPct"] = sys_val["memPct"].clone();
                            meta["diskPct"] = sys_val["diskPct"].clone();
                            meta["netRxMbps"] = sys_val["io"]["netRxMbps"].clone();
                            meta["netTxMbps"] = sys_val["io"]["netTxMbps"].clone();
                            meta["powerWatts"] = sys_val["powerWatts"].clone();
                            meta["gpu"] = sys_val["gpu"].clone();
                            let _ = sqlx::query("UPDATE cluster_nodes SET meta_json = ? WHERE node_id = ?")
                                .bind(meta.to_string())
                                .bind(&r.0)
                                .execute(&state.db)
                                .await;
                        }
                    }
                }
            }
            nodes.push(json!({
                "nodeId": r.0,
                "name": r.1,
                "pubkey": r.2,
                "endpointUrl": r.3,
                "wuyuanUrl": r.4,
                "status": r.5,
                "role": r.6,
                "lastSeen": r.7,
                "remark": r.11,
                "meta": meta,
                "instances": serde_json::from_str::<Value>(&r.9).unwrap_or(json!([])),
                "rules": serde_json::from_str::<Value>(&r.10).unwrap_or(json!([])),
            }));
        }

        Json(json!({ "ok": true, "scope": "global", "nodes": nodes }))
    } else {
        let local_snap = crate::ops::collect_system_snapshot(&state);
        // Admin node: strictly isolated to local node only!
        let local_node = json!({
            "nodeId": state.config.node_id,
            "name": state.config.node_name,
            "pubkey": state.config.ed25519_pubkey_b64,
            "endpointUrl": format!("http://{}", state.config.listen),
            "wuyuanUrl": format!("https://{}-commons.3417087.xyz", get_wuyuan_prefix(&state).await),
            "status": "online",
            "role": "Admin",
            "lastSeen": Utc::now().to_rfc3339(),
            "meta": {
                "cpuPct": local_snap["cpuPct"],
                "memPct": local_snap["memPct"],
                "diskPct": local_snap["diskPct"],
                "netRxMbps": local_snap["io"]["netRxMbps"],
                "netTxMbps": local_snap["io"]["netTxMbps"],
                "powerWatts": local_snap["powerWatts"],
            }
        });
        Json(json!({ "ok": true, "scope": "local", "nodes": [local_node] }))
    }
}

#[derive(Deserialize)]
pub struct AddClusterNodeReq {
    pub name: String,
    pub address: String,
    pub public_key: Option<String>,
}

pub async fn add_cluster_node(
    auth: AuthContext,
    State(state): State<AppState>,
    Json(req): Json<AddClusterNodeReq>,
) -> Response {
    if !auth.is_super_admin() {
        return err_resp(StatusCode::FORBIDDEN, "仅 SuperAdmin 可接入集群新节点");
    }
    let node_id = format!("node-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    let now = Utc::now().to_rfc3339();
    let pubkey = req.public_key.unwrap_or_else(|| "ed25519".to_string());
    let _ = sqlx::query(
        "INSERT INTO cluster_nodes(node_id, name, pubkey, endpoint_url, status, role, last_seen) VALUES(?, ?, ?, ?, 'online', 'Admin', ?) ON CONFLICT(node_id) DO UPDATE SET endpoint_url=excluded.endpoint_url, last_seen=excluded.last_seen",
    )
    .bind(&node_id)
    .bind(&req.name)
    .bind(&pubkey)
    .bind(&req.address)
    .bind(&now)
    .execute(&state.db)
    .await;
    state
        .emit_event("ok", "集群", format!("已接入集群节点 {}", req.name))
        .await;
    Json(json!({ "ok": true, "node": { "nodeId": node_id, "name": req.name, "endpointUrl": req.address } })).into_response()
}

pub async fn delete_cluster_node(
    auth: AuthContext,
    Path(node_id): Path<String>,
    State(state): State<AppState>,
) -> Response {
    if !auth.is_super_admin() {
        return err_resp(StatusCode::FORBIDDEN, "仅 SuperAdmin 可删除集群节点");
    }
    if node_id == state.config.node_id {
        return err_resp(StatusCode::BAD_REQUEST, "不可删除本地主控节点");
    }
    let _ = sqlx::query("DELETE FROM cluster_nodes WHERE node_id = ?")
        .bind(&node_id)
        .execute(&state.db)
        .await;
    Json(json!({ "ok": true, "nodeId": node_id })).into_response()
}

pub async fn patch_cluster_node(
    auth: AuthContext,
    State(state): State<AppState>,
    Path(node_id): Path<String>,
    Json(v): Json<Value>,
) -> Response {
    if !auth.is_super_admin() {
        return err_resp(StatusCode::FORBIDDEN, "仅 SuperAdmin 可修改节点备注");
    }
    let remark = v["remark"].as_str().map(|s| s.trim().to_string());
    let name = v["name"].as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    if let Some(ref r) = remark {
        let _ = sqlx::query("UPDATE cluster_nodes SET remark = ? WHERE node_id = ?")
            .bind(r)
            .bind(&node_id)
            .execute(&state.db)
            .await;
    }
    if let Some(ref n) = name {
        let _ = sqlx::query("UPDATE cluster_nodes SET name = ? WHERE node_id = ?")
            .bind(n)
            .bind(&node_id)
            .execute(&state.db)
            .await;
    }
    Json(json!({ "ok": true, "nodeId": node_id, "remark": remark })).into_response()
}

pub async fn cluster_heartbeat(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if state.config.role != NodeRole::SuperAdmin {
        return err_resp(StatusCode::FORBIDDEN, "当前节点非 SuperAdmin 主控，不接收集群心跳");
    }
    let sig = headers
        .get("X-CyanBox-Signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let Ok(val) = serde_json::from_slice::<Value>(&body) else {
        return err_resp(StatusCode::BAD_REQUEST, "无效 JSON");
    };
    let node_id = val["node_id"].as_str().unwrap_or("");
    let pubkey = val["pubkey"].as_str().unwrap_or("");
    let ts = val["timestamp"].as_i64().unwrap_or(0);
    if node_id.is_empty() || pubkey.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "缺少 node_id 或 pubkey");
    }
    let now_ts = Utc::now().timestamp();
    if (now_ts - ts).abs() > 300 {
        return err_resp(StatusCode::UNAUTHORIZED, "心跳时间戳超出 5 分钟允许窗口");
    }

    // Bind node_id to pinned pubkey if already registered
    let existing_pub: Option<String> =
        sqlx::query_scalar("SELECT pubkey FROM cluster_nodes WHERE node_id = ?")
            .bind(node_id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten();
    if let Some(ref pinned) = existing_pub {
        if pinned != pubkey {
            return err_resp(StatusCode::FORBIDDEN, "节点 Ed25519 公钥与首次注册指纹不匹配");
        }
    }

    let signed_msg = format!("{node_id}:{ts}:{}", sha256_hex(&body));
    if !verify_ed25519_b64(pubkey, signed_msg.as_bytes(), sig) {
        return err_resp(StatusCode::UNAUTHORIZED, "Ed25519 心跳签名校验失败");
    }

    let name = val["name"].as_str().unwrap_or(node_id);
    let mut endpoint_url = val["endpoint_url"].as_str().unwrap_or("").to_string();
    if endpoint_url.contains("127.0.0.1") || endpoint_url.is_empty() {
        let peer_ip = headers
            .get("cf-connecting-ip")
            .or_else(|| headers.get("x-real-ip"))
            .or_else(|| headers.get("x-forwarded-for"))
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.split(',').next())
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "127.0.0.1");
        if let Some(ip) = peer_ip {
            let port = endpoint_url.rsplit(':').next().unwrap_or("18090");
            endpoint_url = format!("http://{ip}:{port}");
        }
    }
    let wuyuan_url = val["wuyuan_url"].as_str().unwrap_or("");
    let meta_json = val["meta"].to_string();
    let instances_json = val["instances"].to_string();
    let rules_json = val["rules"].to_string();
    let now = Utc::now().to_rfc3339();

    // Match and update existing cluster_nodes records by endpoint IP first (merging cyanbox-node-6 etc.)
    let ep_host = endpoint_url
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .split(':')
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    let mut target_node_id = node_id.to_string();
    let mut matched_existing = existing_pub.is_some();
    if !ep_host.is_empty() && ep_host != "127.0.0.1" && ep_host != "localhost" {
        if let Ok(Some((existing_ip_nid,))) = sqlx::query_as::<_, (String,)>(
            "SELECT node_id FROM cluster_nodes WHERE node_id != ? AND endpoint_url LIKE ? ORDER BY last_seen DESC LIMIT 1",
        )
        .bind(&state.config.node_id)
        .bind(format!("%{ep_host}%"))
        .fetch_optional(&state.db)
        .await
        {
            target_node_id = existing_ip_nid;
            matched_existing = true;
            let _ = sqlx::query(
                "DELETE FROM cluster_nodes WHERE node_id != ? AND node_id != ? AND endpoint_url LIKE ?",
            )
            .bind(&target_node_id)
            .bind(&state.config.node_id)
            .bind(format!("%{ep_host}%"))
            .execute(&state.db)
            .await;
        }
    }

    let _ = sqlx::query(
        r#"INSERT INTO cluster_nodes(node_id, name, pubkey, endpoint_url, wuyuan_url, status, role, last_seen, meta_json, instances_json, rules_json)
           VALUES(?, ?, ?, ?, ?, 'online', 'Admin', ?, ?, ?, ?)
           ON CONFLICT(node_id) DO UPDATE SET
             name=excluded.name, endpoint_url=excluded.endpoint_url, wuyuan_url=excluded.wuyuan_url,
             status='online', last_seen=excluded.last_seen, meta_json=excluded.meta_json,
             instances_json=excluded.instances_json, rules_json=excluded.rules_json"#,
    )
    .bind(&target_node_id)
    .bind(name)
    .bind(pubkey)
    .bind(&endpoint_url)
    .bind(wuyuan_url)
    .bind(&now)
    .bind(meta_json)
    .bind(instances_json)
    .bind(rules_json)
    .execute(&state.db)
    .await;

    if !matched_existing {
        state
            .emit_event("ok", "集群", format!("新节点 {name} ({node_id}) 已通过 Ed25519 心跳自动纳管"))
            .await;
    }

    let hub_token = crate::db::get_setting(&state.db, "wuyuan_hub_token")
        .await
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| crate::config::DEFAULT_WUYUAN_TOKEN.to_string());
    let wy_mode = crate::db::get_setting(&state.db, "wuyuan_mode")
        .await
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "direct2053".to_string());

    Json(json!({
        "ok": true,
        "nodeId": node_id,
        "registered": true,
        "wuyuanConfig": {
            "hubToken": hub_token,
            "mode": wy_mode,
            "baseDomain": "3417087.xyz"
        }
    })).into_response()
}

pub async fn list_tokens(auth: AuthContext, State(state): State<AppState>) -> Response {
    if !auth.is_super_admin() {
        return err_resp(StatusCode::FORBIDDEN, "需要 SuperAdmin 权限");
    }
    let rows: Vec<(String, String, String, String, String)> = sqlx::query_as(
        "SELECT id, label, role, tenant_id, created_at FROM api_tokens ORDER BY created_at DESC",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| json!({ "id": r.0, "label": r.1, "role": r.2, "tenantId": r.3, "createdAt": r.4 }))
        .collect();
    Json(json!({ "ok": true, "tokens": items })).into_response()
}

#[derive(Deserialize)]
pub struct CreateTokenReq {
    pub label: String,
    pub role: Option<String>,
    pub tenant_id: Option<String>,
}

pub async fn create_token(
    auth: AuthContext,
    State(state): State<AppState>,
    Json(req): Json<CreateTokenReq>,
) -> Response {
    if !auth.is_super_admin() && req.role.as_deref() == Some("SuperAdmin") {
        return err_resp(StatusCode::FORBIDDEN, "非 SuperAdmin 禁止签发 SuperAdmin 令牌");
    }
    let id = format!("tok-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    let raw_token = format!("cbk_{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
    let hash = sha256_hex(raw_token.as_bytes());
    let role = if req.role.as_deref() == Some("SuperAdmin") && state.config.role == NodeRole::SuperAdmin {
        "SuperAdmin"
    } else {
        "Admin"
    };
    let tenant_id = req.tenant_id.unwrap_or_else(|| auth.tenant_id.clone());
    let now = Utc::now().to_rfc3339();
    let _ = sqlx::query(
        "INSERT INTO api_tokens(id, label, role, tenant_id, token_hash, created_at) VALUES(?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&req.label)
    .bind(role)
    .bind(&tenant_id)
    .bind(&hash)
    .bind(&now)
    .execute(&state.db)
    .await;

    Json(json!({ "ok": true, "id": id, "token": raw_token, "role": role, "tenantId": tenant_id })).into_response()
}

#[derive(Deserialize)]
pub struct DeleteTokenQuery {
    pub id: Option<String>,
}

pub async fn delete_token(
    auth: AuthContext,
    Query(q): Query<DeleteTokenQuery>,
    State(state): State<AppState>,
    body: Option<Json<Value>>,
) -> Response {
    if !auth.is_super_admin() {
        return err_resp(StatusCode::FORBIDDEN, "需要 SuperAdmin 权限");
    }
    let id = q
        .id
        .or_else(|| body.and_then(|b| b.0["id"].as_str().map(str::to_string)))
        .unwrap_or_default();
    let _ = sqlx::query("DELETE FROM api_tokens WHERE id = ?")
        .bind(&id)
        .execute(&state.db)
        .await;
    Json(json!({ "ok": true })).into_response()
}

pub async fn events_stream(
    _auth: AuthContext,
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let mut rx = state.events_tx.subscribe();
    let recent: Vec<(i64, String, String, String, String)> = sqlx::query_as(
        "SELECT id, level, category, message, created_at FROM events ORDER BY id DESC LIMIT 20",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let stream = async_stream::stream! {
        for r in recent.into_iter().rev() {
            let v = json!({ "id": r.0, "level": r.1, "category": r.2, "message": r.3, "createdAt": r.4 });
            yield Ok(Event::default().event("cyanbox").data(v.to_string()));
        }
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    if let Ok(s) = serde_json::to_string(&ev) {
                        yield Ok(Event::default().event("cyanbox").data(s));
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => break,
            }
        }
    };
    Sse::new(stream).keep_alive(KeepAlive::default())
}

// ============================================================================
// Storefront
// ============================================================================
pub async fn storefront_prepay(State(state): State<AppState>, Json(v): Json<Value>) -> Response {
    match crate::storefront::prepay_storefront(&state, &v).await {
        Ok(res) => Json(res).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

pub async fn storefront_payment_status(
    Query(q): Query<std::collections::HashMap<String, String>>,
    State(state): State<AppState>,
) -> Response {
    let pid = q.get("paymentId").map(String::as_str).unwrap_or("");
    match crate::storefront::payment_status_storefront(&state, pid).await {
        Ok(res) => Json(res).into_response(),
        Err(e) => err_resp(StatusCode::NOT_FOUND, e.to_string()),
    }
}

pub async fn storefront_redeem(State(state): State<AppState>, Json(v): Json<Value>) -> Response {
    let code = v["redeemCode"].as_str().or_else(|| v["code"].as_str()).unwrap_or("");
    match crate::storefront::validate_redeem_code(&state, code).await {
        Ok(res) => Json(res).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

pub async fn storefront_apply(
    State(state): State<AppState>,
    Json(req): Json<StorefrontApplyReq>,
) -> Response {
    match apply_storefront(&state, req).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

pub async fn storefront_gateway_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let sig = headers
        .get("X-Gateway-Signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    match crate::storefront::webhook_storefront_gateway(&state, sig, &body).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => err_resp(StatusCode::UNAUTHORIZED, e.to_string()),
    }
}

pub async fn storefront_retry(
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    let id = v["id"].as_str().unwrap_or("");
    let tok = v["ownerToken"].as_str();
    match build_status_payload(&state, id, tok).await {
        Ok(res) => Json(res).into_response(),
        Err(e) => err_resp(StatusCode::FORBIDDEN, e.to_string()),
    }
}

#[derive(Deserialize)]
pub struct StorefrontStatusQuery {
    pub id: String,
    pub token: Option<String>,
}

pub async fn storefront_status(
    Query(q): Query<StorefrontStatusQuery>,
    State(state): State<AppState>,
) -> Response {
    match build_status_payload(&state, &q.id, q.token.as_deref()).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => err_resp(StatusCode::FORBIDDEN, e.to_string()),
    }
}

#[derive(Deserialize)]
pub struct ApproveQuery {
    #[serde(default)]
    pub token: String,
    pub format: Option<String>,
}

pub async fn storefront_approve_get(
    Query(q): Query<ApproveQuery>,
    State(state): State<AppState>,
) -> Response {
    if q.format.as_deref() == Some("json") {
        return match approve_storefront(&state, &q.token).await {
            Ok(v) => Json(v).into_response(),
            Err(e) => err_resp(StatusCode::FORBIDDEN, e.to_string()),
        };
    }
    Html(format!(
        r#"<!doctype html><meta charset="utf-8"><title>波波云实例审批确认</title>
<body style="font-family:system-ui,sans-serif;max-width:520px;margin:60px auto;padding:24px;border:1px solid #e5e7eb">
<h2>波波云 · 锡安匣实例审批</h2>
<p>点击下方按钮立即签署审批并激活对应算力实例与无垣公网域名：</p>
<form method="post" action="/api/v1/storefront/approve?token={}">
<button type="submit" style="background:#1677ff;color:#fff;border:0;padding:10px 20px;font-weight:bold;cursor:pointer">确认审批并激活实例</button>
</form></body>"#,
        urlencoding::encode(&q.token)
    ))
    .into_response()
}

pub async fn storefront_approve_post(
    auth: AuthContext,
    Query(q): Query<ApproveQuery>,
    State(state): State<AppState>,
    body: Option<Json<Value>>,
) -> Response {
    if let Some(Json(v)) = body {
        if let Some(id) = v["id"].as_str() {
            if !auth.is_super_admin() {
                return err_resp(StatusCode::FORBIDDEN, "仅 SuperAdmin 可审批域名前缀工单");
            }
            let approve = v["action"].as_str() != Some("reject");
            return match admin_decide_storefront_lease(&state, id, approve).await {
                Ok(res) => Json(res).into_response(),
                Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
            };
        }
    }
    match approve_storefront(&state, &q.token).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => err_resp(StatusCode::FORBIDDEN, e.to_string()),
    }
}

pub async fn storefront_sg_post(
    Path(id): Path<String>,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    let tok = v["ownerToken"].as_str();
    if let Err(e) = build_status_payload(&state, &id, tok).await {
        return err_resp(StatusCode::FORBIDDEN, e.to_string());
    }
    let sg_json = v["sgRules"].to_string();
    let _ = sqlx::query("UPDATE storefront_leases SET sg_rules_json = ? WHERE id = ? OR prefix = ?")
        .bind(&sg_json)
        .bind(&id)
        .bind(&id)
        .execute(&state.db)
        .await;
    Json(json!({ "ok": true, "sgRules": v["sgRules"] })).into_response()
}

#[derive(Deserialize)]
pub struct TokenOnlyQuery {
    pub token: Option<String>,
}

pub async fn storefront_markdown(
    Path(id): Path<String>,
    Query(q): Query<TokenOnlyQuery>,
    State(state): State<AppState>,
) -> Response {
    match render_markdown_guide(&state, &id, q.token.as_deref()).await {
        Ok(md) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "text/markdown; charset=utf-8"),
                (header::CONTENT_DISPOSITION, "attachment; filename=\"cyanbox-guide.md\""),
            ],
            md,
        )
            .into_response(),
        Err(e) => err_resp(StatusCode::NOT_FOUND, e.to_string()),
    }
}

// ============================================================================
// Instances & Active Port Discovery
// ============================================================================
pub async fn list_instances(auth: AuthContext, State(state): State<AppState>) -> Json<Value> {
    crate::gitci::sync_managed_docker_instances(&state).await;
    let rows: Vec<(String, String, String, String, String, String, String, String, i64, i64, i64, i64, String, String, String, String)> = sqlx::query_as(
        "SELECT id, name, kind, engine, template_id, image, status, ip, primary_port, cpus, memory_mib, disk_mib, tenant_id, node_id, created_at, notes FROM instances ORDER BY created_at DESC",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let mut list = Vec::new();
    for r in rows {
        if !auth.can_access_tenant(&r.12) {
            continue;
        }
        let s2z: Option<(i64, i64)> = sqlx::query_as(
            "SELECT scale_to_zero, idle_timeout_secs FROM instances WHERE id = ?",
        )
        .bind(&r.0)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten();
        let (scale_to_zero, idle_timeout_secs) = s2z.unwrap_or((0, 300));
        let ports = list_instance_ports(&state, &r.0).await.unwrap_or_default();
        let snap_rows: Vec<(String, String, i64, String, String)> = sqlx::query_as(
            "SELECT id, name, size_mb, backend, created_at FROM snapshots WHERE instance_id = ? ORDER BY created_at DESC",
        )
        .bind(&r.0)
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();
        let snapshots: Vec<Value> = snap_rows
            .into_iter()
            .map(|s| json!({ "id": s.0, "name": s.1, "sizeMb": s.2, "backend": s.3, "createdAt": s.4 }))
            .collect();
        list.push(json!({
            "id": r.0,
            "name": r.1,
            "kind": r.2,
            "engine": r.3,
            "templateId": r.4,
            "image": r.5,
            "status": r.6,
            "ip": r.7,
            "primaryPort": r.8,
            "vcpu": r.9,
            "ramGiB": (r.10 as f64 / 1024.0 * 10.0).round() / 10.0,
            "cowGiB": (r.11 as f64 / 1024.0 * 10.0).round() / 10.0,
            "tenantId": r.12,
            "nodeId": r.13,
            "nodeName": state.config.node_name,
            "remote": false,
            "createdAt": r.14,
            "notes": r.15,
            "scaleToZero": scale_to_zero != 0,
            "idleTimeoutSecs": idle_timeout_secs,
            "ports": ports,
            "snapshots": snapshots,
        }));
    }

    // If SuperAdmin master mode, also include live or cached remote instances from Admin nodes
    if auth.is_super_admin() && state.config.role == NodeRole::SuperAdmin {
        let remotes: Vec<(String, String, String, String)> = sqlx::query_as(
            "SELECT node_id, name, endpoint_url, instances_json FROM cluster_nodes WHERE node_id != ?",
        )
        .bind(&state.config.node_id)
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();
        for (nid, nname, ep, inst_json) in remotes {
            let mut remote_items: Option<Vec<Value>> = None;
            if is_cyanbox_endpoint(&ep) {
                let url = format!("{}/api/v1/instances", ep.trim_end_matches('/'));
                if let Ok(resp) = state.http.get(&url).timeout(std::time::Duration::from_millis(1500)).send().await {
                    if let Ok(v) = resp.json::<Value>().await {
                        if v["ok"].as_bool() == Some(true) {
                            if let Some(arr) = v["instances"].as_array() {
                                remote_items = Some(arr.clone());
                                let _ = sqlx::query("UPDATE cluster_nodes SET instances_json = ? WHERE node_id = ?")
                                    .bind(serde_json::to_string(arr).unwrap_or_default())
                                    .bind(&nid)
                                    .execute(&state.db)
                                    .await;
                            }
                        }
                    }
                }
            }
            let arr = remote_items.unwrap_or_else(|| serde_json::from_str::<Vec<Value>>(&inst_json).unwrap_or_default());
            for mut item in arr {
                item["nodeId"] = json!(nid);
                item["nodeName"] = json!(nname);
                item["remote"] = json!(true);
                list.push(item);
            }
        }
    }

    Json(json!({ "ok": true, "instances": list }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateInstanceReq {
    pub name: String,
    pub template_id: Option<String>,
    pub kind: Option<String>,
    pub image: Option<String>,
    pub ports: Option<Vec<u16>>,
    pub url: Option<String>,
    pub kiosk_url: Option<String>,
    pub target_url: Option<String>,
    pub env: Option<std::collections::HashMap<String, String>>,
    pub volumes: Option<Vec<String>>,
    pub node_id: Option<String>,
}

pub async fn create_instance(
    auth: AuthContext,
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateInstanceReq>,
) -> Response {
    if let Some(ref nid) = req.node_id {
        if let Some(ep) = resolve_remote_endpoint(&state, nid).await {
            if !auth.is_super_admin() {
                return err_resp(StatusCode::FORBIDDEN, "仅 SuperAdmin 可在远端节点创建实例");
            }
            let task_id = format!("task-{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
            let now = Utc::now().to_rfc3339();
            let tpl = req.template_id.clone().unwrap_or_else(|| "nginx".to_string());
            let resolved_img = req
                .image
                .clone()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| state.templates.iter().find(|t| t.id == tpl).map(|t| t.image.clone()))
                .unwrap_or_default();
            let fwd = json!({
                "name": req.name,
                "templateId": req.template_id,
                "kind": req.kind,
                "image": req.image,
                "ports": req.ports,
                "url": req.url,
                "kioskUrl": req.kiosk_url,
                "env": req.env,
                "volumes": req.volumes,
            });
            let init_out = json!({
                "summary": format!("正在向节点 {nid} 提交实例 {} 创建任务", req.name),
                "logs": [format!("[{}] 开始远端实例创建: {} -> {}", Utc::now().format("%H:%M:%S"), req.name, nid)],
            });
            let _ = sqlx::query(
                "INSERT INTO agent_runs(id, kind, status, input_json, output_json, created_at, updated_at) VALUES(?, 'instance_create', 'running', ?, ?, ?, ?)",
            )
            .bind(&task_id)
            .bind(serde_json::to_string(&fwd).unwrap_or_else(|_| "{}".to_string()))
            .bind(serde_json::to_string(&init_out).unwrap_or_else(|_| "{}".to_string()))
            .bind(&now)
            .bind(&now)
            .execute(&state.db)
            .await;

            let st_bg = state.clone();
            let tid_bg = task_id.clone();
            let nid_bg = nid.clone();
            let ep_bg = ep.clone();
            let img_bg = resolved_img;
            let inst_name_bg = req.name.clone();
            let auth_bg = auth_hdr_str(&headers).map(str::to_string);
            tokio::spawn(async move {
                let mut logs = vec![format!("[{}] 目标节点: {} ({})", Utc::now().format("%H:%M:%S"), nid_bg, ep_bg)];
                let push_task = |status: &'static str, summary: String, logs_ref: &Vec<String>, extra: Option<Value>| {
                    let st_i = st_bg.clone();
                    let tid_i = tid_bg.clone();
                    let out = json!({
                        "summary": summary,
                        "logs": logs_ref,
                        "result": extra,
                    });
                    async move {
                        let _ = sqlx::query("UPDATE agent_runs SET status = ?, output_json = ?, updated_at = ? WHERE id = ?")
                            .bind(status)
                            .bind(serde_json::to_string(&out).unwrap_or_else(|_| "{}".to_string()))
                            .bind(Utc::now().to_rfc3339())
                            .bind(&tid_i)
                            .execute(&st_i.db)
                            .await;
                    }
                };

                if !img_bg.is_empty() {
                    logs.push(format!("[{}] 检查远端节点镜像缓存: {}", Utc::now().format("%H:%M:%S"), img_bg));
                    push_task("running", format!("检查远端镜像 {img_bg}"), &logs, None).await;
                    let has_url = format!("{}/api/v1/images/a3s-has?image={}", ep_bg.trim_end_matches('/'), urlencoding::encode(&img_bg));
                    let mut remote_has = false;
                    if let Ok(r) = st_bg.http.get(&has_url).timeout(std::time::Duration::from_secs(10)).send().await {
                        if let Ok(v) = r.json::<Value>().await {
                            remote_has = v["has"].as_bool().unwrap_or(false);
                        }
                    }
                    if remote_has {
                        logs.push(format!("[{}] 远端已命中镜像缓存，零传输启动", Utc::now().format("%H:%M:%S")));
                    } else if img_bg.starts_with("cyanbox/") {
                        logs.push(format!("[{}] 远端缺少定制镜像 {img_bg}，正在从主控流式同步至远端 a3s-box load...", Utc::now().format("%H:%M:%S")));
                        push_task("running", format!("流式同步定制镜像 {img_bg} 至 {nid_bg}"), &logs, None).await;
                        let tmp_tar = st_bg.config.data_dir.join(format!("sync-{}.tar", uuid::Uuid::new_v4().simple()));
                        let save_res = tokio::process::Command::new("docker")
                            .args(["save", "-o", &tmp_tar.to_string_lossy(), &img_bg])
                            .output()
                            .await;
                        match save_res {
                            Ok(so) if so.status.success() => {
                                match tokio::fs::File::open(&tmp_tar).await {
                                    Ok(file) => {
                                        let stream = tokio_util::io::ReaderStream::new(file);
                                        let body = reqwest::Body::wrap_stream(stream);
                                        let load_url = format!("{}/api/v1/images/a3s-load?image={}", ep_bg.trim_end_matches('/'), urlencoding::encode(&img_bg));
                                        let mut lreq = st_bg.http.post(&load_url).timeout(std::time::Duration::from_secs(600)).body(body);
                                        if let Some(ref a) = auth_bg {
                                            lreq = lreq.header(header::AUTHORIZATION, a);
                                        }
                                        match lreq.send().await {
                                            Ok(lr) if lr.status().is_success() => {
                                                logs.push(format!("[{}] 镜像 {img_bg} 已同步导入远端", Utc::now().format("%H:%M:%S")));
                                            }
                                            Ok(lr) => {
                                                let txt = lr.text().await.unwrap_or_default();
                                                logs.push(format!("[{}] 远端导入镜像失败: {txt}", Utc::now().format("%H:%M:%S")));
                                            }
                                            Err(e) => {
                                                logs.push(format!("[{}] 镜像流式传输失败: {e}", Utc::now().format("%H:%M:%S")));
                                            }
                                        }
                                    }
                                    Err(e) => {
                                        logs.push(format!("[{}] 读取临时镜像包失败: {e}", Utc::now().format("%H:%M:%S")));
                                    }
                                }
                            }
                            Ok(so) => {
                                logs.push(format!("[{}] 主控导出镜像失败: {}", Utc::now().format("%H:%M:%S"), String::from_utf8_lossy(&so.stderr)));
                            }
                            Err(e) => {
                                logs.push(format!("[{}] 执行 docker save 失败: {e}", Utc::now().format("%H:%M:%S")));
                            }
                        }
                        let _ = tokio::fs::remove_file(&tmp_tar).await;
                    } else {
                        logs.push(format!("[{}] 公共镜像 {img_bg} 将由远端节点直接拉取 (零主控流量)", Utc::now().format("%H:%M:%S")));
                    }
                }

                push_task("running", format!("正在远端 {nid_bg} 启动实例 {inst_name_bg}"), &logs, None).await;
                let create_url = format!("{}/api/v1/instances", ep_bg.trim_end_matches('/'));
                let mut creq = st_bg.http.post(&create_url).timeout(std::time::Duration::from_secs(600)).json(&fwd);
                if let Some(ref a) = auth_bg {
                    creq = creq.header(header::AUTHORIZATION, a);
                }
                match creq.send().await {
                    Ok(resp) => {
                        let status = resp.status();
                        let v = resp.json::<Value>().await.unwrap_or_else(|_| json!({ "ok": false, "error": "远端响应非 JSON" }));
                        if status.is_success() && v["ok"].as_bool() == Some(true) {
                            logs.push(format!("[{}] 实例 {inst_name_bg} 创建成功", Utc::now().format("%H:%M:%S")));
                            push_task("completed", format!("实例 {inst_name_bg} 已在 {nid_bg} 就绪"), &logs, Some(v)).await;
                        } else {
                            let err_msg = v["error"].as_str().unwrap_or("远端创建实例失败").to_string();
                            logs.push(format!("[{}] 失败 ({}): {}", Utc::now().format("%H:%M:%S"), status, err_msg));
                            push_task("failed", format!("创建失败: {err_msg}"), &logs, Some(v)).await;
                        }
                    }
                    Err(e) => {
                        let err_msg = format!("请求远端节点失败: {e}");
                        logs.push(format!("[{}] {}", Utc::now().format("%H:%M:%S"), err_msg));
                        push_task("failed", err_msg, &logs, None).await;
                    }
                }
            });

            return Json(json!({ "ok": true, "taskId": task_id })).into_response();
        }
    }
    let tpl = req.template_id.as_deref().unwrap_or("nginx");
    let mut extra_env = req.env.unwrap_or_default();
    if let Some(u) = req.target_url.or(req.url).or(req.kiosk_url).filter(|s| !s.trim().is_empty()) {
        extra_env.insert("CYAN_URL".to_string(), u.trim().to_string());
        extra_env.insert("KIOSK_URL".to_string(), u.trim().to_string());
    }
    if tpl == "kiosk" && extra_env.get("KIOSK_URL").map(|s| s.trim().is_empty()).unwrap_or(true) {
        return err_resp(StatusCode::BAD_REQUEST, "kiosk 模板必须填写目标网址 / 域名 (Target URL)");
    }
    let mut vol_binds = Vec::new();
    for vname in req.volumes.unwrap_or_default() {
        if vname.contains(':') {
            vol_binds.push(vname);
        } else if let Ok(Some((hp, mp))) = sqlx::query_as::<_, (String, String)>(
            "SELECT host_path, mount_path FROM volumes WHERE id = ? OR name = ?",
        )
        .bind(&vname)
        .bind(&vname)
        .fetch_optional(&state.db)
        .await
        {
            vol_binds.push(format!("{hp}:{mp}"));
        }
    }
    match create_and_start_instance_ext(
        &state,
        req.name.trim(),
        tpl,
        req.kind.as_deref(),
        req.image.as_deref(),
        &auth.tenant_id,
        req.ports.unwrap_or_default(),
        extra_env,
        vol_binds,
    )
    .await
    {
        Ok(inst) => Json(json!({ "ok": true, "instance": inst })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

pub async fn get_instance(
    auth: AuthContext,
    Path(name): Path<String>,
    Query(nq): Query<NodeQuery>,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Response {
    if auth.is_super_admin() {
        if let Some((_, ep)) = resolve_remote_for_instance(&state, &name, nq.node_id.as_deref()).await {
            let path = format!("/api/v1/instances/{}", urlencoding::encode(&name));
            return proxy_json_request(&state, &ep, reqwest::Method::GET, &path, auth_hdr_str(&headers), None).await;
        }
    }
    match get_instance_by_name(&state, &name).await {
        Ok(Some(inst)) if auth.can_access_tenant(&inst.tenant_id) => {
            let ports = list_instance_ports(&state, &inst.id).await.unwrap_or_default();
            Json(json!({ "ok": true, "instance": inst, "ports": ports })).into_response()
        }
        Ok(Some(_)) => err_resp(StatusCode::FORBIDDEN, "无权访问该租户实例"),
        _ => err_resp(StatusCode::NOT_FOUND, "实例不存在"),
    }
}

pub async fn patch_instance(
    auth: AuthContext,
    Path(name): Path<String>,
    Query(nq): Query<NodeQuery>,
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    if auth.is_super_admin() {
        if let Some((_, ep)) = resolve_remote_for_instance(&state, &name, nq.node_id.as_deref()).await {
            let path = format!("/api/v1/instances/{}", urlencoding::encode(&name));
            return proxy_json_request(&state, &ep, reqwest::Method::PATCH, &path, auth_hdr_str(&headers), Some(v)).await;
        }
    }
    let Ok(Some(inst)) = get_instance_by_name(&state, &name).await else {
        return err_resp(StatusCode::NOT_FOUND, "实例不存在");
    };
    if !auth.can_access_tenant(&inst.tenant_id) {
        return err_resp(StatusCode::FORBIDDEN, "无权修改该租户实例");
    }
    if let Some(cpus) = v["cpus"].as_i64() {
        let _ = sqlx::query("UPDATE instances SET cpus = ? WHERE id = ?")
            .bind(cpus)
            .bind(&inst.id)
            .execute(&state.db)
            .await;
    }
    if let Some(mem) = v["memory_mib"].as_i64() {
        let _ = sqlx::query("UPDATE instances SET memory_mib = ? WHERE id = ?")
            .bind(mem)
            .bind(&inst.id)
            .execute(&state.db)
            .await;
    }
    let mut final_name = name.clone();
    if let Some(new_name) = v["name"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        if new_name != inst.name {
            let _ = sqlx::query("UPDATE instances SET name = ? WHERE id = ?")
                .bind(new_name)
                .bind(&inst.id)
                .execute(&state.db)
                .await;
            final_name = new_name.to_string();
        }
    }
    if let Some(notes) = v["notes"].as_str() {
        let _ = sqlx::query("UPDATE instances SET notes = ? WHERE id = ?")
            .bind(notes)
            .bind(&inst.id)
            .execute(&state.db)
            .await;
    }
    get_instance(auth, Path(final_name), Query(nq), headers, State(state)).await
}

pub async fn batch_instances(
    auth: AuthContext,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    let action = v["action"].as_str().unwrap_or("");
    let names: Vec<String> = v["names"]
        .as_array()
        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    if names.is_empty() || action.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "需要提供 names 与 action");
    }
    let mut results = Vec::new();
    for n in names {
        let Ok(Some(inst)) = get_instance_by_name(&state, &n).await else {
            results.push(json!({ "name": n, "ok": false, "error": "实例不存在" }));
            continue;
        };
        if !auth.can_access_tenant(&inst.tenant_id) {
            results.push(json!({ "name": n, "ok": false, "error": "无权操作" }));
            continue;
        }
        let r = if action == "delete" {
            delete_instance_by_name(&state, &inst.name).await.map(|_| json!({ "name": n, "ok": true }))
        } else {
            crate::compute::instance_lifecycle_action(&state, &inst.name, action)
                .await
                .map(|status| json!({ "name": n, "ok": true, "status": status }))
        };
        match r {
            Ok(item) => results.push(item),
            Err(e) => results.push(json!({ "name": n, "ok": false, "error": e.to_string() })),
        }
    }
    Json(json!({ "ok": true, "results": results })).into_response()
}

#[derive(Deserialize)]
pub struct LogTailQuery {
    pub tail: Option<usize>,
    pub lines: Option<usize>,
    pub node_id: Option<String>,
}

pub async fn get_system_logs(
    auth: AuthContext,
    Query(q): Query<LogTailQuery>,
) -> Response {
    if !auth.is_admin_or_above() {
        return err_resp(StatusCode::FORBIDDEN, "需要管理员权限");
    }
    let limit = q.lines.or(q.tail).unwrap_or(200).clamp(1, 2000);
    let lines = crate::logging::read_system_log_lines(limit);
    Json(json!({
        "ok": true,
        "path": crate::logging::log_file_path().to_string_lossy(),
        "lines": lines,
        "raw": lines.join("\n")
    }))
    .into_response()
}

pub async fn instance_logs(
    auth: AuthContext,
    Path(name): Path<String>,
    Query(q): Query<LogTailQuery>,
    State(state): State<AppState>,
) -> Response {
    let tail = q.tail.or(q.lines).unwrap_or(100);
    if auth.is_super_admin() {
        if let Some((_, ep)) = resolve_remote_for_instance(&state, &name, q.node_id.as_deref()).await {
            let url = format!("{}/api/v1/instances/{}/logs?tail={tail}", ep.trim_end_matches('/'), urlencoding::encode(&name));
            if let Ok(resp) = state.http.get(&url).send().await {
                if let Ok(v) = resp.json::<Value>().await {
                    return Json(v).into_response();
                }
            }
            return err_resp(StatusCode::BAD_GATEWAY, "远端节点实例日志代理失败");
        }
    }
    let Ok(Some(inst)) = get_instance_by_name(&state, &name).await else {
        return err_resp(StatusCode::NOT_FOUND, "实例不存在");
    };
    if !auth.can_access_tenant(&inst.tenant_id) {
        return err_resp(StatusCode::FORBIDDEN, "无权访问该实例日志");
    }
    match crate::compute::get_instance_logs_tail(&state, &inst.name, tail).await {
        Ok(logs) => Json(json!({ "ok": true, "logs": logs, "tail": tail })).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

pub async fn instance_stats(
    auth: AuthContext,
    Path(name): Path<String>,
    State(state): State<AppState>,
) -> Response {
    let Ok(Some(inst)) = get_instance_by_name(&state, &name).await else {
        return err_resp(StatusCode::NOT_FOUND, "实例不存在");
    };
    if !auth.can_access_tenant(&inst.tenant_id) {
        return err_resp(StatusCode::FORBIDDEN, "无权访问该实例统计");
    }
    match crate::compute::get_instance_stats(&state, &inst.name).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

pub async fn export_instance(
    auth: AuthContext,
    Path(name): Path<String>,
    State(state): State<AppState>,
) -> Response {
    let Ok(Some(inst)) = get_instance_by_name(&state, &name).await else {
        return err_resp(StatusCode::NOT_FOUND, "实例不存在");
    };
    if !auth.can_access_tenant(&inst.tenant_id) {
        return err_resp(StatusCode::FORBIDDEN, "无权导出该实例");
    }
    match crate::compute::export_instance_oci_tar_gz(&state, &inst.name).await {
        Ok(bytes) => {
            let disp = format!("attachment; filename=\"{}.oci.tar.gz\"", inst.name);
            (
                StatusCode::OK,
                [
                    (axum::http::header::CONTENT_TYPE, "application/gzip".to_string()),
                    (axum::http::header::CONTENT_DISPOSITION, disp),
                ],
                bytes,
            )
                .into_response()
        }
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

pub async fn import_instance(
    auth: AuthContext,
    State(state): State<AppState>,
    body: axum::body::Bytes,
) -> Response {
    let name = format!("imp-{}", &uuid::Uuid::new_v4().simple().to_string()[..6]);
    if let Ok(v) = serde_json::from_slice::<Value>(&body) {
        let req_name = v["name"].as_str().unwrap_or(&name);
        if let Some(b64) = v["tarBase64"].as_str() {
            use base64::Engine;
            if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64.trim()) {
                return match crate::compute::import_instance_oci_tar_gz(&state, req_name, &bytes, &auth.tenant_id).await {
                    Ok(dto) => Json(json!({ "ok": true, "instance": dto })).into_response(),
                    Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
                };
            }
        }
        if let Some(p) = v["tarPath"].as_str() {
            if let Ok(bytes) = tokio::fs::read(p).await {
                return match crate::compute::import_instance_oci_tar_gz(&state, req_name, &bytes, &auth.tenant_id).await {
                    Ok(dto) => Json(json!({ "ok": true, "instance": dto })).into_response(),
                    Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
                };
            }
        }
    }
    if body.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "请上传有效的 .tar.gz 归档");
    }
    match crate::compute::import_instance_oci_tar_gz(&state, &name, &body, &auth.tenant_id).await {
        Ok(dto) => Json(json!({ "ok": true, "instance": dto })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

pub async fn delete_instance(
    auth: AuthContext,
    Path(name): Path<String>,
    Query(nq): Query<NodeQuery>,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Response {
    if auth.is_super_admin() {
        if let Some((_, ep)) = resolve_remote_for_instance(&state, &name, nq.node_id.as_deref()).await {
            let path = format!("/api/v1/instances/{}", urlencoding::encode(&name));
            return proxy_json_request(&state, &ep, reqwest::Method::DELETE, &path, auth_hdr_str(&headers), None).await;
        }
    }
    let Ok(Some(inst)) = get_instance_by_name(&state, &name).await else {
        return err_resp(StatusCode::NOT_FOUND, "实例不存在");
    };
    if !auth.can_access_tenant(&inst.tenant_id) {
        return err_resp(StatusCode::FORBIDDEN, "无权销毁该租户实例");
    }
    match delete_instance_by_name(&state, &inst.name).await {
        Ok(_) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

pub async fn instance_action(
    auth: AuthContext,
    Path((name, action)): Path<(String, String)>,
    Query(nq): Query<NodeQuery>,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Response {
    if auth.is_super_admin() {
        if let Some((_, ep)) = resolve_remote_for_instance(&state, &name, nq.node_id.as_deref()).await {
            let path = format!("/api/v1/instances/{}/{}", urlencoding::encode(&name), urlencoding::encode(&action));
            return proxy_json_request(&state, &ep, reqwest::Method::POST, &path, auth_hdr_str(&headers), None).await;
        }
    }
    let Ok(Some(inst)) = get_instance_by_name(&state, &name).await else {
        return err_resp(StatusCode::NOT_FOUND, "实例不存在");
    };
    if !auth.can_access_tenant(&inst.tenant_id) {
        return err_resp(StatusCode::FORBIDDEN, "无权操作该租户实例");
    }
    match instance_lifecycle_action(&state, &inst.name, &action).await {
        Ok(updated) => Json(json!({ "ok": true, "instance": updated })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoverPortsReq {
    #[allow(dead_code)]
    pub instance_id: Option<String>,
    pub name: String,
    pub image: Option<String>,
    pub template_ports: Option<Vec<u16>>,
    pub runtime_ports: Option<Vec<u16>>,
    pub node_id: Option<String>,
}

pub async fn discover_ports_handler(
    auth: AuthContext,
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(req): Json<DiscoverPortsReq>,
) -> Response {
    if auth.is_super_admin() {
        if let Some((_, ep)) = resolve_remote_for_instance(&state, &req.name, req.node_id.as_deref()).await {
            let body = json!({
                "name": req.name,
                "image": req.image,
                "templatePorts": req.template_ports,
                "runtimePorts": req.runtime_ports,
            });
            return proxy_json_request(&state, &ep, reqwest::Method::POST, "/api/v1/instances/discover-ports", auth_hdr_str(&headers), Some(body)).await;
        }
    }
    let tpl_ports = req.template_ports.unwrap_or_default();
    let rt_ports = req.runtime_ports.unwrap_or_default();

    if let Ok(Some(inst)) = get_instance_by_name(&state, &req.name).await {
        match discover_and_bind_ports(&state, &inst, &tpl_ports, &rt_ports).await {
            Ok(ports) => return Json(json!({ "ok": true, "ports": ports })).into_response(),
            Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        }
    }

    // Fallback when frontend probes an ad-hoc name before persistence
    let mut ports_out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for p in tpl_ports.into_iter().chain(rt_ports.into_iter()) {
        if seen.insert(p) {
            ports_out.push(json!({
                "port": p,
                "containerPort": p,
                "hostPort": p,
                "proto": if p == 22 || p == 3389 || p == 5555 { "tcp" } else { "http" },
                "loopback": format!("127.0.0.1:{p}"),
                "source": "模板 ports",
                "label": if p == 22 { "SSH" } else { "Web 服务" },
                "online": false,
                "policy": "protected",
                "subdomain": ""
            }));
        }
    }
    if ports_out.is_empty() && req.image.as_deref().unwrap_or("").contains("redroid") {
        ports_out.push(json!({
            "port": 6080, "proto": "http", "loopback": "127.0.0.1:16080",
            "source": "OCI ExposedPorts", "label": "ReDroid 投屏", "online": false, "policy": "protected"
        }));
    }
    Json(json!({ "ok": true, "ports": ports_out })).into_response()
}

pub async fn get_instance_ports(
    auth: AuthContext,
    Path(name): Path<String>,
    Query(nq): Query<NodeQuery>,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Response {
    if auth.is_super_admin() {
        if let Some((_, ep)) = resolve_remote_for_instance(&state, &name, nq.node_id.as_deref()).await {
            let path = format!("/api/v1/instances/{}/ports", urlencoding::encode(&name));
            return proxy_json_request(&state, &ep, reqwest::Method::GET, &path, auth_hdr_str(&headers), None).await;
        }
    }
    let Ok(Some(inst)) = get_instance_by_name(&state, &name).await else {
        return err_resp(StatusCode::NOT_FOUND, "实例不存在");
    };
    if !auth.can_access_tenant(&inst.tenant_id) {
        return err_resp(StatusCode::FORBIDDEN, "无权访问");
    }
    let ports = list_instance_ports(&state, &inst.id).await.unwrap_or_default();
    Json(json!({ "ok": true, "ports": ports })).into_response()
}

#[derive(Deserialize)]
pub struct AddPortReq {
    pub port: u16,
    pub proto: Option<String>,
    pub label: Option<String>,
}

pub async fn add_instance_port(
    auth: AuthContext,
    Path(name): Path<String>,
    Query(nq): Query<NodeQuery>,
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(req): Json<AddPortReq>,
) -> Response {
    if auth.is_super_admin() {
        if let Some((_, ep)) = resolve_remote_for_instance(&state, &name, nq.node_id.as_deref()).await {
            let path = format!("/api/v1/instances/{}/ports", urlencoding::encode(&name));
            return proxy_json_request(&state, &ep, reqwest::Method::POST, &path, auth_hdr_str(&headers), Some(json!({ "port": req.port, "proto": req.proto, "label": req.label }))).await;
        }
    }
    let Ok(Some(inst)) = get_instance_by_name(&state, &name).await else {
        return err_resp(StatusCode::NOT_FOUND, "实例不存在");
    };
    if !auth.can_access_tenant(&inst.tenant_id) {
        return err_resp(StatusCode::FORBIDDEN, "无权操作");
    }
    let proto = req.proto.as_deref().unwrap_or("http");
    let label = req.label.as_deref().unwrap_or("手动添加端口");
    match ensure_port_binding(&state, &inst, &inst.ip, req.port, proto, "手动添加", label).await {
        Ok(pb) => Json(json!({ "ok": true, "port": pb })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Deserialize)]
pub struct DeletePortQuery {
    pub id: Option<String>,
    #[serde(rename = "nodeId")]
    pub node_id: Option<String>,
}

pub async fn delete_instance_port(
    auth: AuthContext,
    Path(name): Path<String>,
    Query(q): Query<DeletePortQuery>,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Response {
    let pid = q.id.unwrap_or_default();
    if auth.is_super_admin() {
        if let Some((_, ep)) = resolve_remote_for_instance(&state, &name, q.node_id.as_deref()).await {
            let path = format!("/api/v1/instances/{}/ports?id={}", urlencoding::encode(&name), urlencoding::encode(&pid));
            return proxy_json_request(&state, &ep, reqwest::Method::DELETE, &path, auth_hdr_str(&headers), None).await;
        }
    }
    let Ok(Some(inst)) = get_instance_by_name(&state, &name).await else {
        return err_resp(StatusCode::NOT_FOUND, "实例不存在");
    };
    if !auth.can_access_tenant(&inst.tenant_id) {
        return err_resp(StatusCode::FORBIDDEN, "无权操作");
    }
    if let Some(h) = state.loopbacks.write().await.remove(&pid) {
        h.abort();
    }
    let _ = sqlx::query("DELETE FROM port_bindings WHERE id = ? AND instance_id = ?")
        .bind(&pid)
        .bind(&inst.id)
        .execute(&state.db)
        .await;
    Json(json!({ "ok": true })).into_response()
}

// ============================================================================
// WuYuan Gateway
// ============================================================================
pub async fn list_gateway_rules(auth: AuthContext, State(state): State<AppState>) -> Json<Value> {
    let rows: Vec<(String, String, i64, String, String, String, String, String, String, i64, String, String)> = sqlx::query_as(
        "SELECT id, instance_id, port, name, proto, target, subdomain, policy, cli, enabled, tenant_id, node_id FROM wuyuan_rules ORDER BY port ASC",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let mut rules: Vec<Value> = rows
        .into_iter()
        .filter(|r| auth.can_access_tenant(&r.10))
        .map(|r| {
            json!({
                "id": r.0, "instanceId": r.1, "port": r.2, "name": r.3, "proto": r.4,
                "target": r.5, "subdomain": r.6, "policy": r.7, "cli": r.8,
                "enabled": r.9 != 0, "nodeId": r.11
            })
        })
        .collect();

    if auth.is_super_admin() && state.config.role == NodeRole::SuperAdmin {
        let remotes: Vec<(String, String)> = sqlx::query_as(
            "SELECT node_id, rules_json FROM cluster_nodes WHERE node_id != ?",
        )
        .bind(&state.config.node_id)
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();
        for (nid, rj) in remotes {
            if let Ok(arr) = serde_json::from_str::<Vec<Value>>(&rj) {
                for mut item in arr {
                    item["nodeId"] = json!(nid);
                    item["remote"] = json!(true);
                    rules.push(item);
                }
            }
        }
    }

    let pending_rows: Vec<(String, String, String, String, String)> = if auth.is_super_admin() {
        sqlx::query_as(
            "SELECT id, prefix, plan_id, name, contact FROM storefront_leases WHERE status IN ('PENDING','REVIEW') ORDER BY created_at DESC",
        )
        .fetch_all(&state.db)
        .await
        .unwrap_or_default()
    } else {
        Vec::new()
    };
    let pending_domains: Vec<Value> = pending_rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.0,
                "domain": format!("{}-commons.3417087.xyz", r.1),
                "target": format!("plan:{}", r.2),
                "applicant": format!("{} ({})", r.3, r.4),
            })
        })
        .collect();

    let mode = get_wuyuan_mode(&state).await;
    let bandwidth = if mode == "direct2053" { "50 Mbps" } else { "~35 Mbps" };
    Json(json!({
        "ok": true,
        "mode": mode,
        "bandwidth": bandwidth,
        "rules": rules,
        "pendingDomains": pending_domains,
    }))
}

#[derive(Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExposeReq {
    pub instance_id: Option<String>,
    pub instance_name: Option<String>,
    pub port: u16,
    pub proto: Option<String>,
    pub target: Option<String>,
    pub label: Option<String>,
    pub name: Option<String>,
    pub policy: Option<String>,
    pub node_id: Option<String>,
}

pub async fn wuyuan_expose(
    auth: AuthContext,
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(req): Json<ExposeReq>,
) -> Response {
    let inst_id = req.instance_id.clone().or_else(|| req.instance_name.clone()).unwrap_or_default();
    if auth.is_super_admin() {
        let ep_opt = if let Some(nid) = req.node_id.as_deref().filter(|s| !s.is_empty() && *s != state.config.node_id && *s != "local") {
            resolve_remote_endpoint(&state, nid).await
        } else {
            resolve_remote_for_instance(&state, &inst_id, req.node_id.as_deref()).await.map(|(_, e)| e)
        };
        if let Some(ep) = ep_opt {
            let fwd = serde_json::to_value(&req).unwrap_or_else(|_| json!({}));
            return proxy_json_request(&state, &ep, reqwest::Method::POST, "/api/v1/wuyuan/expose", auth_hdr_str(&headers), Some(fwd)).await;
        }
    }
    let label = req.label.or(req.name).unwrap_or_else(|| format!("服务端口 {}", req.port));
    let proto = req.proto.as_deref().unwrap_or("http");
    let target = req.target.unwrap_or_else(|| format!("127.0.0.1:{}", req.port));
    let policy = req.policy.as_deref().unwrap_or("protected");

    match expose_port_rule(
        &state,
        &inst_id,
        req.port,
        proto,
        &target,
        &label,
        policy,
        &auth.tenant_id,
        None,
    )
    .await
    {
        Ok(rule) => Json(json!({ "ok": true, "rule": rule })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Deserialize)]
pub struct PolicyReq {
    pub id: Option<String>,
    pub port: Option<u16>,
    pub policy: String,
}

pub async fn wuyuan_policy(
    auth: AuthContext,
    State(state): State<AppState>,
    Json(req): Json<PolicyReq>,
) -> Response {
    let key = req
        .id
        .or_else(|| req.port.map(|p| p.to_string()))
        .unwrap_or_default();
    if let Ok(Some(owner)) = sqlx::query_scalar::<_, String>(
        "SELECT tenant_id FROM wuyuan_rules WHERE id = ? OR CAST(port AS TEXT) = ?",
    )
    .bind(&key)
    .bind(&key)
    .fetch_optional(&state.db)
    .await
    {
        if !auth.can_access_tenant(&owner) {
            return err_resp(StatusCode::FORBIDDEN, "无权修改该租户网关策略");
        }
    }
    match update_rule_policy(&state, &key, &req.policy).await {
        Ok(cli) => Json(json!({ "ok": true, "cli": cli, "policy": req.policy })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

pub async fn delete_gateway_rule(
    auth: AuthContext,
    Query(q): Query<DeleteTokenQuery>,
    State(state): State<AppState>,
    body: Option<Json<Value>>,
) -> Response {
    let id = q
        .id
        .or_else(|| body.and_then(|b| b.0["id"].as_str().map(str::to_string)))
        .unwrap_or_default();
    if let Ok(Some(owner)) = sqlx::query_scalar::<_, String>(
        "SELECT tenant_id FROM wuyuan_rules WHERE id = ? OR CAST(port AS TEXT) = ?",
    )
    .bind(&id)
    .bind(&id)
    .fetch_optional(&state.db)
    .await
    {
        if !auth.can_access_tenant(&owner) {
            return err_resp(StatusCode::FORBIDDEN, "无权删除该租户网关规则");
        }
    }
    match delete_rule(&state, &id).await {
        Ok(_) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Deserialize)]
pub struct GatewayModeReq {
    pub mode: String,
    pub prefix: Option<String>,
}

pub async fn set_gateway_mode(
    auth: AuthContext,
    State(state): State<AppState>,
    Json(req): Json<GatewayModeReq>,
) -> Response {
    if !auth.is_super_admin() && auth.tenant_id != "default" {
        return err_resp(StatusCode::FORBIDDEN, "仅管理员可切换全局网关模式");
    }
    let prefix = match req.prefix.filter(|p| !p.trim().is_empty()) {
        Some(p) => p,
        None => get_wuyuan_prefix(&state).await,
    };
    let mode = if req.mode == "direct2053" { "direct2053" } else { "cfTunnel" };
    let bandwidth = if mode == "direct2053" { "50 Mbps" } else { "~35 Mbps" };
    match ensure_gateway_up(&state, &prefix, mode).await {
        Ok(daemon) => Json(json!({ "ok": true, "mode": mode, "prefix": prefix, "bandwidth": bandwidth, "daemon": daemon })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

pub async fn wuyuan_status(_auth: AuthContext, State(state): State<AppState>) -> Response {
    match state.http.get("http://127.0.0.1:19527/api/status").send().await {
        Ok(resp) if resp.status().is_success() => {
            let status: Value = resp.json().await.unwrap_or_else(|_| json!({}));
            Json(json!({ "ok": true, "status": status })).into_response()
        }
        Ok(resp) => err_resp(StatusCode::BAD_GATEWAY, format!("WuYuan 状态返回 {}", resp.status())),
        Err(e) => Json(json!({ "ok": true, "status": { "running": false, "error": e.to_string() } })).into_response(),
    }
}

#[derive(Deserialize)]
pub struct WuYuanActionReq {
    pub action: String,
}

pub async fn wuyuan_action(
    auth: AuthContext,
    State(state): State<AppState>,
    Json(req): Json<WuYuanActionReq>,
) -> Response {
    if !auth.is_super_admin() && auth.tenant_id != "default" {
        return err_resp(StatusCode::FORBIDDEN, "仅管理员可执行网关控制操作");
    }
    let prefix = get_wuyuan_prefix(&state).await;
    let action = req.action.as_str();
    let base = "http://127.0.0.1:19527";
    let res = match action {
        "restart" => {
            let r = state.http.post(format!("{base}/api/restart")).send().await;
            if matches!(r, Ok(ref ok) if ok.status().is_success()) {
                Ok(json!({ "action": "restart" }))
            } else {
                ensure_gateway_up(&state, &prefix, &get_wuyuan_mode(&state).await)
                    .await
                    .map(|d| json!({ "action": "restart", "daemon": d }))
            }
        }
        "retest" => {
            let _ = state.http.post(format!("{base}/api/retest")).send().await;
            let st = state.http.get(format!("{base}/api/status")).send().await;
            match st {
                Ok(r) => Ok(r.json::<Value>().await.unwrap_or_else(|_| json!({}))),
                Err(e) => Err(anyhow::anyhow!(e)),
            }
        }
        "force_v4" => {
            let _ = state
                .http
                .post(format!("{base}/api/mode"))
                .json(&json!({ "mode": "direct", "prefer": "v4" }))
                .send()
                .await;
            ensure_gateway_up(&state, &prefix, "direct2053")
                .await
                .map(|d| json!({ "action": "force_v4", "daemon": d }))
        }
        "force_v6" => {
            let _ = state
                .http
                .post(format!("{base}/api/mode"))
                .json(&json!({ "mode": "direct", "prefer": "v6" }))
                .send()
                .await;
            ensure_gateway_up(&state, &prefix, "direct2053")
                .await
                .map(|d| json!({ "action": "force_v6", "daemon": d }))
        }
        "stop" => {
            let _ = state.http.post(format!("{base}/api/stop")).send().await;
            Ok(json!({ "action": "stop" }))
        }
        _ => Err(anyhow::anyhow!("未知的无垣控制动作: {action}")),
    };
    match res {
        Ok(data) => Json(json!({ "ok": true, "result": data })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

// ============================================================================
// Templates, Plain-Chinese OCI Hub, AppStore, Images & Snapshots
// ============================================================================
pub async fn get_templates(_auth: AuthContext, State(state): State<AppState>) -> Json<Value> {
    let mut list: Vec<Value> = state
        .templates
        .iter()
        .filter_map(|t| serde_json::to_value(t).ok())
        .collect();
    let custom_rows: Vec<(String, String, String, String, String, i64, String)> = sqlx::query_as(
        "SELECT id, family, image, source_type, spec_json, read_only, created_at FROM custom_templates ORDER BY created_at DESC",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    for r in custom_rows {
        let mut spec: Value = serde_json::from_str(&r.4).unwrap_or_else(|_| json!({}));
        spec["id"] = json!(r.0);
        spec["family"] = json!(r.1);
        spec["image"] = json!(r.2);
        spec["sourceType"] = json!(r.3);
        spec["readOnly"] = json!(r.5 != 0);
        spec["custom"] = json!(true);
        spec["createdAt"] = json!(r.6);
        list.push(spec);
    }
    Json(json!({ "ok": true, "templates": list }))
}

pub async fn create_custom_template(
    _auth: AuthContext,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    let id = v["id"].as_str().or_else(|| v["name"].as_str()).unwrap_or("").trim().to_string();
    if id.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "缺少模板 ID / 名称");
    }
    let family = v["family"].as_str().unwrap_or("custom").to_string();
    let source_type = v["sourceType"].as_str().unwrap_or("packages").to_string();
    let mut image = v["image"].as_str().unwrap_or("").trim().to_string();
    if image.is_empty() {
        image = format!("cyanbox/custom-{id}:latest");
    }
    let packages: Vec<String> = v["packages"]
        .as_array()
        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
        .or_else(|| v["packages"].as_str().map(|s| s.split([',', ' ']).map(str::trim).filter(|x| !x.is_empty()).map(str::to_string).collect()))
        .unwrap_or_default();
    let dockerfile = v["dockerfile"].as_str().unwrap_or("").to_string();
    let compose_yaml = v["composeYaml"].as_str().unwrap_or("").to_string();
    let ports: Vec<u16> = v["ports"].as_array().map(|a| a.iter().filter_map(|x| x.as_u64().map(|p| p as u16)).collect()).unwrap_or_default();

    // If Dockerfile or packages provided, build an OCI image on demand if requested
    if v["buildNow"].as_bool() == Some(true) && (!dockerfile.is_empty() || !packages.is_empty()) {
        let df_content = if !dockerfile.is_empty() {
            dockerfile.clone()
        } else {
            format!(
                "FROM cyanbox/base:13\nENV DEBIAN_FRONTEND=noninteractive\nRUN apt-get update && apt-get install -y --no-install-recommends {} && rm -rf /var/lib/apt/lists/*\nCMD [\"sleep\", \"infinity\"]\n",
                packages.join(" ")
            )
        };
        let build_dir = state.config.data_dir.join("tmp").join(format!("tpl-{id}"));
        let _ = std::fs::create_dir_all(&build_dir);
        let _ = std::fs::write(build_dir.join("Dockerfile"), &df_content);
        let bdir_s = build_dir.to_string_lossy().to_string();
        let _ = crate::logging::run_logged_command("docker", None, &["build", "-t", &image, &bdir_s], &[], None).await;
    }

    let spec = json!({
        "id": id,
        "family": family,
        "image": image,
        "packages": packages,
        "dockerfile": dockerfile,
        "composeYaml": compose_yaml,
        "ports": ports,
        "cpus": v["cpus"].as_u64().unwrap_or(2),
        "memory_mib": v["memory_mib"].as_u64().unwrap_or(2048),
        "disk_mib": v["disk_mib"].as_u64().unwrap_or(8192),
    });
    let now = Utc::now().to_rfc3339();
    let _ = sqlx::query(
        "INSERT INTO custom_templates(id, family, image, source_type, spec_json, read_only, created_at) VALUES(?, ?, ?, ?, ?, 0, ?) ON CONFLICT(id) DO UPDATE SET family=excluded.family, image=excluded.image, source_type=excluded.source_type, spec_json=excluded.spec_json",
    )
    .bind(&id)
    .bind(&family)
    .bind(&image)
    .bind(&source_type)
    .bind(spec.to_string())
    .bind(&now)
    .execute(&state.db)
    .await;

    state.emit_event("ok", "模板", format!("已创建自定义模板 {id} ({image})")).await;
    Json(json!({ "ok": true, "template": spec })).into_response()
}

pub async fn delete_template(
    auth: AuthContext,
    Path(id): Path<String>,
    State(state): State<AppState>,
) -> Response {
    if !auth.is_admin_or_above() {
        return err_resp(StatusCode::FORBIDDEN, "需要管理员权限");
    }
    let _ = sqlx::query("DELETE FROM custom_templates WHERE id = ?")
        .bind(&id)
        .execute(&state.db)
        .await;
    Json(json!({ "ok": true, "id": id })).into_response()
}

pub async fn put_templates(
    auth: AuthContext,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    if !auth.is_super_admin() {
        return err_resp(StatusCode::FORBIDDEN, "仅 SuperAdmin 可更新模板配置");
    }
    if let Some(tpl_id) = v["build"].as_str() {
        let build_script = std::path::Path::new("guest/build.py");
        if build_script.is_file() {
            let status = Command::new("python3")
                .arg(build_script)
                .arg(tpl_id)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .await;
            return Json(json!({ "ok": matches!(status, Ok(s) if s.success()), "template": tpl_id })).into_response();
        }
    }
    Json(json!({ "ok": true, "count": state.templates.len() })).into_response()
}

#[derive(Deserialize)]
pub struct CatalogQuery {
    pub q: Option<String>,
    pub cat: Option<String>,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}

pub async fn get_hub(_auth: AuthContext, Query(q): Query<CatalogQuery>) -> Json<Value> {
    let raw = load_catalog_json("oci-hub-zh.json");
    let list = raw.as_array().cloned().unwrap_or_default();
    let needle = q.q.unwrap_or_default().to_lowercase();
    let filtered: Vec<Value> = list
        .into_iter()
        .filter(|it| {
            needle.is_empty()
                || it.to_string().to_lowercase().contains(&needle)
        })
        .collect();
    Json(json!({ "ok": true, "total": filtered.len(), "items": filtered }))
}

pub async fn deploy_from_hub(
    auth: AuthContext,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    let image = v["image"].as_str().unwrap_or("nginx:alpine");
    let name = v["name"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("hub-{}", &uuid::Uuid::new_v4().simple().to_string()[..6]));
    let port = v["port"].as_u64().map(|p| vec![p as u16]).unwrap_or_default();
    match create_and_start_instance(&state, &name, "agent", Some("container"), Some(image), &auth.tenant_id, port).await {
        Ok(inst) => Json(json!({ "ok": true, "instance": inst })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

pub async fn get_appstore(_auth: AuthContext, Query(q): Query<CatalogQuery>) -> Json<Value> {
    let raw = load_catalog_json("appstore-zh.json");
    let list = raw.as_array().cloned().unwrap_or_default();
    let needle = q.q.unwrap_or_default().to_lowercase();
    let cat = q.cat.unwrap_or_default();
    let limit = q.limit.unwrap_or(60).min(200);
    let offset = q.offset.unwrap_or(0);

    let filtered: Vec<Value> = list
        .into_iter()
        .filter(|it| {
            let match_q = needle.is_empty()
                || it["name"].as_str().unwrap_or("").to_lowercase().contains(&needle)
                || it["title"].as_str().unwrap_or("").to_lowercase().contains(&needle)
                || it["summary"].as_str().unwrap_or("").to_lowercase().contains(&needle)
                || it["desc"].as_str().unwrap_or("").to_lowercase().contains(&needle);
            let has_stack_tag = it["stack_tags"]
                .as_array()
                .map(|arr| arr.iter().any(|t| t.as_str() == Some(cat.as_str())))
                .unwrap_or(false);
            let match_c = cat.is_empty()
                || cat == "全部"
                || has_stack_tag
                || (cat == "1Panel 应用库" && (it["deploy_type"].as_str() == Some("1panel") || it["source"].as_str() == Some("1panel-localApps")))
                || (cat == "Docker/Compose" && (it["deploy_type"].as_str() == Some("docker") || it["deploy_type"].as_str() == Some("compose")))
                || (cat == "单文件/单二进制" && it["deploy_type"].as_str() == Some("single-binary"))
                || (cat == "Awesome-Selfhosted" && (it["source"].as_str() == Some("awesome") || it["source"].as_str() == Some("ai")))
                || it["category"].as_str() == Some(cat.as_str());
            match_q && match_c
        })
        .collect();

    let total = filtered.len();
    let page: Vec<Value> = filtered.into_iter().skip(offset).take(limit).collect();
    Json(json!({ "ok": true, "total": total, "offset": offset, "limit": limit, "items": page }))
}

async fn ensure_standalone_docker_compose(_state: &AppState) -> Option<String> {
    if let Some((bin, _dir)) = crate::supervisor::resolve_sidecar_binary("docker-compose") {
        if let Ok(o) = Command::new(&bin).arg("--version").output().await {
            if o.status.success() {
                return Some(bin.to_string_lossy().to_string());
            }
        }
        return Some(bin.to_string_lossy().to_string());
    }
    None
}

async fn ensure_compose_external_networks(yaml: &str) -> Vec<String> {
    let mut created = Vec::new();
    let mut in_networks = false;
    let mut cur_net: Option<String> = None;
    for raw_line in yaml.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = raw_line.len() - raw_line.trim_start().len();
        if indent == 0 {
            in_networks = trimmed == "networks:" || trimmed.starts_with("networks:");
            cur_net = None;
            continue;
        }
        if !in_networks {
            continue;
        }
        if indent <= 2 && trimmed.ends_with(':') {
            cur_net = Some(trimmed.trim_end_matches(':').trim().trim_matches(['"', '\'']).to_string());
            continue;
        }
        if trimmed.starts_with("external:") && trimmed.contains("true") {
            if let Some(net) = cur_net.clone().filter(|s| !s.is_empty()) {
                let ok = Command::new("docker")
                    .args(["network", "inspect", &net])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .await
                    .map(|s| s.success())
                    .unwrap_or(false);
                if !ok {
                    let mk = Command::new("docker")
                        .args(["network", "create", &net])
                        .output()
                        .await;
                    if matches!(mk, Ok(ref o) if o.status.success()) {
                        created.push(net);
                    }
                }
            }
        }
    }
    created
}

async fn push_task_log(
    state: &AppState,
    task_id: &str,
    status: &str,
    progress: u8,
    line: &str,
    logs: &mut Vec<String>,
) {
    if !line.trim().is_empty() {
        logs.push(line.to_string());
        if logs.len() > 200 {
            logs.remove(0);
        }
    }
    let out = json!({
        "progress": progress,
        "message": line,
        "logs": logs,
    });
    let now = Utc::now().to_rfc3339();
    let _ = sqlx::query("UPDATE agent_runs SET status = ?, output_json = ?, updated_at = ? WHERE id = ?")
        .bind(status)
        .bind(out.to_string())
        .bind(&now)
        .bind(task_id)
        .execute(&state.db)
        .await;
}

pub async fn deploy_from_appstore(
    auth: AuthContext,
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    if auth.is_super_admin() {
        if let Some(nids) = v["nodeIds"].as_array().filter(|a| !a.is_empty()) {
            let mut remote_results = Vec::new();
            let mut has_local = false;
            let ah = auth_hdr_str(&headers).map(str::to_string);
            for nid_val in nids {
                if let Some(nid) = nid_val.as_str() {
                    if nid == state.config.node_id || nid == "local" || nid.is_empty() {
                        has_local = true;
                        continue;
                    }
                    if let Some(ep) = resolve_remote_endpoint(&state, nid).await {
                        let mut fwd = v.clone();
                        if let Some(obj) = fwd.as_object_mut() {
                            obj.remove("nodeIds");
                        }
                        let resp = proxy_json_request(&state, &ep, reqwest::Method::POST, "/api/v1/appstore", ah.as_deref(), Some(fwd)).await;
                        let st_code = resp.status().as_u16();
                        let body_bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024).await.unwrap_or_default();
                        let body_json: Value = serde_json::from_slice(&body_bytes).unwrap_or(json!({}));
                        remote_results.push(json!({
                            "nodeId": nid,
                            "ep": ep,
                            "status": st_code,
                            "taskId": body_json["taskId"],
                            "deployMode": body_json["deployMode"]
                        }));
                    }
                }
            }
            if !has_local && !remote_results.is_empty() {
                if let Some(first_tid) = remote_results.iter().find_map(|r| r["taskId"].as_str().map(str::to_string)) {
                    let first_ep = remote_results.iter().find_map(|r| r["ep"].as_str().map(str::to_string)).unwrap_or_default();
                    let hub_tid = format!("rb-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
                    let now = Utc::now().to_rfc3339();
                    let init_out = json!({ "progress": 5, "message": "已转发至远端节点执行部署...", "logs": ["已转发至远端节点执行部署..."] });
                    let _ = sqlx::query(
                        "INSERT INTO agent_runs(id, kind, status, input_json, output_json, created_at, updated_at) VALUES(?, 'binary_deploy', 'running', ?, ?, ?, ?)",
                    )
                    .bind(&hub_tid)
                    .bind(json!({ "remoteTaskId": first_tid, "endpoint": first_ep }).to_string())
                    .bind(init_out.to_string())
                    .bind(&now)
                    .bind(&now)
                    .execute(&state.db)
                    .await;

                    let st_bg = state.clone();
                    let htid_bg = hub_tid.clone();
                    let ah_bg = ah.clone();
                    tokio::spawn(async move {
                        let super_key = std::env::var("CYANBOX_SUPER_ADMIN_KEY").unwrap_or_else(|_| "cyanbox-test-super-2026".to_string());
                        for _ in 0..240 {
                            tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
                            let mut req = st_bg.http.get(format!("{}/api/v1/tasks/{}", first_ep.trim_end_matches('/'), urlencoding::encode(&first_tid)))
                                .header("X-Super-Key", &super_key);
                            if let Some(ref a) = ah_bg { req = req.header(header::AUTHORIZATION, a); }
                            if let Ok(resp) = req.send().await {
                                if let Ok(tv) = resp.json::<Value>().await {
                                    let st = tv["status"].as_str().unwrap_or("running");
                                    let out_str = tv["output"].to_string();
                                    let _ = sqlx::query("UPDATE agent_runs SET status = ?, output_json = ?, updated_at = ? WHERE id = ?")
                                        .bind(st)
                                        .bind(&out_str)
                                        .bind(Utc::now().to_rfc3339())
                                        .bind(&htid_bg)
                                        .execute(&st_bg.db)
                                        .await;
                                    if st == "completed" || st == "failed" {
                                        break;
                                    }
                                }
                            }
                        }
                    });
                    return Json(json!({ "ok": true, "taskId": hub_tid, "remoteResults": remote_results })).into_response();
                }
                return Json(json!({ "ok": true, "remoteResults": remote_results })).into_response();
            }
        }
    }
    let raw_id = v["id"].as_str().unwrap_or("app");
    let name = format!("{}-{}", raw_id.chars().take(12).collect::<String>(), &uuid::Uuid::new_v4().simple().to_string()[..4]);
    if raw_id == "awesome-wordpress" {
        let password = uuid::Uuid::new_v4().simple().to_string();
        let db_name = format!("{name}-db");
        let base = state.config.data_dir.join("app-data").join(&name);
        for dir in [base.join("db"), base.join("wordpress")] {
            if let Err(e) = std::fs::create_dir_all(&dir) {
                return err_resp(StatusCode::INTERNAL_SERVER_ERROR, format!("创建应用数据目录失败: {e}"));
            }
        }
        let db_env = std::collections::HashMap::from([
            ("MARIADB_ROOT_PASSWORD".to_string(), password.clone()),
            ("MARIADB_DATABASE".to_string(), "wordpress".to_string()),
            ("MARIADB_USER".to_string(), "wordpress".to_string()),
            ("MARIADB_PASSWORD".to_string(), password.clone()),
        ]);
        let db = match create_and_start_instance_ext(&state, &db_name, "", Some("container"), Some("mariadb:11.4"), &auth.tenant_id, vec![3306], db_env, vec![format!("{}:/var/lib/mysql", base.join("db").display())]).await {
            Ok(db) => db,
            Err(e) => return err_resp(StatusCode::BAD_GATEWAY, format!("WordPress 数据库启动失败: {e}")),
        };
        let _ = sqlx::query(
            "INSERT OR IGNORE INTO managed_databases(id, name, engine, host, port, username, password, tool, container_id, status, tenant_id, created_at) VALUES(?, ?, 'MySQL', '127.0.0.1', 3306, 'wordpress', ?, 'whodb', ?, 'running', ?, ?)",
        )
        .bind(format!("db-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]))
        .bind(&db_name)
        .bind(&password)
        .bind(format!("cyanbox-{db_name}"))
        .bind(&auth.tenant_id)
        .bind(Utc::now().to_rfc3339())
        .execute(&state.db)
        .await;
        let _ = crate::ops::ensure_cyanbox_net().await;
        let _ = Command::new("docker").args(["network", "connect", "cyanbox-net", &format!("cyanbox-{db_name}")]).output().await;
        let mut db_ready = false;
        for _ in 0..60 {
            let result = Command::new("docker").args(["exec", &format!("cyanbox-{db_name}"), "healthcheck.sh", "--connect", "--innodb_initialized"]).status().await;
            if matches!(result, Ok(s) if s.success()) { db_ready = true; break; }
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
        if !db_ready { return err_resp(StatusCode::BAD_GATEWAY, "WordPress 数据库尚未就绪"); }
        let env = std::collections::HashMap::from([
            ("WORDPRESS_DB_HOST".to_string(), format!("cyanbox-{db_name}:3306")),
            ("WORDPRESS_DB_NAME".to_string(), "wordpress".to_string()),
            ("WORDPRESS_DB_USER".to_string(), "wordpress".to_string()),
            ("WORDPRESS_DB_PASSWORD".to_string(), password),
        ]);
        let res_wp = create_and_start_instance_ext(&state, &name, "", Some("container"), Some("wordpress:php8.3-apache"), &auth.tenant_id, vec![80], env, vec![format!("{}:/var/www/html", base.join("wordpress").display())]).await;
        if res_wp.is_ok() {
            let _ = Command::new("docker").args(["network", "connect", "cyanbox-net", &format!("cyanbox-{name}")]).output().await;
        }
        return match res_wp {
            Ok(inst) => Json(json!({ "ok": true, "instance": inst })).into_response(),
            Err(e) => err_resp(StatusCode::BAD_GATEWAY, format!("WordPress 启动失败: {e}")),
        };
    }
    let (image, port, data_mount) = match raw_id {
        "awesome-memos" => ("neosmemo/memos:stable".to_string(), 5230u16, "/var/opt/memos".to_string()),
        "1panel-vocechat" => ("privoce/vocechat-server:latest".to_string(), 3000u16, "/home/vocechat-server/data".to_string()),
        _ => {
            // Dynamically look up catalog item from disk appstore-zh.json
            let catalog = load_catalog_json("appstore-zh.json");
            let item = catalog
                .as_array()
                .and_then(|arr| arr.iter().find(|x| x["id"].as_str() == Some(raw_id)))
                .cloned()
                .unwrap_or(Value::Null);

            let selected_ver = v["version"].as_str().and_then(|ver| {
                item["versions"].as_array().and_then(|arr| {
                    arr.iter().find(|x| x["version"].as_str() == Some(ver)).cloned()
                })
            });

            let deploy_mode = v["deploy_mode"]
                .as_str()
                .or_else(|| selected_ver.as_ref().and_then(|sv| sv["deploy_mode"].as_str()))
                .or_else(|| item["deploy_mode"].as_str())
                .unwrap_or("compose");

            if deploy_mode == "binary" {
                let req_port = v["port"]
                    .as_u64()
                    .or_else(|| selected_ver.as_ref().and_then(|sv| sv["port"].as_u64()))
                    .or_else(|| item["port"].as_u64())
                    .unwrap_or(8091) as u16;
                let start_cmd = v["startCmd"]
                    .as_str()
                    .or_else(|| v["start_cmd"].as_str())
                    .or_else(|| selected_ver.as_ref().and_then(|sv| sv["start_cmd"].as_str()))
                    .or_else(|| item["start_cmd"].as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let assets = selected_ver
                    .as_ref()
                    .and_then(|sv| sv.get("binary_assets"))
                    .filter(|a| a.is_object())
                    .unwrap_or(&item["binary_assets"]);
                let arch_key = if cfg!(target_os = "windows") {
                    "windows_amd64"
                } else if cfg!(target_arch = "aarch64") {
                    "linux_arm64"
                } else {
                    "linux_amd64"
                };
                let download_url = v["binaryUrl"]
                    .as_str()
                    .or_else(|| assets[arch_key].as_str())
                    .or_else(|| assets["linux_amd64"].as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();

                let home_dir = std::env::var("HOME")
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|_| state.config.data_dir.clone());
                let app_dir = home_dir.join(".cyanbox").join("apps").join(&name);
                if let Err(e) = std::fs::create_dir_all(&app_dir) {
                    return err_resp(StatusCode::INTERNAL_SERVER_ERROR, format!("创建单二进制目录失败: {e}"));
                }
                let inst_dir = state.config.data_dir.join("instances").join(&name);
                let _ = std::fs::create_dir_all(&inst_dir);
                let inst_id = format!("bin-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
                let now = Utc::now().to_rfc3339();
                let _ = sqlx::query(
                    "INSERT INTO instances(id, name, kind, engine, template_id, image, status, ip, primary_port, cpus, memory_mib, disk_mib, tenant_id, node_id, created_at) VALUES(?, ?, 'binary', 'native-binary', ?, 'native-binary', 'starting', '127.0.0.1', ?, 1, 256, 1024, ?, ?, ?) ON CONFLICT(name) DO UPDATE SET status='starting', primary_port=excluded.primary_port",
                )
                .bind(&inst_id)
                .bind(&name)
                .bind(raw_id)
                .bind(req_port as i64)
                .bind(&auth.tenant_id)
                .bind(&state.config.node_id)
                .bind(&now)
                .execute(&state.db)
                .await;

                let task_id = format!("app-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
                let init_out = json!({ "progress": 5, "message": "准备下载单二进制应用...", "logs": ["准备下载单二进制应用..."] });
                let _ = sqlx::query(
                    "INSERT INTO agent_runs(id, kind, status, input_json, output_json, created_at, updated_at) VALUES(?, 'binary_deploy', 'running', ?, ?, ?, ?)",
                )
                .bind(&task_id)
                .bind(json!({ "app": raw_id, "name": name, "port": req_port, "url": download_url, "start_cmd": start_cmd }).to_string())
                .bind(init_out.to_string())
                .bind(&now)
                .bind(&now)
                .execute(&state.db)
                .await;

                let st_bg = state.clone();
                let tid_bg = task_id.clone();
                let name_bg = name.clone();
                let iid_bg = inst_id.clone();
                tokio::spawn(async move {
                    deploy_native_binary_task(st_bg, tid_bg, iid_bg, name_bg, app_dir, inst_dir, download_url, start_cmd, req_port).await;
                });

                return Json(json!({
                    "ok": true,
                    "taskId": task_id,
                    "name": name,
                    "deployMode": "binary",
                    "port": req_port,
                }))
                .into_response();
            }

            let compose_src = v["composeYaml"]
                .as_str()
                .or_else(|| v["compose_yaml"].as_str())
                .or_else(|| v["compose"].as_str())
                .or_else(|| selected_ver.as_ref().and_then(|sv| sv["compose"].as_str()))
                .or_else(|| item["compose"].as_str())
                .or_else(|| item["composeYaml"].as_str())
                .or_else(|| item["compose_yaml"].as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);

            let mut db_env = std::collections::HashMap::<String, String>::new();
            let yaml_upper = compose_src.as_deref().unwrap_or("").to_ascii_uppercase();
            let required_engine: Option<&str> = if yaml_upper.contains("WORDPRESS_DB_") || yaml_upper.contains("MYSQL_") || yaml_upper.contains("MARIADB_") || yaml_upper.contains("MYSQL://") {
                Some("mysql")
            } else if yaml_upper.contains("POSTGRES_") || yaml_upper.contains("POSTGRES://") || yaml_upper.contains("POSTGRESQL://") || yaml_upper.contains("DATABASE_URL") {
                Some("postgres")
            } else if yaml_upper.contains("REDIS_") {
                Some("redis")
            } else {
                None
            };
            let mut matched_db: Option<(String, String, i64, String, String, String)> = None;
            if let Some(db_id) = v["dbId"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                if let Ok(Some(row)) = sqlx::query_as::<_, (String, String, i64, String, String, String)>(
                    "SELECT engine, host, port, name, username, password FROM managed_databases WHERE id = ?",
                )
                .bind(db_id)
                .fetch_optional(&state.db)
                .await
                {
                    let eng_low = row.0.to_ascii_lowercase();
                    let ok_match = match required_engine {
                        Some("mysql") => eng_low.contains("mysql") || eng_low.contains("maria"),
                        Some("postgres") => eng_low.contains("postgres"),
                        Some("redis") => eng_low.contains("redis"),
                        _ => true,
                    };
                    if ok_match {
                        matched_db = Some(row);
                    }
                }
            }
            if matched_db.is_none() {
                if let Some(req_eng) = required_engine {
                    let clean_db_name = v["autoDbName"].as_str().filter(|n| !n.is_empty() && n.len() <= 32 && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).map(str::to_owned).unwrap_or_else(|| format!("{}_{}", raw_id.replace('-', "_").chars().take(12).collect::<String>(), &uuid::Uuid::new_v4().simple().to_string()[..4]));
                    if let Ok(prov) = crate::ops::provision_database(&state, &clean_db_name, req_eng, &auth.tenant_id).await {
                        let d = &prov["database"];
                        matched_db = Some((
                            d["engine"].as_str().unwrap_or(req_eng).to_string(),
                            format!("cyanbox-db-{clean_db_name}"),
                            match req_eng { "mysql" => 3306, "redis" => 6379, _ => 5432 },
                            d["name"].as_str().unwrap_or(&clean_db_name).to_string(),
                            d["username"].as_str().unwrap_or("root").to_string(),
                            d["password"].as_str().unwrap_or("").to_string(),
                        ));
                    }
                }
            }
            if let Some((eng, _host, _dport, dname, duser, dpass)) = matched_db {
                let eng_low = eng.to_ascii_lowercase();
                let internal_host = format!("cyanbox-db-{dname}");
                let internal_port = if eng_low.contains("mysql") || eng_low.contains("maria") {
                    3306
                } else if eng_low.contains("redis") {
                    6379
                } else if eng_low.contains("mongo") {
                    27017
                } else {
                    5432
                };
                db_env.insert("DB_ENGINE".into(), eng.clone());
                db_env.insert("DB_HOST".into(), internal_host.clone());
                db_env.insert("DB_PORT".into(), internal_port.to_string());
                db_env.insert("DB_NAME".into(), dname.clone());
                db_env.insert("DB_USER".into(), duser.clone());
                db_env.insert("DB_PASSWORD".into(), dpass.clone());
                db_env.insert("WORDPRESS_DB_HOST".into(), format!("{internal_host}:{internal_port}"));
                db_env.insert("WORDPRESS_DB_NAME".into(), dname.clone());
                db_env.insert("WORDPRESS_DB_USER".into(), duser.clone());
                db_env.insert("WORDPRESS_DB_PASSWORD".into(), dpass.clone());
                let scheme = if eng_low.contains("postgres") { "postgres" } else if eng_low.contains("mongo") { "mongodb" } else if eng_low.contains("redis") { "redis" } else { "mysql" };
                db_env.insert("DATABASE_URL".into(), format!("{scheme}://{duser}:{dpass}@{internal_host}:{internal_port}/{dname}"));
            }

            let verified = item["verified"].as_bool().unwrap_or(false)
                || item["recipe"].as_bool().unwrap_or(false)
                || compose_src.is_some();

            if !verified && item["image"].as_str().unwrap_or("").is_empty() {
                return err_resp(StatusCode::BAD_REQUEST, "此应用尚未配置可验证的部署方案");
            }

            if let Some(yaml) = compose_src {
                let req_port = v["port"].as_u64().or_else(|| item["port"].as_u64()).unwrap_or(8080) as u16;
                let stack_name = format!("cyanbox-{name}");
                let mut all_env = std::collections::HashMap::<String, String>::new();
                if let Some(env_str) = v["env"].as_str() {
                    for pair in env_str.split([',', '\n']) {
                        if let Some((k, val)) = pair.split_once('=') {
                            let kt = k.trim();
                            if !kt.is_empty() {
                                all_env.insert(kt.to_string(), val.trim().to_string());
                            }
                        }
                    }
                }
                // Always enforce matched/auto-provisioned DB credentials over any placeholder defaults
                for (k, val) in &db_env {
                    all_env.insert(k.clone(), val.clone());
                }
                if let (Some(h), Some(pt), Some(dn), Some(du), Some(dp)) = (
                    db_env.get("DB_HOST"),
                    db_env.get("DB_PORT"),
                    db_env.get("DB_NAME"),
                    db_env.get("DB_USER"),
                    db_env.get("DB_PASSWORD"),
                ) {
                    let keys: Vec<String> = all_env.keys().cloned().collect();
                    for k in keys {
                        let ku = k.to_ascii_uppercase();
                        if ku.ends_with("_DB_HOST") || matches!(ku.as_str(), "POSTGRES_HOST" | "MYSQL_HOST" | "MARIADB_HOST") {
                            all_env.insert(k, if ku.contains("WORDPRESS") { format!("{h}:{pt}") } else { h.clone() });
                        } else if ku.ends_with("_DB_PORT") || matches!(ku.as_str(), "POSTGRES_PORT" | "MYSQL_PORT") {
                            all_env.insert(k, pt.clone());
                        } else if ku.ends_with("_DB_NAME") || matches!(ku.as_str(), "POSTGRES_DB" | "MYSQL_DATABASE" | "MARIADB_DATABASE") {
                            all_env.insert(k, dn.clone());
                        } else if ku.ends_with("_DB_USER") || matches!(ku.as_str(), "POSTGRES_USER" | "MYSQL_USER" | "MARIADB_USER") {
                            all_env.insert(k, du.clone());
                        } else if ku.ends_with("_DB_PASSWORD") || matches!(ku.as_str(), "POSTGRES_PASSWORD" | "MYSQL_PASSWORD" | "MARIADB_PASSWORD") {
                            all_env.insert(k, dp.clone());
                        }
                    }
                }
                let mut rendered_yaml = yaml
                    .replace("${CONTAINER_NAME}", &stack_name)
                    .replace("{$CONTAINER_NAME}", &stack_name)
                    .replace("${PANEL_APP_PORT_HTTP}", &req_port.to_string())
                    .replace("{$PANEL_APP_PORT_HTTP}", &req_port.to_string())
                    .replace("1panel-network", "cyanbox-net")
                    .replace("driver: bridge", "external: true");
                if !rendered_yaml.contains("cyanbox-net:") {
                    rendered_yaml.push_str("\nnetworks:\n  cyanbox-net:\n    external: true\n");
                }
                for (k, val) in &all_env {
                    rendered_yaml = rendered_yaml.replace(&format!("${{{k}}}"), val);
                    rendered_yaml = rendered_yaml.replace(&format!("{{${k}}}"), val);
                }
                let env_block = all_env
                    .iter()
                    .map(|(k, val)| format!("{k}={val}"))
                    .collect::<Vec<_>>()
                    .join("\n");

                let home_dir = std::env::var("HOME")
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|_| state.config.data_dir.clone());
                let stack_dir = home_dir.join(".cyanbox").join("stacks").join(&name);
                if let Err(e) = std::fs::create_dir_all(&stack_dir) {
                    return err_resp(StatusCode::INTERNAL_SERVER_ERROR, format!("创建编排目录失败: {e}"));
                }
                let compose_path = stack_dir.join("docker-compose.yml");
                if let Err(e) = std::fs::write(&compose_path, &rendered_yaml) {
                    return err_resp(StatusCode::INTERNAL_SERVER_ERROR, format!("写入 docker-compose.yml 失败: {e}"));
                }
                if !env_block.is_empty() {
                    let _ = std::fs::write(stack_dir.join(".env"), format!("{env_block}\n"));
                }

                let task_id = format!("app-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
                let now = Utc::now().to_rfc3339();
                let init_out = json!({
                    "progress": 5,
                    "message": format!("已生成编排文件: {}", compose_path.display()),
                    "logs": [format!("已生成编排文件: {}", compose_path.display())],
                });
                let _ = sqlx::query(
                    "INSERT INTO agent_runs(id, kind, status, input_json, output_json, created_at, updated_at) VALUES(?, ?, 'running', ?, ?, ?, ?)",
                )
                .bind(&task_id)
                .bind("appstore_deploy")
                .bind(json!({ "app": raw_id, "stack": stack_name, "port": req_port }).to_string())
                .bind(init_out.to_string())
                .bind(&now)
                .bind(&now)
                .execute(&state.db)
                .await;

                let st_bg = state.clone();
                let tid_bg = task_id.clone();
                let sname_bg = stack_name.clone();
                let app_name_bg = name.clone();
                let yaml_bg = rendered_yaml.clone();
                let env_bg = all_env.clone();
                let cpath_bg = compose_path.clone();

                tokio::spawn(async move {
                    use tokio::io::{AsyncBufReadExt, BufReader};
                    let mut logs = vec![format!("已生成编排文件: {}", cpath_bg.display())];

                    crate::ops::ensure_cyanbox_net().await;
                    // Prune idle legacy *_1panel-network bridges to keep IPv4 subnet pool healthy
                    if let Ok(net_out) = Command::new("docker").args(["network", "ls", "--filter", "name=1panel-network", "--format", "{{.Name}}"]).output().await {
                        for net_name in String::from_utf8_lossy(&net_out.stdout).lines().map(str::trim).filter(|s| !s.is_empty()) {
                            let _ = Command::new("docker").args(["network", "rm", net_name]).output().await;
                        }
                    }
                    let created_nets = ensure_compose_external_networks(&yaml_bg).await;
                    for net in created_nets {
                        push_task_log(&st_bg, &tid_bg, "running", 12, &format!("已自动创建缺失的 external 网络: {net}"), &mut logs).await;
                    }

                    push_task_log(&st_bg, &tid_bg, "running", 20, "检查本地 docker-compose 二进制...", &mut logs).await;
                    let Some(compose_bin) = ensure_standalone_docker_compose(&st_bg).await else {
                        push_task_log(&st_bg, &tid_bg, "failed", 100, "未找到 docker-compose 二进制，请检查 bin/ 目录", &mut logs).await;
                        return;
                    };
                    push_task_log(&st_bg, &tid_bg, "running", 35, &format!("执行 {compose_bin} -f {} -p {sname_bg} up -d --remove-orphans", cpath_bg.display()), &mut logs).await;

                    let mut cmd = Command::new(&compose_bin);
                    cmd.args(["-f"])
                        .arg(&cpath_bg)
                        .args(["-p", &sname_bg, "up", "-d", "--force-recreate", "--remove-orphans"])
                        .stdout(Stdio::piped())
                        .stderr(Stdio::piped());
                    for (k, val) in &env_bg {
                        cmd.env(k, val);
                    }
                    let mut child = match cmd.spawn() {
                        Ok(c) => c,
                        Err(e) => {
                            push_task_log(&st_bg, &tid_bg, "failed", 100, &format!("启动 docker-compose 失败: {e}"), &mut logs).await;
                            return;
                        }
                    };
                    let stdout = child.stdout.take();
                    let stderr = child.stderr.take();
                    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
                    if let Some(out) = stdout {
                        let tx1 = tx.clone();
                        tokio::spawn(async move {
                            let mut lines = BufReader::new(out).lines();
                            while let Ok(Some(l)) = lines.next_line().await {
                                let _ = tx1.send(l);
                            }
                        });
                    }
                    if let Some(err) = stderr {
                        let tx2 = tx.clone();
                        tokio::spawn(async move {
                            let mut lines = BufReader::new(err).lines();
                            while let Ok(Some(l)) = lines.next_line().await {
                                let _ = tx2.send(l);
                            }
                        });
                    }
                    drop(tx);
                    let mut pct = 40u8;
                    while let Some(line) = rx.recv().await {
                        pct = (pct + 4).min(90);
                        push_task_log(&st_bg, &tid_bg, "running", pct, &line, &mut logs).await;
                    }
                    let status = child.wait().await;
                    let code = status.as_ref().ok().and_then(|s| s.code()).unwrap_or(-1);
                    crate::logging::log_event("sidecar_cmd", if code == 0 { "info" } else { "error" }, json!({
                        "program": "docker-compose",
                        "argv": ["-f", cpath_bg.to_string_lossy(), "-p", sname_bg, "up", "-d", "--remove-orphans"],
                        "exit_code": code,
                    }));
                    if !matches!(status, Ok(s) if s.success()) {
                        push_task_log(&st_bg, &tid_bg, "failed", 100, &format!("docker-compose 退出失败 (code={code})"), &mut logs).await;
                        return;
                    }

                    // Strictly verify container is running in docker ps before marking completed
                    let ps_out = Command::new("docker")
                        .args(["ps", "--filter", &format!("label=com.docker.compose.project={sname_bg}"), "--format", "{{.Names}} ({{.Status}})"])
                        .output()
                        .await;
                    let mut running_containers = ps_out
                        .as_ref()
                        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                        .unwrap_or_default();
                    if running_containers.is_empty() {
                        let ps_name = Command::new("docker")
                            .args(["ps", "--filter", &format!("name={app_name_bg}"), "--format", "{{.Names}} ({{.Status}})"])
                            .output()
                            .await;
                        running_containers = ps_name
                            .as_ref()
                            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                            .unwrap_or_default();
                    }
                    if running_containers.is_empty() {
                        push_task_log(&st_bg, &tid_bg, "failed", 100, "docker ps 未检测到运行中的目标容器，部署未生效", &mut logs).await;
                        return;
                    }
                    crate::gitci::sync_managed_docker_instances(&st_bg).await;
                    push_task_log(&st_bg, &tid_bg, "completed", 100, &format!("部署成功，运行容器: {running_containers}"), &mut logs).await;
                });

                return Json(json!({
                    "ok": true,
                    "taskId": task_id,
                    "stack": stack_name,
                    "name": name,
                    "port": req_port,
                    "dbBound": !db_env.is_empty(),
                }))
                .into_response();
            }

            let img = item["image"].as_str().unwrap_or("nginx:alpine").to_string();
            let req_port = v["port"].as_u64().or_else(|| item["port"].as_u64()).unwrap_or(80) as u16;
            let data_dir = state.config.data_dir.join("app-data").join(&name);
            let _ = std::fs::create_dir_all(&data_dir);
            let binds = vec![format!("{}:/data", data_dir.display())];
            return match create_and_start_instance_ext(&state, &name, "", v["kind"].as_str(), Some(&img), &auth.tenant_id, vec![req_port], db_env, binds).await {
                Ok(inst) => Json(json!({ "ok": true, "instance": inst })).into_response(),
                Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
            };
        }
    };
    let data_dir = state.config.data_dir.join("app-data").join(&name);
    if let Err(e) = std::fs::create_dir_all(&data_dir) {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, format!("创建应用数据目录失败: {e}"));
    }
    let binds = vec![format!("{}:{data_mount}", data_dir.display())];
    match create_and_start_instance_ext(&state, &name, "", Some("container"), Some(&image), &auth.tenant_id, vec![port], std::collections::HashMap::new(), binds).await {
        Ok(inst) => Json(json!({ "ok": true, "instance": inst })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

pub async fn delete_image(_auth: AuthContext, Query(q): Query<std::collections::HashMap<String, String>>) -> Response {
    let image_ref = q.get("ref").map(|s| s.trim()).unwrap_or("");
    if image_ref.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "需要提供镜像 ref");
    }
    match tokio::process::Command::new("docker").args(["rmi", "-f", image_ref]).output().await {
        Ok(o) if o.status.success() => Json(json!({ "ok": true, "output": String::from_utf8_lossy(&o.stdout).to_string() })).into_response(),
        Ok(o) => err_resp(StatusCode::BAD_GATEWAY, String::from_utf8_lossy(&o.stderr).to_string()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

pub async fn prune_images(_auth: AuthContext) -> Response {
    match tokio::process::Command::new("docker").args(["image", "prune", "-f"]).output().await {
        Ok(o) if o.status.success() => Json(json!({ "ok": true, "output": String::from_utf8_lossy(&o.stdout).to_string() })).into_response(),
        Ok(o) => err_resp(StatusCode::BAD_GATEWAY, String::from_utf8_lossy(&o.stderr).to_string()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

pub async fn list_images(_auth: AuthContext) -> Json<Value> {
    let mut images = Vec::new();
    if let Ok((200, val)) = docker_http_json("GET", "/images/json", None).await {
        if let Some(arr) = val.as_array() {
            for img in arr {
                let tag = img["RepoTags"]
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(|v| v.as_str())
                    .unwrap_or("<none>");
                let size_mb = img["Size"].as_u64().unwrap_or(0) / (1024 * 1024);
                images.push(json!({
                    "id": img["Id"],
                    "ref": tag,
                    "sizeMb": size_mb,
                    "source": "Docker Daemon (/var/run/docker.sock)",
                }));
            }
        }
    }
    Json(json!({ "ok": true, "source": "Docker Daemon (/var/run/docker.sock)", "images": images }))
}

pub async fn pull_or_build_image(
    _auth: AuthContext,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    let reference = v["image"].as_str().unwrap_or("debian:13-slim");
    match pull_image_with_progress(&state, reference).await {
        Ok(_) => Json(json!({ "ok": true, "image": reference })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_GATEWAY, e.to_string()),
    }
}

pub async fn list_snapshots(auth: AuthContext, State(state): State<AppState>) -> Json<Value> {
    let rows: Vec<(String, String, String, i64, String, String, String, String)> = sqlx::query_as(
        "SELECT s.id, s.instance_id, s.name, s.size_mb, s.backend, s.path, s.created_at, COALESCE(i.tenant_id, 'default') FROM snapshots s LEFT JOIN instances i ON s.instance_id = i.id ORDER BY s.created_at DESC",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    let snaps: Vec<Value> = rows
        .into_iter()
        .filter(|r| auth.can_access_tenant(&r.7))
        .map(|r| json!({ "id": r.0, "instanceId": r.1, "name": r.2, "sizeMb": r.3, "backend": r.4, "path": r.5, "createdAt": r.6 }))
        .collect();
    Json(json!({ "ok": true, "snapshots": snaps }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateSnapshotReq {
    pub instance: String,
    pub name: Option<String>,
}

pub async fn create_snapshot(
    auth: AuthContext,
    State(state): State<AppState>,
    Json(req): Json<CreateSnapshotReq>,
) -> Response {
    let Ok(Some(inst)) = get_instance_by_name(&state, &req.instance).await else {
        return err_resp(StatusCode::NOT_FOUND, "实例不存在");
    };
    if !auth.can_access_tenant(&inst.tenant_id) {
        return err_resp(StatusCode::FORBIDDEN, "无权访问");
    }
    match create_cow_snapshot(&state, &inst.name, req.name.as_deref()).await {
        Ok(snap) => Json(json!({ "ok": true, "snapshot": snap })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

pub async fn delete_snapshot(
    auth: AuthContext,
    Query(q): Query<DeleteTokenQuery>,
    State(state): State<AppState>,
) -> Response {
    let id = q.id.unwrap_or_default();
    let row: Option<(String, String)> = sqlx::query_as(
        "SELECT s.path, COALESCE(i.tenant_id, 'default') FROM snapshots s LEFT JOIN instances i ON s.instance_id = i.id WHERE s.id = ?",
    )
    .bind(&id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();
    if let Some((snap_path, tenant_id)) = row {
        if !auth.can_access_tenant(&tenant_id) {
            return err_resp(StatusCode::FORBIDDEN, "无权删除该租户快照");
        }
        let _ = sqlx::query("DELETE FROM snapshots WHERE id = ?")
            .bind(&id)
            .execute(&state.db)
            .await;
        gc_snapshot_artifacts(&state, &id, &snap_path).await;
    }
    Json(json!({ "ok": true })).into_response()
}

pub async fn clone_snapshot(
    auth: AuthContext,
    Path(id): Path<String>,
    Query(nq): Query<NodeQuery>,
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    if auth.is_super_admin() {
        if let Some(nid) = nq.node_id.as_deref().filter(|s| !s.is_empty() && *s != state.config.node_id && *s != "local") {
            if let Some(ep) = resolve_remote_endpoint(&state, nid).await {
                let path = format!("/api/v1/snapshots/{}/clones", urlencoding::encode(&id));
                return proxy_json_request(&state, &ep, reqwest::Method::POST, &path, auth_hdr_str(&headers), Some(v)).await;
            }
        }
    }
    if let Ok(Some(tenant_id)) = sqlx::query_scalar::<_, String>(
        "SELECT COALESCE(i.tenant_id, 'default') FROM snapshots s LEFT JOIN instances i ON s.instance_id = i.id WHERE s.id = ? OR s.name = ?",
    )
    .bind(&id)
    .bind(&id)
    .fetch_optional(&state.db)
    .await
    {
        if !auth.can_access_tenant(&tenant_id) {
            return err_resp(StatusCode::FORBIDDEN, "无权克隆该租户快照");
        }
    }
    let clone_name = v["name"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("clone-{}", &uuid::Uuid::new_v4().simple().to_string()[..6]));
    match clone_from_snapshot(&state, &id, &clone_name).await {
        Ok(inst) => Json(json!({ "ok": true, "instance": inst })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

pub async fn rollback_snapshot(
    auth: AuthContext,
    Path((name, snap_id)): Path<(String, String)>,
    Query(nq): Query<NodeQuery>,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Response {
    if auth.is_super_admin() {
        if let Some((_, ep)) = resolve_remote_for_instance(&state, &name, nq.node_id.as_deref()).await {
            let path = format!("/api/v1/instances/{}/snapshots/{}/rollback", urlencoding::encode(&name), urlencoding::encode(&snap_id));
            return proxy_json_request(&state, &ep, reqwest::Method::POST, &path, auth_hdr_str(&headers), None).await;
        }
    }
    let Ok(Some(inst)) = get_instance_by_name(&state, &name).await else {
        return err_resp(StatusCode::NOT_FOUND, "实例不存在");
    };
    if !auth.can_access_tenant(&inst.tenant_id) {
        return err_resp(StatusCode::FORBIDDEN, "无权访问");
    }
    match rollback_instance_snapshot(&state, &inst.name, &snap_id).await {
        Ok(updated) => Json(json!({ "ok": true, "instance": updated })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

pub async fn snapshot_instance_by_id(
    auth: AuthContext,
    Path(name): Path<String>,
    Query(nq): Query<NodeQuery>,
    headers: HeaderMap,
    State(state): State<AppState>,
    body: Option<Json<Value>>,
) -> Response {
    if auth.is_super_admin() {
        if let Some((_, ep)) = resolve_remote_for_instance(&state, &name, nq.node_id.as_deref()).await {
            let path = format!("/api/v1/instances/{}/snapshot", urlencoding::encode(&name));
            return proxy_json_request(&state, &ep, reqwest::Method::POST, &path, auth_hdr_str(&headers), body.map(|b| b.0)).await;
        }
    }
    let Ok(Some(inst)) = get_instance_by_name(&state, &name).await else {
        return err_resp(StatusCode::NOT_FOUND, "实例不存在");
    };
    if !auth.can_access_tenant(&inst.tenant_id) {
        return err_resp(StatusCode::FORBIDDEN, "无权访问");
    }
    let snap_name = body.as_ref().and_then(|b| b.0["name"].as_str()).map(str::to_string);
    match create_cow_snapshot(&state, &inst.name, snap_name.as_deref()).await {
        Ok(snap) => Json(json!({ "ok": true, "snapshot": snap })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

pub async fn snapshot_to_template(
    auth: AuthContext,
    Path(id): Path<String>,
    State(state): State<AppState>,
    body: Option<Json<Value>>,
) -> Response {
    let row: Option<(String, String, String, String, String)> = sqlx::query_as(
        "SELECT s.instance_id, s.name, s.backend, s.path, COALESCE(i.tenant_id, 'default') FROM snapshots s LEFT JOIN instances i ON s.instance_id = i.id WHERE s.id = ? OR s.name = ?",
    )
    .bind(&id)
    .bind(&id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();
    let Some((inst_id, snap_name, backend, snap_path, owner)) = row else {
        return err_resp(StatusCode::NOT_FOUND, "快照不存在");
    };
    if !auth.can_access_tenant(&owner) {
        return err_resp(StatusCode::FORBIDDEN, "无权操作该快照");
    }
    let tpl_id = body
        .as_ref()
        .and_then(|b| b.0["templateId"].as_str().or_else(|| b.0["name"].as_str()))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("tpl-{snap_name}"));
    let image = if snap_path.is_empty() {
        format!("cyanbox-snap/{snap_name}:latest")
    } else {
        snap_path.clone()
    };
    let mut src_ports: Vec<u16> = Vec::new();
    let mut src_env: Value = json!({});
    let mut src_cmd: Value = json!([]);
    let mut src_cpus: i64 = 2;
    let mut src_mem: i64 = 2048;
    let mut src_disk: i64 = 8192;
    let mut src_kind = "container".to_string();
    if let Ok(Some((pj, ej, cj, cp, mem, dsk, knd, pp))) = sqlx::query_as::<_, (String, String, String, i64, i64, i64, String, i64)>(
        "SELECT ports_json, env_json, command_json, cpus, memory_mib, disk_mib, kind, primary_port FROM instances WHERE id = ?",
    )
    .bind(&inst_id)
    .fetch_optional(&state.db)
    .await
    {
        src_ports = serde_json::from_str::<Vec<u16>>(&pj).unwrap_or_default();
        if src_ports.is_empty() && pp > 0 {
            src_ports.push(pp as u16);
        }
        src_env = serde_json::from_str::<Value>(&ej).unwrap_or_else(|_| json!({}));
        src_cmd = serde_json::from_str::<Value>(&cj).unwrap_or_else(|_| json!([]));
        src_cpus = cp;
        src_mem = mem;
        src_disk = dsk;
        src_kind = knd;
    }
    let pb_ports: Vec<i64> = sqlx::query_scalar("SELECT container_port FROM port_bindings WHERE instance_id = ?")
        .bind(&inst_id)
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();
    for cp in pb_ports {
        if cp > 0 && !src_ports.contains(&(cp as u16)) {
            src_ports.push(cp as u16);
        }
    }
    let spec = json!({
        "id": tpl_id,
        "family": "snapshot-template",
        "image": image,
        "fromSnapshotId": id,
        "fromInstanceId": inst_id,
        "backend": backend,
        "kind": src_kind,
        "readOnly": true,
        "cpus": src_cpus,
        "memory_mib": src_mem,
        "disk_mib": src_disk,
        "ports": src_ports,
        "env": src_env,
        "command": src_cmd
    });
    let now = Utc::now().to_rfc3339();
    let _ = sqlx::query(
        "INSERT INTO custom_templates(id, family, image, source_type, spec_json, read_only, created_at) VALUES(?, 'snapshot-template', ?, 'snapshot', ?, 1, ?) ON CONFLICT(id) DO UPDATE SET image=excluded.image, spec_json=excluded.spec_json, read_only=1",
    )
    .bind(&tpl_id)
    .bind(&image)
    .bind(spec.to_string())
    .bind(&now)
    .execute(&state.db)
    .await;

    state.emit_event("ok", "模板", format!("已将快照 {snap_name} 转换为只读模板 {tpl_id}")).await;
    Json(json!({ "ok": true, "template": spec })).into_response()
}

pub async fn cow_clone_template(
    auth: AuthContext,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    let tpl_id = v["templateId"].as_str().or_else(|| v["id"].as_str()).unwrap_or("").trim();
    if tpl_id.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "缺少 templateId");
    }
    let new_name = v["name"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("{}-{}", tpl_id.chars().take(10).collect::<String>(), &uuid::Uuid::new_v4().simple().to_string()[..4]));

    // Check if custom template came from a snapshot -> use CoW snapshot clone
    if let Ok(Some((spec_json,))) = sqlx::query_as::<_, (String,)>(
        "SELECT spec_json FROM custom_templates WHERE id = ?",
    )
    .bind(tpl_id)
    .fetch_optional(&state.db)
    .await
    {
        if let Ok(spec) = serde_json::from_str::<Value>(&spec_json) {
            if let Some(snap_id) = spec["fromSnapshotId"].as_str() {
                // On Linux/KVM with a3s-box, attempt snapshot-fork if available
                if let Some((a3s_bin, _)) = crate::supervisor::resolve_sidecar_binary("a3s-box") {
                    let _ = crate::logging::run_logged_command(
                        "a3s-box",
                        Some(&a3s_bin),
                        &["snapshot", "restore", snap_id],
                        &[],
                        None,
                    )
                    .await;
                }
                return match clone_from_snapshot(&state, snap_id, &new_name).await {
                    Ok(inst) => Json(json!({ "ok": true, "instance": inst, "cow": true })).into_response(),
                    Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
                };
            }
        }
    }

    let kind = v["kind"].as_str().or(Some("container"));
    match create_and_start_instance(&state, &new_name, tpl_id, kind, None, &auth.tenant_id, vec![]).await {
        Ok(inst) => Json(json!({ "ok": true, "instance": inst, "cow": true })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

pub async fn deploy_instance_spec(
    auth: AuthContext,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    if !auth.is_admin_or_above() {
        return err_resp(StatusCode::FORBIDDEN, "需要管理员权限");
    }
    let name = v["name"].as_str().unwrap_or("migrated-app").trim();
    let compose_yaml = v["composeYaml"].as_str().unwrap_or("").trim();
    let env_text = v["envText"].as_str().unwrap_or("");
    if !compose_yaml.is_empty() {
        let stack_dir = stacks_root_dir(&state).join(name);
        if let Err(e) = std::fs::create_dir_all(&stack_dir) {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, format!("创建编排目录失败: {e}"));
        }
        let cpath = stack_dir.join("docker-compose.yml");
        if let Err(e) = std::fs::write(&cpath, compose_yaml) {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, format!("写入 compose 失败: {e}"));
        }
        if !env_text.trim().is_empty() {
            let _ = std::fs::write(stack_dir.join(".env"), env_text);
        }
        let Some(compose_bin) = ensure_standalone_docker_compose(&state).await else {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, "未找到 docker-compose 二进制");
        };
        let proj = format!("cyanbox-{name}");
        let out = Command::new(&compose_bin)
            .args(["-f"])
            .arg(&cpath)
            .args(["-p", &proj, "up", "-d", "--remove-orphans"])
            .output()
            .await;
        return match out {
            Ok(o) if o.status.success() => Json(json!({ "ok": true, "mode": "compose", "name": name })).into_response(),
            Ok(o) => err_resp(StatusCode::BAD_GATEWAY, format!("docker-compose 失败: {}", String::from_utf8_lossy(&o.stderr))),
            Err(e) => err_resp(StatusCode::BAD_GATEWAY, e.to_string()),
        };
    }
    let image = v["image"].as_str().unwrap_or("").trim();
    if image.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "缺少 composeYaml 或 image");
    }
    let ports: Vec<u16> = v["ports"].as_array().map(|a| a.iter().filter_map(|x| x.as_u64().map(|p| p as u16)).collect()).unwrap_or_default();
    let env_map: std::collections::HashMap<String, String> = v["env"].as_object()
        .map(|m| m.iter().filter_map(|(k, val)| val.as_str().map(|s| (k.clone(), s.to_string()))).collect())
        .unwrap_or_default();
    match create_and_start_instance_ext(&state, name, "", Some("container"), Some(image), &auth.tenant_id, ports, env_map, vec![]).await {
        Ok(inst) => Json(json!({ "ok": true, "mode": "instance", "instance": inst })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_GATEWAY, e.to_string()),
    }
}

pub async fn upload_instance_data_volume(
    auth: AuthContext,
    Path(name): Path<String>,
    State(state): State<AppState>,
    body: axum::body::Bytes,
) -> Response {
    if !auth.is_admin_or_above() {
        return err_resp(StatusCode::FORBIDDEN, "需要管理员权限");
    }
    let clean = name.trim().strip_prefix("cyanbox-").unwrap_or(name.trim());
    let inst_dir = state.config.data_dir.join("instances").join(clean);
    if let Err(e) = std::fs::create_dir_all(&inst_dir) {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    let tmp_tar = state.config.data_dir.join("tmp").join(format!("vol-{clean}.tar.gz"));
    let _ = std::fs::create_dir_all(state.config.data_dir.join("tmp"));
    if let Err(e) = tokio::fs::write(&tmp_tar, &body).await {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    let out = Command::new("tar").args(["-xzf"]).arg(&tmp_tar).arg("-C").arg(&inst_dir).output().await;
    let _ = tokio::fs::remove_file(&tmp_tar).await;
    match out {
        Ok(o) if o.status.success() => Json(json!({ "ok": true, "dir": inst_dir.display().to_string() })).into_response(),
        Ok(o) => err_resp(StatusCode::BAD_REQUEST, format!("解压数据卷失败: {}", String::from_utf8_lossy(&o.stderr))),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

pub async fn clone_instance_to_nodes(
    auth: AuthContext,
    Path(name): Path<String>,
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    if !auth.is_super_admin() {
        return err_resp(StatusCode::FORBIDDEN, "仅 SuperAdmin 可跨节点克隆实例");
    }
    let node_ids: Vec<String> = v["nodeIds"]
        .as_array()
        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    if node_ids.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "请至少选择一个目标节点 nodeIds");
    }
    let mode = v["mode"].as_str().unwrap_or("config").to_string();

    let clean = name.trim().strip_prefix("cyanbox-").unwrap_or(name.trim());
    let stack_dir = stacks_root_dir(&state).join(clean);
    let compose_path = stack_dir.join("docker-compose.yml");
    let mut compose_yaml = std::fs::read_to_string(&compose_path).unwrap_or_default();
    let env_text = std::fs::read_to_string(stack_dir.join(".env")).unwrap_or_default();
    let mut spec_image = String::new();
    let mut spec_ports: Vec<u16> = Vec::new();
    let mut spec_env: Value = json!({});
    let mut spec_cmd: Value = json!([]);

    if let Ok(Some(inst)) = get_instance_by_name(&state, &name).await {
        spec_image = inst.image.clone();
        if inst.primary_port > 0 {
            spec_ports.push(inst.primary_port);
        }
        if let Ok(Some((ej, cj))) = sqlx::query_as::<_, (String, String)>(
            "SELECT env_json, command_json FROM instances WHERE id = ?",
        )
        .bind(&inst.id)
        .fetch_optional(&state.db)
        .await
        {
            spec_env = serde_json::from_str(&ej).unwrap_or(json!({}));
            spec_cmd = serde_json::from_str(&cj).unwrap_or(json!([]));
        }
        if compose_yaml.is_empty() {
            let port_line = if inst.primary_port > 0 {
                format!("    ports:\n      - \"{}:{}\"\n", inst.primary_port, inst.primary_port)
            } else {
                String::new()
            };
            compose_yaml = format!(
                "services:\n  {clean}:\n    image: {}\n    container_name: cyanbox-{clean}\n    restart: unless-stopped\n{port_line}",
                inst.image
            );
        }
    } else if compose_yaml.is_empty() {
        return err_resp(StatusCode::NOT_FOUND, "未找到源实例或编排文件");
    }

    let task_id = format!("mig-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    let now = Utc::now().to_rfc3339();
    let init_out = json!({
        "progress": 5,
        "message": format!("准备迁移实例 {clean} (模式: {mode}) 至 {} 个节点", node_ids.len()),
        "logs": [format!("准备迁移实例 {clean} (模式: {mode}) 至 {} 个节点", node_ids.len())],
    });
    let _ = sqlx::query(
        "INSERT INTO agent_runs(id, kind, status, input_json, output_json, created_at, updated_at) VALUES(?, 'node_migrate', 'running', ?, ?, ?, ?)",
    )
    .bind(&task_id)
    .bind(json!({ "instance": clean, "nodeIds": node_ids, "mode": mode }).to_string())
    .bind(init_out.to_string())
    .bind(&now)
    .bind(&now)
    .execute(&state.db)
    .await;

    let st_bg = state.clone();
    let tid_bg = task_id.clone();
    let clean_bg = clean.to_string();
    let yaml_bg = compose_yaml;
    let env_bg = env_text;
    let auth_hdr = auth_hdr_str(&headers).map(str::to_string);
    let nids_bg = node_ids;

    tokio::spawn(async move {
        let mut logs = vec![format!("准备迁移实例 {clean_bg} (模式: {mode}) 至 {} 个节点", nids_bg.len())];
        push_task_log(&st_bg, &tid_bg, "running", 15, &format!("15% 准备编排配置与参数: {clean_bg}"), &mut logs).await;

        let mut data_tar_bytes: Option<Vec<u8>> = None;
        if mode == "with_data" {
            let inst_data = st_bg.config.data_dir.join("instances").join(&clean_bg);
            let tar_p = st_bg.config.data_dir.join("tmp").join(format!("{tid_bg}-data.tar.gz"));
            let _ = std::fs::create_dir_all(st_bg.config.data_dir.join("tmp"));
            if inst_data.is_dir() {
                let _ = Command::new("tar").args(["-czf"]).arg(&tar_p).args(["-C"]).arg(&inst_data).arg(".").output().await;
                if let Ok(b) = tokio::fs::read(&tar_p).await {
                    data_tar_bytes = Some(b);
                }
                let _ = tokio::fs::remove_file(&tar_p).await;
            }
            push_task_log(&st_bg, &tid_bg, "running", 40, "40% 传输 /data 持久化数据卷归档至目标节点", &mut logs).await;
        } else {
            push_task_log(&st_bg, &tid_bg, "running", 40, "40% 传输 Compose 配置与环境参数至目标节点", &mut logs).await;
        }

        let long_http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(600))
            .build()
            .unwrap_or_else(|_| st_bg.http.clone());
        let super_key = std::env::var("CYANBOX_SUPER_ADMIN_KEY").unwrap_or_else(|_| "cyanbox-test-super-2026".to_string());

        let mut ok_count = 0usize;
        let mut fail_msgs = Vec::new();
        for nid in &nids_bg {
            if nid == &st_bg.config.node_id || nid == "local" {
                ok_count += 1;
                continue;
            }
            let Some(ep) = resolve_remote_endpoint(&st_bg, nid).await else {
                fail_msgs.push(format!("{nid}: 节点不在线或无 endpointUrl"));
                continue;
            };
            let ep_base = ep.trim_end_matches('/');
            if let Some(ref bytes) = data_tar_bytes {
                let mut vreq = long_http
                    .post(format!("{ep_base}/api/v1/instances/{}/data-volume", urlencoding::encode(&clean_bg)))
                    .header("X-Super-Key", &super_key)
                    .body(bytes.clone());
                if let Some(ref a) = auth_hdr { vreq = vreq.header(header::AUTHORIZATION, a); }
                if let Ok(r) = vreq.send().await {
                    if !r.status().is_success() {
                        let txt = r.text().await.unwrap_or_default();
                        fail_msgs.push(format!("{nid} data-volume: {txt}"));
                        continue;
                    }
                }
            }
            push_task_log(&st_bg, &tid_bg, "running", 75, &format!("75% 目标节点 {nid} 拉取镜像并启动实例"), &mut logs).await;
            let mut req = long_http
                .post(format!("{ep_base}/api/v1/instances/deploy-spec"))
                .header("X-Super-Key", &super_key)
                .json(&json!({
                    "name": clean_bg,
                    "composeYaml": yaml_bg,
                    "envText": env_bg,
                    "image": spec_image,
                    "ports": spec_ports,
                    "env": spec_env,
                    "command": spec_cmd
                }));
            if let Some(ref a) = auth_hdr { req = req.header(header::AUTHORIZATION, a); }
            match req.send().await {
                Ok(r) if r.status().is_success() => { ok_count += 1; }
                Ok(r) => {
                    let st = r.status().as_u16();
                    let body_txt = r.text().await.unwrap_or_default();
                    fail_msgs.push(format!("{nid}: HTTP {st} {body_txt}"));
                }
                Err(e) => { fail_msgs.push(format!("{nid}: {e}")); }
            }
        }
        if fail_msgs.is_empty() || ok_count > 0 {
            let msg = format!("100% 节点迁移完成 (成功 {ok_count}/{})", nids_bg.len());
            push_task_log(&st_bg, &tid_bg, "completed", 100, &msg, &mut logs).await;
            st_bg.emit_event("ok", "迁移", format!("实例 {clean_bg} 跨节点迁移完成 ({ok_count}/{})", nids_bg.len())).await;
        } else {
            let msg = format!("节点迁移失败: {}", fail_msgs.join("; "));
            push_task_log(&st_bg, &tid_bg, "failed", 100, &msg, &mut logs).await;
            st_bg.emit_event("error", "迁移", msg).await;
        }
    });

    Json(json!({ "ok": true, "taskId": task_id })).into_response()
}

pub async fn list_volumes_handler(_auth: AuthContext, State(state): State<AppState>) -> Json<Value> {
    Json(json!({ "ok": true, "volumes": list_volumes(&state).await }))
}

pub async fn create_volume_handler(
    _auth: AuthContext,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    let name = v["name"].as_str().unwrap_or("vol-data");
    let mount = v["mount"].as_str().unwrap_or("/data");
    let quota_gb = v["quotaGb"].as_i64().unwrap_or(10);
    let inst = v["instanceName"].as_str().unwrap_or("");
    match create_volume(&state, name, mount, quota_gb, inst).await {
        Ok(vol) => Json(json!({ "ok": true, "volume": vol })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

pub async fn delete_volume_handler(
    _auth: AuthContext,
    Query(q): Query<DeleteTokenQuery>,
    State(state): State<AppState>,
) -> Json<Value> {
    let id = q.id.unwrap_or_default();
    let _ = delete_volume(&state, &id).await;
    Json(json!({ "ok": true }))
}

pub async fn list_git_repos(auth: AuthContext, State(state): State<AppState>) -> Response {
    if !auth.is_super_admin() { return err_resp(StatusCode::FORBIDDEN, "需要 SuperAdmin 权限"); }
    match crate::gitci::list(&state).await {
        Ok(value) => Json(value).into_response(),
        Err(e) => err_resp(StatusCode::BAD_GATEWAY, e.to_string()),
    }
}

pub async fn create_or_commit_git_repo(auth: AuthContext, State(state): State<AppState>, Json(value): Json<Value>) -> Response {
    if !auth.is_super_admin() { return err_resp(StatusCode::FORBIDDEN, "需要 SuperAdmin 权限"); }
    match crate::gitci::commit(&state, &value).await {
        Ok(value) => Json(value).into_response(),
        Err(e) => err_resp(StatusCode::BAD_GATEWAY, e.to_string()),
    }
}

pub async fn run_git_repo_action(auth: AuthContext, Path(name): Path<String>, State(state): State<AppState>) -> Response {
    if !auth.is_super_admin() { return err_resp(StatusCode::FORBIDDEN, "需要 SuperAdmin 权限"); }
    match crate::gitci::action(&state, &name).await {
        Ok(value) => Json(value).into_response(),
        Err(e) => err_resp(StatusCode::BAD_GATEWAY, e.to_string()),
    }
}

// ============================================================================
// Komodo Native Orchestration & Soft-Serve / nektos/act CI/CD
// ============================================================================
// Native Single-Binary Deploy, Compose Stacks Center & Railpack Git Deploy
// ============================================================================
fn stacks_root_dir(state: &AppState) -> std::path::PathBuf {
    let home = std::env::var("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| state.config.data_dir.clone());
    home.join(".cyanbox").join("stacks")
}

async fn resolve_github_latest_asset(http: &reqwest::Client, url: &str) -> String {
    if !url.contains("github.com/") || !url.ends_with("/releases/latest") {
        return url.to_string();
    }
    let repo_path = url
        .trim_end_matches("/releases/latest")
        .trim_start_matches("https://github.com/")
        .trim_start_matches("http://github.com/")
        .trim_matches('/');
    let arch_hints: &[&str] = if cfg!(target_os = "windows") {
        &["windows_amd64", "windows-amd64", "win64", "windows_x86_64"]
    } else if cfg!(target_arch = "aarch64") {
        &["linux_arm64", "linux-arm64", "aarch64"]
    } else {
        &["linux_amd64", "linux-amd64", "linux_x86_64", "linux-x86_64", "x86_64-unknown-linux"]
    };
    let os_token = if cfg!(target_os = "windows") { "windows" } else { "linux" };
    let score_asset = |name_low: &str| -> Option<usize> {
        if name_low.ends_with(".sha256")
            || name_low.ends_with(".sha512")
            || name_low.ends_with(".sig")
            || name_low.ends_with(".asc")
            || name_low.ends_with(".sbom")
            || name_low.ends_with(".deb")
            || name_low.ends_with(".rpm")
            || name_low.ends_with(".apk")
        {
            return None;
        }
        if !name_low.contains(os_token) {
            return None;
        }
        for (i, hint) in arch_hints.iter().enumerate() {
            if name_low.contains(hint) {
                return Some(i);
            }
        }
        if cfg!(target_arch = "x86_64") && (name_low.contains("amd64") || name_low.contains("x86_64")) {
            return Some(10);
        }
        if cfg!(target_arch = "aarch64") && (name_low.contains("arm64") || name_low.contains("aarch64")) {
            return Some(10);
        }
        None
    };

    // 1. Follow redirect /releases/latest -> /releases/tag/<tag> and fetch /releases/expanded_assets/<tag>
    if let Ok(resp) = http.get(url).header("User-Agent", "CyanBox/1.0").send().await {
        let final_url = resp.url().to_string();
        if let Some(tag) = final_url.split("/releases/tag/").nth(1).map(|t| t.split(['?', '#']).next().unwrap_or("")).filter(|t| !t.is_empty()) {
            let expanded_url = format!("https://github.com/{repo_path}/releases/expanded_assets/{tag}");
            if let Ok(exp_resp) = http.get(&expanded_url).header("User-Agent", "CyanBox/1.0").send().await {
                if let Ok(html) = exp_resp.text().await {
                    let mut best: Option<(usize, String)> = None;
                    for seg in html.split("href=\"") {
                        if let Some(href) = seg.split('"').next() {
                            if href.contains("/releases/download/") {
                                let fname = href.rsplit('/').next().unwrap_or("").to_ascii_lowercase();
                                if let Some(sc) = score_asset(&fname) {
                                    let full = if href.starts_with("http") {
                                        href.to_string()
                                    } else {
                                        format!("https://github.com{href}")
                                    };
                                    if best.as_ref().map(|(bs, _)| sc < *bs).unwrap_or(true) {
                                        best = Some((sc, full));
                                    }
                                }
                            }
                        }
                    }
                    if let Some((_, found)) = best {
                        return found;
                    }
                }
            }
        }
    }

    // 2. Fallback to GitHub REST API releases/latest
    let api_url = format!("https://api.github.com/repos/{repo_path}/releases/latest");
    if let Ok(resp) = http.get(&api_url).header("User-Agent", "CyanBox/1.0").send().await {
        if let Ok(j) = resp.json::<Value>().await {
            if let Some(assets) = j["assets"].as_array() {
                let mut best: Option<(usize, String)> = None;
                for a in assets {
                    let n = a["name"].as_str().unwrap_or("").to_ascii_lowercase();
                    if let Some(sc) = score_asset(&n) {
                        if let Some(dl) = a["browser_download_url"].as_str() {
                            if best.as_ref().map(|(bs, _)| sc < *bs).unwrap_or(true) {
                                best = Some((sc, dl.to_string()));
                            }
                        }
                    }
                }
                if let Some((_, found)) = best {
                    return found;
                }
            }
        }
    }
    url.to_string()
}

fn find_file_recursive(dir: &std::path::Path, target_name: &str) -> Option<std::path::PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return None;
    };
    let mut subdirs = Vec::new();
    for e in entries.flatten() {
        let p = e.path();
        if p.is_file() {
            if let Some(fname) = p.file_name().and_then(|s| s.to_str()) {
                if fname == target_name {
                    return Some(p);
                }
            }
        } else if p.is_dir() {
            subdirs.push(p);
        }
    }
    for sub in subdirs {
        if let Some(found) = find_file_recursive(&sub, target_name) {
            return Some(found);
        }
    }
    None
}

async fn deploy_native_binary_task(
    state: AppState,
    task_id: String,
    inst_id: String,
    name: String,
    app_dir: std::path::PathBuf,
    inst_dir: std::path::PathBuf,
    download_url: String,
    start_cmd: String,
    port: u16,
) {
    let mut logs = vec![format!("目标目录: {}", app_dir.display())];
    let cmd_str = if start_cmd.is_empty() {
        format!("./{name} --port {port}")
    } else {
        start_cmd
            .replace("${PORT}", &port.to_string())
            .replace("$PORT", &port.to_string())
            .replace("${DATA_DIR}", &app_dir.to_string_lossy())
    };
    let first_tok = cmd_str.split_whitespace().next().unwrap_or(&name);
    let bin_name = std::path::Path::new(first_tok)
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(&name)
        .to_string();

    if !download_url.is_empty() {
        let resolved_url = resolve_github_latest_asset(&state.http, &download_url).await;
        push_task_log(&state, &task_id, "running", 20, &format!("正在下载单二进制: {resolved_url}"), &mut logs).await;
        match state.http.get(&resolved_url).header("User-Agent", "CyanBox/1.0").send().await {
            Ok(resp) if resp.status().is_success() => {
                let fname = resolved_url.split('/').last().unwrap_or("app.bin").split('?').next().unwrap_or("app.bin");
                let dl_path = app_dir.join(fname);
                match resp.bytes().await {
                    Ok(bytes) => {
                        if let Err(e) = std::fs::write(&dl_path, &bytes) {
                            push_task_log(&state, &task_id, "failed", 100, &format!("写入二进制失败: {e}"), &mut logs).await;
                            return;
                        }
                        push_task_log(&state, &task_id, "running", 50, &format!("已下载 {} bytes -> {}", bytes.len(), dl_path.display()), &mut logs).await;
                        let lower = fname.to_ascii_lowercase();
                        if lower.ends_with(".zip") {
                            let u_out = Command::new("unzip").args(["-o"]).arg(&dl_path).arg("-d").arg(&app_dir).output().await;
                            if !matches!(u_out, Ok(ref o) if o.status.success()) {
                                if let Ok(f) = std::fs::File::open(&dl_path) {
                                    if let Ok(mut archive) = zip::ZipArchive::new(f) {
                                        let _ = archive.extract(&app_dir);
                                    }
                                }
                            }
                            let _ = std::fs::remove_file(&dl_path);
                        } else if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
                            let t_out = Command::new("tar").args(["-xzf"]).arg(&dl_path).arg("-C").arg(&app_dir).output().await;
                            if !matches!(t_out, Ok(ref o) if o.status.success()) {
                                push_task_log(&state, &task_id, "failed", 100, "解压 tar.gz 失败", &mut logs).await;
                                return;
                            }
                            let _ = std::fs::remove_file(&dl_path);
                        } else if dl_path != app_dir.join(&bin_name) {
                            let _ = std::fs::copy(&dl_path, app_dir.join(&bin_name));
                        }

                        // Recursively locate extracted executable matching bin_name and place at <app_dir>/<bin_name>
                        let target_bin = app_dir.join(&bin_name);
                        if !target_bin.is_file() {
                            if let Some(found) = find_file_recursive(&app_dir, &bin_name) {
                                if found != target_bin {
                                    let _ = std::fs::copy(&found, &target_bin);
                                    push_task_log(&state, &task_id, "running", 65, &format!("已定位可执行文件 {} -> {}", found.display(), target_bin.display()), &mut logs).await;
                                }
                            }
                        }

                        #[cfg(unix)]
                        {
                            use std::os::unix::fs::PermissionsExt;
                            if target_bin.is_file() {
                                let _ = std::fs::set_permissions(&target_bin, std::fs::Permissions::from_mode(0o755));
                            }
                            if let Ok(entries) = std::fs::read_dir(&app_dir) {
                                for e in entries.flatten() {
                                    let p = e.path();
                                    if p.is_file() {
                                        let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755));
                                    }
                                }
                            }
                        }
                    }
                    Err(e) => {
                        push_task_log(&state, &task_id, "failed", 100, &format!("读取下载流失败: {e}"), &mut logs).await;
                        return;
                    }
                }
            }
            Ok(resp) => {
                push_task_log(&state, &task_id, "failed", 100, &format!("下载失败 HTTP {}", resp.status()), &mut logs).await;
                return;
            }
            Err(e) => {
                push_task_log(&state, &task_id, "failed", 100, &format!("请求下载失败: {e}"), &mut logs).await;
                return;
            }
        }
    }
    push_task_log(&state, &task_id, "running", 75, &format!("启动进程: {cmd_str}"), &mut logs).await;

    let log_file = app_dir.join("app.log");
    let _ = std::fs::create_dir_all(&inst_dir);
    let stdout_file = std::fs::OpenOptions::new().create(true).write(true).truncate(true).open(&log_file);
    let stderr_file = std::fs::OpenOptions::new().create(true).append(true).open(&log_file);

    let mut cmd = if cfg!(target_os = "windows") {
        let mut c = Command::new("cmd");
        c.args(["/C", &cmd_str]);
        c
    } else {
        let mut c = Command::new("sh");
        c.args(["-c", &cmd_str]);
        c
    };
    cmd.current_dir(&app_dir)
        .env("PORT", port.to_string())
        .env("APP_PORT", port.to_string())
        .env("LIBREDESK_SERVER_ADDRESS", format!("0.0.0.0:{port}"))
        .stdin(Stdio::null());
    if let Ok(f) = stdout_file {
        cmd.stdout(Stdio::from(f));
    }
    if let Ok(f) = stderr_file {
        cmd.stderr(Stdio::from(f));
    }

    match cmd.spawn() {
        Ok(mut child) => {
            let pid = child.id().unwrap_or(0);
            state.child_pids.write().await.insert(format!("bin-{name}"), pid);
            let _ = sqlx::query("UPDATE instances SET status = 'running', runtime_ref = ?, command_json = ? WHERE name = ?")
                .bind(pid.to_string())
                .bind(serde_json::to_string(&vec![cmd_str.clone()]).unwrap_or_else(|_| "[]".into()))
                .bind(&name)
                .execute(&state.db)
                .await;
            let _ = sqlx::query(
                "INSERT INTO port_bindings(id, instance_id, container_port, host_port, proto, loopback, source, label) VALUES(?, ?, ?, ?, 'http', ?, 'native-binary', 'Web 服务') ON CONFLICT(instance_id, container_port, proto) DO UPDATE SET host_port = excluded.host_port, loopback = excluded.loopback",
            )
            .bind(format!("pb-{inst_id}-{port}"))
            .bind(&inst_id)
            .bind(port as i64)
            .bind(port as i64)
            .bind(format!("127.0.0.1:{port}"))
            .execute(&state.db)
            .await;

            tokio::time::sleep(std::time::Duration::from_millis(800)).await;
            let exited = matches!(child.try_wait(), Ok(Some(_)));
            if exited {
                let tail = std::fs::read_to_string(&log_file).unwrap_or_default();
                let _ = sqlx::query("UPDATE instances SET status = 'stopped' WHERE name = ?")
                    .bind(&name)
                    .execute(&state.db)
                    .await;
                push_task_log(&state, &task_id, "failed", 100, &format!("进程启动后立即退出:\n{tail}"), &mut logs).await;
                return;
            }
            tokio::spawn(async move {
                let _ = child.wait().await;
            });
            push_task_log(&state, &task_id, "completed", 100, &format!("单二进制应用 {name} 已在端口 {port} 启动 (PID={pid})"), &mut logs).await;
            state.emit_event("ok", "应用", format!("单二进制应用 {name} 已上线 (127.0.0.1:{port})")).await;
        }
        Err(e) => {
            push_task_log(&state, &task_id, "failed", 100, &format!("启动进程失败: {e}"), &mut logs).await;
        }
    }
}

pub async fn list_compose_stacks(_auth: AuthContext, State(state): State<AppState>) -> Response {
    let root = stacks_root_dir(&state);
    let _ = std::fs::create_dir_all(&root);
    let mut stacks = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&root) {
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let compose_path = p.join("docker-compose.yml");
            if !compose_path.is_file() {
                continue;
            }
            let compose_yaml = std::fs::read_to_string(&compose_path).unwrap_or_default();
            let env_text = std::fs::read_to_string(p.join(".env")).unwrap_or_default();
            let proj = if name.starts_with("cyanbox-") { name.clone() } else { format!("cyanbox-{name}") };
            let ps_out = Command::new("docker")
                .args(["ps", "--filter", &format!("label=com.docker.compose.project={proj}"), "--format", "{{.Names}} ({{.Status}})"])
                .output()
                .await
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_default();
            let status = if ps_out.is_empty() { "stopped" } else { "running" };
            stacks.push(json!({
                "name": name,
                "project": proj,
                "path": compose_path.to_string_lossy(),
                "status": status,
                "containers": ps_out,
                "composeYaml": compose_yaml,
                "envText": env_text,
            }));
        }
    }
    Json(json!({ "ok": true, "stacks": stacks })).into_response()
}

pub async fn get_compose_stack(
    _auth: AuthContext,
    Path(name): Path<String>,
    State(state): State<AppState>,
) -> Response {
    let clean = name.trim().strip_prefix("cyanbox-").unwrap_or(name.trim());
    let dir = stacks_root_dir(&state).join(clean);
    let compose_path = dir.join("docker-compose.yml");
    if !compose_path.is_file() {
        return err_resp(StatusCode::NOT_FOUND, "未找到该 Compose Stack");
    }
    let compose_yaml = std::fs::read_to_string(&compose_path).unwrap_or_default();
    let env_text = std::fs::read_to_string(dir.join(".env")).unwrap_or_default();
    Json(json!({
        "ok": true,
        "name": clean,
        "path": compose_path.to_string_lossy(),
        "composeYaml": compose_yaml,
        "envText": env_text,
    }))
    .into_response()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeployComposeStackReq {
    pub name: Option<String>,
    #[serde(alias = "compose", alias = "composeYaml", alias = "compose_yaml", alias = "yaml", alias = "fileContents")]
    pub compose: Option<String>,
    #[serde(alias = "envText", alias = "env")]
    pub env_text: Option<String>,
}

pub async fn deploy_compose_stack_named(
    auth: AuthContext,
    Path(name): Path<String>,
    State(state): State<AppState>,
    Json(mut req): Json<DeployComposeStackReq>,
) -> Response {
    req.name = Some(name);
    deploy_compose_stack(auth, State(state), Json(req)).await
}

pub async fn deploy_compose_stack(
    _auth: AuthContext,
    State(state): State<AppState>,
    Json(req): Json<DeployComposeStackReq>,
) -> Response {
    let raw_name = req.name.as_deref().unwrap_or("").trim();
    if raw_name.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "缺少编排名称 name");
    }
    let clean_name = raw_name.strip_prefix("cyanbox-").unwrap_or(raw_name).to_string();
    let dir = stacks_root_dir(&state).join(&clean_name);
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, format!("创建编排目录失败: {e}"));
    }
    let compose_path = dir.join("docker-compose.yml");
    let env_path = dir.join(".env");

    if let Some(yaml) = req.compose.as_deref() {
        if let Err(e) = std::fs::write(&compose_path, yaml) {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, format!("写入 docker-compose.yml 失败: {e}"));
        }
    }
    if let Some(env_text) = req.env_text.as_deref() {
        let _ = std::fs::write(&env_path, env_text);
    }
    if !compose_path.is_file() {
        return err_resp(StatusCode::BAD_REQUEST, "缺少 docker-compose.yml 内容");
    }

    let yaml_content = std::fs::read_to_string(&compose_path).unwrap_or_default();
    let proj_name = format!("cyanbox-{clean_name}");
    let task_id = format!("stack-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    let now = Utc::now().to_rfc3339();
    let init_out = json!({ "progress": 5, "message": format!("正在部署编排 {clean_name}..."), "logs": [format!("已保存 {}", compose_path.display())] });
    let _ = sqlx::query(
        "INSERT INTO agent_runs(id, kind, status, input_json, output_json, created_at, updated_at) VALUES(?, 'compose_deploy', 'running', ?, ?, ?, ?)",
    )
    .bind(&task_id)
    .bind(json!({ "name": clean_name, "project": proj_name }).to_string())
    .bind(init_out.to_string())
    .bind(&now)
    .bind(&now)
    .execute(&state.db)
    .await;

    let st_bg = state.clone();
    let tid_bg = task_id.clone();
    let proj_bg = proj_name.clone();
    let name_bg = clean_name.clone();
    tokio::spawn(async move {
        use tokio::io::{AsyncBufReadExt, BufReader};
        let mut logs = vec![format!("已保存 {}", compose_path.display())];
        let created_nets = ensure_compose_external_networks(&yaml_content).await;
        for net in created_nets {
            push_task_log(&st_bg, &tid_bg, "running", 15, &format!("已自动创建 external 网络: {net}"), &mut logs).await;
        }
        let Some(compose_bin) = ensure_standalone_docker_compose(&st_bg).await else {
            push_task_log(&st_bg, &tid_bg, "failed", 100, "未找到 docker-compose 二进制", &mut logs).await;
            return;
        };
        let mut cmd = Command::new(&compose_bin);
        cmd.args(["-f"])
            .arg(&compose_path)
            .args(["-p", &proj_bg, "up", "-d", "--force-recreate", "--remove-orphans"])
            .current_dir(&dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                push_task_log(&st_bg, &tid_bg, "failed", 100, &format!("启动 docker-compose 失败: {e}"), &mut logs).await;
                return;
            }
        };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        if let Some(out) = child.stdout.take() {
            let tx1 = tx.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(out).lines();
                while let Ok(Some(l)) = lines.next_line().await {
                    let _ = tx1.send(l);
                }
            });
        }
        if let Some(err) = child.stderr.take() {
            let tx2 = tx.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(err).lines();
                while let Ok(Some(l)) = lines.next_line().await {
                    let _ = tx2.send(l);
                }
            });
        }
        drop(tx);
        let mut pct = 30u8;
        while let Some(line) = rx.recv().await {
            pct = (pct + 4).min(90);
            push_task_log(&st_bg, &tid_bg, "running", pct, &line, &mut logs).await;
        }
        let status = child.wait().await;
        if !matches!(status, Ok(s) if s.success()) {
            push_task_log(&st_bg, &tid_bg, "failed", 100, "docker-compose up 退出失败", &mut logs).await;
            return;
        }
        let ps_out = Command::new("docker")
            .args(["ps", "--filter", &format!("label=com.docker.compose.project={proj_bg}"), "--format", "{{.Names}} ({{.Status}})"])
            .output()
            .await
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default();
        if ps_out.is_empty() {
            push_task_log(&st_bg, &tid_bg, "failed", 100, "docker ps 未检测到任何 Up 容器", &mut logs).await;
            return;
        }
        crate::gitci::sync_managed_docker_instances(&st_bg).await;
        push_task_log(&st_bg, &tid_bg, "completed", 100, &format!("编排 {name_bg} 部署成功: {ps_out}"), &mut logs).await;
        st_bg.emit_event("ok", "编排", format!("Compose Stack {name_bg} 已就绪")).await;
    });

    Json(json!({ "ok": true, "taskId": task_id, "name": clean_name })).into_response()
}

pub async fn delete_compose_stack(
    _auth: AuthContext,
    Path(name): Path<String>,
    State(state): State<AppState>,
) -> Response {
    let clean = name.trim().strip_prefix("cyanbox-").unwrap_or(name.trim());
    let dir = stacks_root_dir(&state).join(clean);
    let compose_path = dir.join("docker-compose.yml");
    let proj = format!("cyanbox-{clean}");
    if compose_path.is_file() {
        if let Some(compose_bin) = ensure_standalone_docker_compose(&state).await {
            let _ = Command::new(&compose_bin)
                .args(["-f"])
                .arg(&compose_path)
                .args(["-p", &proj, "down", "--remove-orphans"])
                .output()
                .await;
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    Json(json!({ "ok": true, "deleted": clean })).into_response()
}

pub async fn railpack_git_deploy(
    auth: AuthContext,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    let repo_url = v["repoUrl"].as_str().or_else(|| v["url"].as_str()).unwrap_or("").trim().to_string();
    if repo_url.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "缺少 Git 仓库地址 repoUrl");
    }
    let raw_name = v["name"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            repo_url
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or("app")
                .trim_end_matches(".git")
                .to_ascii_lowercase()
        });
    let clean_name: String = raw_name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '-' })
        .collect();
    let branch = v["branch"].as_str().unwrap_or("").trim().to_string();
    let port = v["port"].as_u64().unwrap_or(3000) as u16;

    let home_dir = std::env::var("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| state.config.data_dir.clone());
    let build_dir = home_dir.join(".cyanbox").join("builds").join(&clean_name);
    let _ = std::fs::remove_dir_all(&build_dir);
    let _ = std::fs::create_dir_all(&build_dir);

    let task_id = format!("railpack-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    let now = Utc::now().to_rfc3339();
    let init_out = json!({ "progress": 5, "message": format!("开始克隆 {repo_url}..."), "logs": [format!("开始克隆 {repo_url}...")] });
    let _ = sqlx::query(
        "INSERT INTO agent_runs(id, kind, status, input_json, output_json, created_at, updated_at) VALUES(?, 'railpack_deploy', 'running', ?, ?, ?, ?)",
    )
    .bind(&task_id)
    .bind(json!({ "repoUrl": repo_url, "name": clean_name, "port": port }).to_string())
    .bind(init_out.to_string())
    .bind(&now)
    .bind(&now)
    .execute(&state.db)
    .await;

    let st_bg = state.clone();
    let tid_bg = task_id.clone();
    let tenant_bg = auth.tenant_id.clone();
    let cname_bg = clean_name.clone();
    tokio::spawn(async move {
        use tokio::io::{AsyncBufReadExt, BufReader};
        let mut logs = vec![format!("开始克隆 {repo_url}...")];

        let mut git_args = vec!["clone", "--depth", "1"];
        if !branch.is_empty() {
            git_args.push("-b");
            git_args.push(&branch);
        }
        git_args.push(&repo_url);
        let bdir_str = build_dir.to_string_lossy().to_string();
        git_args.push(&bdir_str);

        let git_out = crate::logging::run_logged_command("git", None, &git_args, &[], None).await;
        if !matches!(git_out, Ok(ref o) if o.status.success()) {
            let err_msg = git_out.map(|o| String::from_utf8_lossy(&o.stderr).to_string()).unwrap_or_else(|e| e.to_string());
            push_task_log(&st_bg, &tid_bg, "failed", 100, &format!("git clone 失败: {err_msg}"), &mut logs).await;
            return;
        }
        push_task_log(&st_bg, &tid_bg, "running", 25, "仓库克隆完成，执行 railpack prepare...", &mut logs).await;

        let railpack_bin = [
            std::path::PathBuf::from("./bin/railpack"),
            std::path::PathBuf::from("target/release/bin/railpack"),
            std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("bin/railpack"))).unwrap_or_default(),
        ]
        .into_iter()
        .find(|p| p.is_file())
        .or_else(|| crate::supervisor::resolve_sidecar_binary("railpack").map(|(p, _)| p))
        .and_then(|p| std::fs::canonicalize(&p).ok().or(Some(p)));
        let plan_out = build_dir.join("railpack-plan.json");
        let plan_out_str = plan_out.to_string_lossy().to_string();
        let rp_out = crate::logging::run_logged_command(
            "railpack",
            railpack_bin.as_deref(),
            &["prepare", &bdir_str, "--plan-out", &plan_out_str],
            &[],
            Some(&build_dir),
        )
        .await;
        if !matches!(rp_out, Ok(ref o) if o.status.success()) {
            let err_msg = rp_out.map(|o| String::from_utf8_lossy(&o.stderr).to_string()).unwrap_or_else(|e| e.to_string());
            push_task_log(&st_bg, &tid_bg, "failed", 100, &format!("railpack prepare 失败: {err_msg}"), &mut logs).await;
            return;
        }
        push_task_log(&st_bg, &tid_bg, "running", 45, "railpack-plan.json 生成成功，启动 docker buildx build...", &mut logs).await;

        let bx_ok = Command::new("docker")
            .args(["buildx", "inspect", "cyanbox-builder"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await
            .map(|s| s.success())
            .unwrap_or(false);
        if !bx_ok {
            let _ = Command::new("docker")
                .args(["buildx", "create", "--name", "cyanbox-builder", "--driver", "docker-container", "--use"])
                .output()
                .await;
        }
        let image_tag = format!("cyanbox-railpack/{cname_bg}:latest");
        let mut cmd = Command::new("docker");
        cmd.args([
            "buildx",
            "build",
            "--builder",
            "cyanbox-builder",
            "--build-arg",
            "BUILDKIT_SYNTAX=ghcr.io/railwayapp/railpack-frontend",
            "-f",
            "railpack-plan.json",
            "-t",
            &image_tag,
            "--load",
            ".",
        ])
        .current_dir(&build_dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                push_task_log(&st_bg, &tid_bg, "failed", 100, &format!("启动 docker buildx 失败: {e}"), &mut logs).await;
                return;
            }
        };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        if let Some(out) = child.stdout.take() {
            let tx1 = tx.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(out).lines();
                while let Ok(Some(l)) = lines.next_line().await {
                    let _ = tx1.send(l);
                }
            });
        }
        if let Some(err) = child.stderr.take() {
            let tx2 = tx.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(err).lines();
                while let Ok(Some(l)) = lines.next_line().await {
                    let _ = tx2.send(l);
                }
            });
        }
        drop(tx);
        let mut pct = 50u8;
        while let Some(line) = rx.recv().await {
            pct = (pct + 2).min(88);
            push_task_log(&st_bg, &tid_bg, "running", pct, &line, &mut logs).await;
        }
        let status = child.wait().await;
        if !matches!(status, Ok(s) if s.success()) {
            push_task_log(&st_bg, &tid_bg, "failed", 100, "docker buildx build 失败", &mut logs).await;
            return;
        }
        push_task_log(&st_bg, &tid_bg, "running", 92, &format!("镜像构建成功 ({image_tag})，正在启动实例..."), &mut logs).await;

        let env_map = std::collections::HashMap::from([("PORT".to_string(), port.to_string())]);
        match create_and_start_instance_ext(
            &st_bg,
            &cname_bg,
            "",
            Some("container"),
            Some(&image_tag),
            &tenant_bg,
            vec![port],
            env_map,
            vec![],
        )
        .await
        {
            Ok(inst) => {
                push_task_log(&st_bg, &tid_bg, "completed", 100, &format!("Railpack 部署成功: 实例 {} 已就绪 (端口 {})", inst.name, port), &mut logs).await;
                st_bg.emit_event("ok", "Railpack", format!("Git 源码应用 {} 构建并上线成功", inst.name)).await;
            }
            Err(e) => {
                push_task_log(&st_bg, &tid_bg, "failed", 100, &format!("启动构建实例失败: {e}"), &mut logs).await;
            }
        }
    });

    Json(json!({ "ok": true, "taskId": task_id, "name": clean_name })).into_response()
}

// ============================================================================
// Workers, Databases, Processes, ClamAV, Backups, Webhooks, Notifications, Agents
// ============================================================================
pub async fn list_runtimes(_auth: AuthContext, State(state): State<AppState>) -> Json<Value> {
    let items = json!([
        { "id": "php", "name": "PHP", "versions": ["8.3", "8.2"], "image": "php:8.3-fpm-alpine", "extensions": ["pdo_mysql", "redis", "gd", "opcache"] },
        { "id": "java", "name": "Java", "versions": ["21", "17"], "image": "eclipse-temurin:21-jdk-alpine", "extensions": ["maven", "gradle", "spring-boot"] },
        { "id": "node", "name": "Node.js", "versions": ["22", "20"], "image": "cyanbox/node:13", "extensions": ["pnpm", "pm2", "typescript"] },
        { "id": "go", "name": "Go", "versions": ["1.24", "1.23"], "image": "cyanbox/dev-go:13", "extensions": ["golangci-lint", "air", "delve"] },
        { "id": "python", "name": "Python", "versions": ["3.13", "3.12"], "image": "cyanbox/dev-python:13", "extensions": ["uv", "poetry", "uvicorn"] },
        { "id": "dotnet", "name": ".NET", "versions": ["9.0", "8.0"], "image": "mcr.microsoft.com/dotnet/sdk:8.0", "extensions": ["efcore", "aspire"] }
    ]);
    let rows: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT id, name, image, status FROM instances WHERE template_id LIKE 'rt-%' OR template_id IN ('node','python','go','php','java','dotnet') ORDER BY created_at DESC",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    let created: Vec<Value> = rows.into_iter().map(|r| json!({ "id": r.0, "name": r.1, "image": r.2, "status": r.3 })).collect();
    Json(json!({ "ok": true, "runtimes": items, "instances": created }))
}

pub async fn create_runtime(
    auth: AuthContext,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    let lang = v["lang"].as_str().unwrap_or("node").to_ascii_lowercase();
    let name = v["name"].as_str().unwrap_or("rt-app").to_string();
    let image = v["image"].as_str().unwrap_or(match lang.as_str() {
        "php" => "php:8.3-fpm-alpine",
        "java" => "eclipse-temurin:21-jdk-alpine",
        "go" => "cyanbox/dev-go:13",
        "python" => "cyanbox/dev-python:13",
        "dotnet" => "mcr.microsoft.com/dotnet/sdk:8.0",
        _ => "cyanbox/node:13",
    });
    let tpl_id = format!("rt-{lang}");
    match create_and_start_instance(&state, &name, &tpl_id, Some("container"), Some(image), &auth.tenant_id, vec![8080]).await {
        Ok(dto) => Json(json!({ "ok": true, "instance": dto })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_GATEWAY, e.to_string()),
    }
}

pub async fn clean_runtime_cache(_auth: AuthContext, State(state): State<AppState>) -> Json<Value> {
    let cache_dir = state.config.data_dir.join("cache");
    let _ = tokio::fs::remove_dir_all(&cache_dir).await;
    let _ = tokio::fs::create_dir_all(&cache_dir).await;
    let out = tokio::process::Command::new("docker")
        .args(["builder", "prune", "-f"])
        .output()
        .await;
    let msg = out
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|_| "已清理本地构建缓存目录".to_string());
    Json(json!({ "ok": true, "message": if msg.is_empty() { "构建缓存已清理".to_string() } else { msg } }))
}

pub async fn invoke_worker(
    _auth: AuthContext,
    Path(name): Path<String>,
    State(state): State<AppState>,
) -> Response {
    let row: Option<(i64,)> = sqlx::query_as(
        "SELECT port FROM edge_workers WHERE name = ? OR id = ?",
    )
    .bind(&name)
    .bind(&name)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();
    let Some((port,)) = row else {
        return err_resp(StatusCode::NOT_FOUND, "未找到边缘函数或静态页面");
    };
    if let Ok(resp) = state.http.get(format!("http://127.0.0.1:{port}/")).send().await {
        let status = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::OK);
        let body = resp.text().await.unwrap_or_default();
        return (status, body).into_response();
    }
    err_resp(StatusCode::BAD_GATEWAY, "workerd 实例未响应")
}

pub async fn list_workers(_auth: AuthContext, State(state): State<AppState>) -> Json<Value> {
    let rows: Vec<(String, String, String, String, String, String, String, i64, String)> = sqlx::query_as(
        "SELECT id, name, route, kv, do_bind, code, status, port, created_at FROM edge_workers ORDER BY created_at DESC",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    let workers: Vec<Value> = rows
        .into_iter()
        .map(|r| json!({
            "id": r.0, "name": r.1, "route": r.2, "kv": r.3, "doBind": r.4,
            "code": r.5, "status": r.6, "port": r.7, "createdAt": r.8
        }))
        .collect();
    Json(json!({ "ok": true, "workers": workers }))
}

pub async fn create_worker(
    _auth: AuthContext,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    let name = v["name"].as_str().unwrap_or("edge-fn");
    let route = v["route"].as_str().unwrap_or("edge.bobocloud.net/*");
    let kv = v["kv"].as_str().unwrap_or("KV_DEFAULT");
    let do_bind = v["doBind"].as_str().unwrap_or("");
    let code = v["code"]
        .as_str()
        .unwrap_or("export default { fetch(req) { return new Response('CyanBox workerd OK'); } };");
    match deploy_workerd_worker(&state, name, route, kv, do_bind, code).await {
        Ok(res) => Json(res).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

pub async fn delete_worker_by_path(
    auth: AuthContext,
    Path(name): Path<String>,
    State(state): State<AppState>,
) -> Json<Value> {
    delete_worker_inner(&auth, &name, &state).await
}

pub async fn delete_worker(
    auth: AuthContext,
    Query(q): Query<DeleteTokenQuery>,
    State(state): State<AppState>,
) -> Json<Value> {
    let id = q.id.unwrap_or_default();
    delete_worker_inner(&auth, &id, &state).await
}

async fn delete_worker_inner(_auth: &AuthContext, id: &str, state: &AppState) -> Json<Value> {
    let row: Option<(String,)> = sqlx::query_as("SELECT name FROM edge_workers WHERE id = ? OR name = ?")
        .bind(id)
        .bind(id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten();
    if let Some((wname,)) = row {
        if let Some(pid) = state.child_pids.write().await.remove(&format!("workerd-{wname}")) {
            let _ = std::process::Command::new("kill")
                .args(["-9", &pid.to_string()])
                .status();
        }
        let _ = std::process::Command::new("pkill")
            .args(["-9", "-f", &format!("workers/{wname}/workerd.capnp")])
            .status();
        let _ = std::fs::remove_dir_all(state.config.data_dir.join("workers").join(&wname));
    }
    let _ = sqlx::query("DELETE FROM edge_workers WHERE id = ? OR name = ?")
        .bind(&id)
        .bind(&id)
        .execute(&state.db)
        .await;
    Json(json!({ "ok": true }))
}

pub async fn list_git_ssh_keys(
    auth: AuthContext,
    State(state): State<AppState>,
) -> Response {
    if !auth.is_admin_or_above() {
        return err_resp(StatusCode::FORBIDDEN, "需要管理员权限");
    }
    match crate::gitci::list_ssh_keys(&state).await {
        Ok(keys) => Json(json!({
            "ok": true,
            "sshPort": state.config.soft_serve_ssh_port,
            "keys": keys,
        }))
        .into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

pub async fn add_git_ssh_key(
    auth: AuthContext,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    if !auth.is_admin_or_above() {
        return err_resp(StatusCode::FORBIDDEN, "需要管理员权限");
    }
    let pubkey = v["publicKey"]
        .as_str()
        .or_else(|| v["public_key"].as_str())
        .or_else(|| v["key"].as_str())
        .unwrap_or("")
        .trim();
    if pubkey.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "请提供 SSH 公钥 (publicKey)");
    }
    match crate::gitci::add_ssh_key(&state, pubkey).await {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

pub async fn delete_git_repo(
    auth: AuthContext,
    Path(name): Path<String>,
    State(state): State<AppState>,
) -> Response {
    if !auth.is_admin_or_above() {
        return err_resp(StatusCode::FORBIDDEN, "需要管理员权限");
    }
    match crate::gitci::delete_repo(&state, &name).await {
        Ok(()) => {
            state.emit_event("warn", "Git", format!("已删除私有仓库 {name}")).await;
            Json(json!({ "ok": true })).into_response()
        }
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

pub async fn delete_git_ssh_key(
    auth: AuthContext,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    if !auth.is_admin_or_above() {
        return err_resp(StatusCode::FORBIDDEN, "需要管理员权限");
    }
    let pubkey = v["publicKey"]
        .as_str()
        .or_else(|| v["public_key"].as_str())
        .or_else(|| v["key"].as_str())
        .unwrap_or("")
        .trim();
    if pubkey.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "请提供要移除的 SSH 公钥");
    }
    match crate::gitci::remove_ssh_key(&state, pubkey).await {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn ensure_pages_table(state: &AppState) {
    let _ = sqlx::query(
        "CREATE TABLE IF NOT EXISTS pages (
            id TEXT PRIMARY KEY,
            name TEXT UNIQUE NOT NULL,
            title TEXT NOT NULL,
            html TEXT NOT NULL,
            css TEXT NOT NULL,
            js TEXT NOT NULL,
            updated_at TEXT NOT NULL
        )",
    )
    .execute(&state.db)
    .await;
}

pub async fn list_pages(_auth: AuthContext, State(state): State<AppState>) -> Json<Value> {
    ensure_pages_table(&state).await;
    let rows: Vec<(String, String, String, String, String, String, String)> = sqlx::query_as(
        "SELECT id, name, title, html, css, js, updated_at FROM pages ORDER BY updated_at DESC",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    let pages: Vec<Value> = rows
        .into_iter()
        .map(|(id, name, title, html, css, js, updated_at)| {
            json!({
                "id": id,
                "name": name,
                "title": title,
                "html": html,
                "css": css,
                "js": js,
                "previewUrl": format!("/_pages/{name}"),
                "updatedAt": updated_at,
            })
        })
        .collect();
    Json(json!({ "ok": true, "pages": pages }))
}

pub async fn create_page(
    _auth: AuthContext,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    ensure_pages_table(&state).await;
    let raw_name = v["name"].as_str().unwrap_or("").trim();
    let name: String = raw_name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect();
    if name.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "页面名称不能为空");
    }
    let title = v["title"].as_str().unwrap_or(&name).to_string();
    let html = v["html"]
        .as_str()
        .unwrap_or("<h1>Hello CyanBox Pages</h1>\n<p>已就绪，可直接编辑 HTML / CSS / JS 并实时预览。</p>")
        .to_string();
    let css = v["css"]
        .as_str()
        .unwrap_or("body { font-family: system-ui, sans-serif; padding: 2rem; background: #0b0f14; color: #e2e8f0; }")
        .to_string();
    let js = v["js"].as_str().unwrap_or("console.log('CyanBox Page loaded');").to_string();
    let id = format!("page-{name}");
    let now = Utc::now().to_rfc3339();
    let _ = sqlx::query(
        "INSERT INTO pages(id, name, title, html, css, js, updated_at) VALUES(?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(name) DO UPDATE SET title=excluded.title, html=excluded.html, css=excluded.css, js=excluded.js, updated_at=excluded.updated_at",
    )
    .bind(&id)
    .bind(&name)
    .bind(&title)
    .bind(&html)
    .bind(&css)
    .bind(&js)
    .bind(&now)
    .execute(&state.db)
    .await;
    Json(json!({ "ok": true, "page": { "id": id, "name": name, "title": title, "previewUrl": format!("/_pages/{name}") } })).into_response()
}

pub async fn update_page(
    _auth: AuthContext,
    Path(name): Path<String>,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    ensure_pages_table(&state).await;
    let now = Utc::now().to_rfc3339();
    let title = v["title"].as_str().unwrap_or(&name);
    let html = v["html"].as_str().unwrap_or("");
    let css = v["css"].as_str().unwrap_or("");
    let js = v["js"].as_str().unwrap_or("");
    let res = sqlx::query("UPDATE pages SET title = ?, html = ?, css = ?, js = ?, updated_at = ? WHERE name = ? OR id = ?")
        .bind(title)
        .bind(html)
        .bind(css)
        .bind(js)
        .bind(&now)
        .bind(&name)
        .bind(&name)
        .execute(&state.db)
        .await;
    match res {
        Ok(r) if r.rows_affected() > 0 => Json(json!({ "ok": true })).into_response(),
        _ => err_resp(StatusCode::NOT_FOUND, "页面不存在"),
    }
}

pub async fn delete_page(
    _auth: AuthContext,
    Path(name): Path<String>,
    State(state): State<AppState>,
) -> Json<Value> {
    ensure_pages_table(&state).await;
    let _ = sqlx::query("DELETE FROM pages WHERE name = ? OR id = ?")
        .bind(&name)
        .bind(&name)
        .execute(&state.db)
        .await;
    Json(json!({ "ok": true }))
}

pub async fn serve_page(
    Path(name): Path<String>,
    State(state): State<AppState>,
) -> Response {
    ensure_pages_table(&state).await;
    let row: Option<(String, String, String, String)> = sqlx::query_as(
        "SELECT title, html, css, js FROM pages WHERE name = ? OR id = ?",
    )
    .bind(&name)
    .bind(&name)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();
    let Some((title, html, css, js)) = row else {
        return err_resp(StatusCode::NOT_FOUND, "Page not found");
    };
    let doc = format!(
        "<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"/><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"/><title>{}</title><style>{}</style></head><body>{}<script>{}</script></body></html>",
        title.replace('<', "&lt;"),
        css,
        html,
        js
    );
    (
        [(axum::http::header::CONTENT_TYPE, "text/html; charset=utf-8")],
        doc,
    )
        .into_response()
}

async fn auto_discover_instance_databases(state: &AppState) -> bool {
    let mut changed = false;
    let _ = sqlx::query("DELETE FROM managed_databases WHERE id LIKE 'disc-db-%'").execute(&state.db).await;
    let existing_managed: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT name, host, port FROM managed_databases WHERE id NOT LIKE 'disc-%'",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    // Discover databases running inside CyanBox instances (via instance_ports / image)
    let insts: Vec<(String, String, String, String, String, String)> = sqlx::query_as(
        "SELECT id, name, image, ip, tenant_id, ports_json FROM instances WHERE status = 'running'",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    for (inst_id, inst_name, image, ip, tenant_id, ports_json) in insts {
        if inst_name.starts_with("db-") || inst_name.starts_with("cyanbox-db-") {
            continue;
        }
        let norm_name = inst_name.strip_prefix("cyanbox-").unwrap_or(&inst_name);
        let norm_name = norm_name.strip_prefix("db-").unwrap_or(norm_name);
        if existing_managed.iter().any(|(m_name, _, _)| m_name == norm_name) {
            continue;
        }
        let mut ports: Vec<(i64, i64)> = sqlx::query_as(
            "SELECT container_port, host_port FROM instance_ports WHERE instance_id = ?",
        )
        .bind(&inst_id)
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();
        if let Ok(pj) = serde_json::from_str::<Vec<i64>>(&ports_json) {
            for p in pj {
                if !ports.iter().any(|(cp, _)| *cp == p) {
                    ports.push((p, p));
                }
            }
        }

        let img_l = image.to_ascii_lowercase();
        let mut candidates: Vec<(&str, i64, &str)> = Vec::new();
        for (cport, hport) in &ports {
            let eff_port = if *hport > 0 { *hport } else { *cport };
            match *cport {
                27017 => candidates.push(("MongoDB", eff_port, "admin")),
                5432 => candidates.push(("PostgreSQL", eff_port, "postgres")),
                3306 => candidates.push(("MySQL", eff_port, "root")),
                6379 => candidates.push(("Redis", eff_port, "default")),
                _ => {}
            }
        }
        if candidates.is_empty() {
            if img_l.contains("mongo") {
                candidates.push(("MongoDB", 27017, "admin"));
            } else if img_l.contains("postgres") {
                candidates.push(("PostgreSQL", 5432, "postgres"));
            } else if img_l.contains("mysql") || img_l.contains("mariadb") {
                candidates.push(("MySQL", 3306, "root"));
            } else if img_l.contains("redis") {
                candidates.push(("Redis", 6379, "default"));
            }
        }
        for (engine, port, user) in candidates {
            let db_id = format!("disc-{inst_name}-{}", engine.to_ascii_lowercase());
            if existing_managed.iter().any(|(_, _, mp)| *mp == port) {
                continue;
            }
            let exists: Option<(String,)> = sqlx::query_as("SELECT id FROM managed_databases WHERE id = ?")
                .bind(&db_id)
                .fetch_optional(&state.db)
                .await
                .ok()
                .flatten();
            if exists.is_none() {
                let target_host = if port != 27017 && port != 5432 && port != 3306 && port != 6379 {
                    "127.0.0.1".to_string()
                } else if !ip.is_empty() && ip != "127.0.0.1" {
                    ip.clone()
                } else {
                    "127.0.0.1".to_string()
                };
                let now = Utc::now().to_rfc3339();
                let _ = sqlx::query(
                    "INSERT INTO managed_databases(id, name, engine, host, port, username, password, tool, status, container_id, tenant_id, created_at) VALUES(?, ?, ?, ?, ?, ?, '', 'WhoDB', 'discovered', ?, ?, ?)",
                )
                .bind(&db_id)
                .bind(format!("{inst_name}-{}", engine.to_ascii_lowercase()))
                .bind(engine)
                .bind(&target_host)
                .bind(port)
                .bind(user)
                .bind(&inst_name)
                .bind(&tenant_id)
                .bind(&now)
                .execute(&state.db)
                .await;
                changed = true;
            }
        }
    }
    changed
}

pub async fn list_databases(auth: AuthContext, State(state): State<AppState>) -> Json<Value> {
    let _ = sqlx::query("DELETE FROM managed_databases WHERE id LIKE 'disc-db-%'").execute(&state.db).await;
    if auto_discover_instance_databases(&state).await {
        crate::supervisor::sync_whodb_with_credentials(&state).await;
    }
    let rows: Vec<(String, String, String, String, i64, String, String, String, String, String)> = sqlx::query_as(
        "SELECT id, name, engine, host, port, username, password, tool, status, tenant_id FROM managed_databases ORDER BY created_at DESC",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let dbs: Vec<Value> = rows
        .into_iter()
        .filter(|r| auth.can_access_tenant(&r.9))
        .map(|r| json!({
            "id": r.0, "name": r.1, "engine": r.2, "host": r.3, "port": r.4,
            "user": r.5, "pass": r.6, "tool": r.7, "status": r.8
        }))
        .collect();
    Json(json!({ "ok": true, "databases": dbs }))
}

pub async fn list_networks(_auth: AuthContext) -> Response {
    let Ok(out) = Command::new("docker")
        .args(["network", "ls", "--format", "{{.ID}}\t{{.Name}}\t{{.Driver}}\t{{.Scope}}"])
        .output()
        .await
    else {
        return Json(json!({ "ok": true, "networks": [] })).into_response();
    };
    if !out.status.success() {
        return err_resp(StatusCode::BAD_GATEWAY, String::from_utf8_lossy(&out.stderr).to_string());
    }
    let mut nets = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 4 {
            continue;
        }
        let id = cols[0].trim();
        let name = cols[1].trim();
        let driver = cols[2].trim();
        let scope = cols[3].trim();
        let mut subnet = String::new();
        let mut gateway = String::new();
        let mut containers: Vec<String> = Vec::new();
        if let Ok(ins) = Command::new("docker").args(["network", "inspect", name]).output().await {
            if ins.status.success() {
                if let Ok(arr) = serde_json::from_slice::<Vec<Value>>(&ins.stdout) {
                    if let Some(obj) = arr.first() {
                        if let Some(cfg) = obj["IPAM"]["Config"].as_array().and_then(|c| c.first()) {
                            subnet = cfg["Subnet"].as_str().unwrap_or("").to_string();
                            gateway = cfg["Gateway"].as_str().unwrap_or("").to_string();
                        }
                        if let Some(map) = obj["Containers"].as_object() {
                            for (_cid, cinfo) in map {
                                if let Some(cn) = cinfo["Name"].as_str() {
                                    containers.push(cn.to_string());
                                }
                            }
                        }
                    }
                }
            }
        }
        nets.push(json!({
            "id": id,
            "name": name,
            "driver": driver,
            "scope": scope,
            "subnet": subnet,
            "gateway": gateway,
            "containers": containers,
            "builtin": matches!(name, "bridge" | "host" | "none"),
        }));
    }
    Json(json!({ "ok": true, "networks": nets })).into_response()
}

#[derive(Deserialize)]
pub struct CreateNetworkReq {
    pub name: String,
    pub driver: Option<String>,
    pub subnet: Option<String>,
    pub gateway: Option<String>,
}

pub async fn create_network(_auth: AuthContext, Json(req): Json<CreateNetworkReq>) -> Response {
    let name = req.name.trim();
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return err_resp(StatusCode::BAD_REQUEST, "网络名称仅支持字母、数字、- 和 _");
    }
    let driver = req.driver.as_deref().unwrap_or("bridge").trim();
    let mut cmd = Command::new("docker");
    cmd.args(["network", "create", "--driver", if driver.is_empty() { "bridge" } else { driver }]);
    if let Some(sub) = req.subnet.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        cmd.args(["--subnet", sub]);
    }
    if let Some(gw) = req.gateway.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        cmd.args(["--gateway", gw]);
    }
    cmd.arg(name);
    match cmd.output().await {
        Ok(o) if o.status.success() => Json(json!({
            "ok": true,
            "name": name,
            "id": String::from_utf8_lossy(&o.stdout).trim().to_string(),
        }))
        .into_response(),
        Ok(o) => err_resp(StatusCode::BAD_REQUEST, format!("创建网络失败: {}", String::from_utf8_lossy(&o.stderr))),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

pub async fn delete_network(_auth: AuthContext, Path(name): Path<String>) -> Response {
    if matches!(name.as_str(), "bridge" | "host" | "none") {
        return err_resp(StatusCode::BAD_REQUEST, "不允许删除系统内置网络");
    }
    match Command::new("docker").args(["network", "rm", &name]).output().await {
        Ok(o) if o.status.success() => Json(json!({ "ok": true, "deleted": name })).into_response(),
        Ok(o) => err_resp(StatusCode::BAD_REQUEST, format!("删除网络失败: {}", String::from_utf8_lossy(&o.stderr))),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

fn normalize_cookie_path_root(raw: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut replaced_path = false;
    for seg in raw.split(';') {
        let trimmed = seg.trim();
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("path=") {
            parts.push("Path=/".to_string());
            replaced_path = true;
        } else if lower == "secure" || lower.starts_with("domain=") {
            continue;
        } else if lower.starts_with("samesite=strict") {
            parts.push("SameSite=Lax".to_string());
        } else if !trimmed.is_empty() {
            parts.push(trimmed.to_string());
        }
    }
    if !replaced_path {
        parts.push("Path=/".to_string());
    }
    parts.join("; ")
}

pub async fn whodb_auto_login(
    auth: AuthContext,
    Path(id): Path<String>,
    State(state): State<AppState>,
) -> Response {
    let row: Option<(String, String, String, i64, String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT name, engine, host, port, username, password, tenant_id, container_id FROM managed_databases WHERE id = ?",
    )
    .bind(&id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();

    let Some((db_name, engine, raw_host, mut port, username, password, tenant_id, container_id)) = row else {
        return err_resp(StatusCode::NOT_FOUND, "未找到目标数据库");
    };
    if !auth.can_access_tenant(&tenant_id) {
        return err_resp(StatusCode::FORBIDDEN, "无权访问该租户数据库");
    }

    let low_eng = engine.to_ascii_lowercase();
    let source_type = if low_eng.contains("postgres") {
        "Postgres"
    } else if low_eng.contains("mysql") || low_eng.contains("maria") {
        "MySQL"
    } else if low_eng.contains("mongo") {
        "MongoDB"
    } else if low_eng.contains("redis") {
        "Redis"
    } else {
        "Postgres"
    };
    let default_internal_port: i64 = match source_type {
        "MySQL" => 3306,
        "MongoDB" => 27017,
        "Redis" => 6379,
        _ => 5432,
    };

    // Inspect live DB container for its Docker bridge IP (172.x.x.x), internal port, and real env credentials
    let mut bridge_ip = raw_host.split(':').next().unwrap_or(&raw_host).trim().to_string();
    let mut internal_port = default_internal_port;
    let mut eff_user = username.clone();
    let mut eff_pass = password.clone();
    let mut eff_db = db_name.clone();

    for cname in [
        container_id.clone().unwrap_or_default(),
        format!("cyanbox-db-{db_name}"),
        db_name.clone(),
    ] {
        let cname = cname.trim();
        if cname.is_empty() {
            continue;
        }
        if let Ok((200, info)) = crate::compute::docker_http_json("GET", &format!("/containers/{}/json", urlencoding::encode(cname)), None).await {
            if let Some(nets) = info["NetworkSettings"]["Networks"].as_object() {
                for (_, net_val) in nets {
                    if let Some(ip_s) = net_val["IPAddress"].as_str().filter(|s| !s.is_empty()) {
                        bridge_ip = ip_s.to_string();
                        break;
                    }
                }
            }
            if bridge_ip == "127.0.0.1" || bridge_ip.is_empty() {
                if let Some(ip_s) = info["NetworkSettings"]["IPAddress"].as_str().filter(|s| !s.is_empty()) {
                    bridge_ip = ip_s.to_string();
                }
            }
            if let Some(envs) = info["Config"]["Env"].as_array() {
                let mut root_pw: Option<String> = None;
                let mut normal_user: Option<String> = None;
                let mut normal_pw: Option<String> = None;
                for ev in envs {
                    if let Some((k, val)) = ev.as_str().and_then(|s| s.split_once('=')) {
                        match k {
                            "MYSQL_USER" | "MARIADB_USER" | "POSTGRES_USER" => normal_user = Some(val.to_string()),
                            "MYSQL_PASSWORD" | "MARIADB_PASSWORD" | "POSTGRES_PASSWORD" | "REDIS_PASSWORD" => normal_pw = Some(val.to_string()),
                            "MYSQL_ROOT_PASSWORD" | "MARIADB_ROOT_PASSWORD" => root_pw = Some(val.to_string()),
                            "MYSQL_DATABASE" | "MARIADB_DATABASE" | "POSTGRES_DB" => eff_db = val.to_string(),
                            _ => {}
                        }
                    }
                }
                if let Some(u) = normal_user {
                    eff_user = u;
                    if let Some(p) = normal_pw {
                        eff_pass = p;
                    }
                } else if let Some(rp) = root_pw {
                    eff_user = "root".to_string();
                    eff_pass = rp;
                } else if let Some(p) = normal_pw {
                    eff_pass = p;
                }
            }
            internal_port = default_internal_port;
            break;
        }
    }

    let whodb_addr = match crate::proxies::ensure_whodb_addr(&state).await {
        Ok(a) => a,
        Err(e) => return err_resp(StatusCode::BAD_GATEWAY, format!("WhoDB 未就绪: {e}")),
    };
    let gql_url = format!("http://{whodb_addr}/api/query");

    let login_source_payload = json!({
        "operationName": "LoginSource",
        "query": "mutation LoginSource($credentials: SourceLoginInput!) { LoginSource(credentials: $credentials) { Status } }",
        "variables": {
            "credentials": {
                "SourceType": source_type,
                "Values": [
                    { "Key": "Hostname", "Value": bridge_ip },
                    { "Key": "Port", "Value": internal_port.to_string() },
                    { "Key": "Username", "Value": eff_user },
                    { "Key": "Password", "Value": eff_pass },
                    { "Key": "Database", "Value": eff_db }
                ]
            }
        }
    });

    let mut cookies: Vec<String> = Vec::new();
    let mut last_gql_body = String::new();
    if let Ok(r) = state.http.post(&gql_url).json(&login_source_payload).send().await {
        for v in r.headers().get_all(reqwest::header::SET_COOKIE).iter() {
            if let Ok(s) = v.to_str() {
                cookies.push(normalize_cookie_path_root(s));
            }
        }
        let status_code = r.status().as_u16();
        last_gql_body = r.text().await.unwrap_or_default();
        crate::logging::log_event("whodb_graphql", "info", json!({
            "operation": "LoginSource",
            "host": bridge_ip,
            "port": internal_port,
            "status": status_code,
            "cookie_count": cookies.len(),
            "response": last_gql_body
        }));
    }

    if cookies.is_empty() {
        crate::logging::log_event("whodb_graphql", "error", json!({
            "db_id": id,
            "error": "WhoDB did not return Set-Cookie headers",
            "last_response": last_gql_body
        }));
        return err_resp(StatusCode::BAD_GATEWAY, format!("WhoDB 免登失败（未返回 Set-Cookie）: {last_gql_body}"));
    }

    let mut builder = Response::builder()
        .status(StatusCode::FOUND)
        .header(header::LOCATION, "/_whodb/storage-unit");
    for c in cookies {
        if let Ok(hv) = header::HeaderValue::from_str(&c) {
            builder = builder.header(header::SET_COOKIE, hv);
        }
    }
    builder.body(axum::body::Body::empty()).unwrap_or_else(|_| StatusCode::FOUND.into_response())
}

pub async fn create_database(
    auth: AuthContext,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    let name = v["name"].as_str().unwrap_or("db-main");
    let engine = v["engine"].as_str().unwrap_or("PostgreSQL");
    match provision_database(&state, name, engine, &auth.tenant_id).await {
        Ok(res) => {
            crate::supervisor::sync_whodb_with_credentials(&state).await;
            Json(res).into_response()
        }
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

pub async fn delete_database_by_path(
    auth: AuthContext,
    Path(id): Path<String>,
    State(state): State<AppState>,
) -> Response {
    delete_database_inner(&auth, &id, &state).await
}

pub async fn delete_database(
    auth: AuthContext,
    Query(q): Query<DeleteTokenQuery>,
    State(state): State<AppState>,
) -> Response {
    let id = q.id.unwrap_or_default();
    delete_database_inner(&auth, &id, &state).await
}

async fn delete_database_inner(auth: &AuthContext, id: &str, state: &AppState) -> Response {
    let row: Option<(String, String, String)> =
        sqlx::query_as("SELECT name, container_id, tenant_id FROM managed_databases WHERE id = ?")
            .bind(&id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten();
    if let Some((dname, cid, tid)) = row {
        if !auth.can_access_tenant(&tid) {
            return err_resp(StatusCode::FORBIDDEN, "无权删除该数据库");
        }
        for target in [cid.as_str(), &format!("cyanbox-db-{dname}"), dname.as_str()] {
            if !target.is_empty() {
                let _ = Command::new("docker").args(["rm", "-f", "-v", target]).output().await;
            }
        }
        let _ = sqlx::query("DELETE FROM instances WHERE name = ? OR name = ?")
            .bind(&dname)
            .bind(format!("db-{dname}"))
            .execute(&state.db)
            .await;
        let _ = sqlx::query("DELETE FROM managed_databases WHERE id = ?")
            .bind(&id)
            .execute(&state.db)
            .await;
    }
    Json(json!({ "ok": true })).into_response()
}

pub async fn update_instance_resources(
    auth: AuthContext,
    Path(name): Path<String>,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    let Ok(Some(inst)) = get_instance_by_name(&state, &name).await else {
        return err_resp(StatusCode::NOT_FOUND, "实例不存在");
    };
    if !auth.can_access_tenant(&inst.tenant_id) {
        return err_resp(StatusCode::FORBIDDEN, "无权修改该实例配置");
    }
    let cpus = v["cpus"].as_i64().unwrap_or(inst.cpus as i64).clamp(1, 64);
    let mem_mib = v["memoryMib"].as_i64().unwrap_or(inst.memory_mib as i64).clamp(128, 262144);
    let disk_mib = v["diskMib"].as_i64().unwrap_or(inst.disk_mib as i64).clamp(512, 4194304);

    if inst.engine != "a3s-box" && inst.kind != "binary" {
        let cname = format!("cyanbox-{}", inst.name);
        let target = if Command::new("docker").args(["inspect", &cname]).output().await.map(|o| o.status.success()).unwrap_or(false) {
            cname
        } else {
            inst.name.clone()
        };
        let out = Command::new("docker")
            .args(["update", "--cpus", &cpus.to_string(), "--memory", &format!("{mem_mib}m"), "--memory-swap", &format!("{}m", mem_mib * 2), &target])
            .output()
            .await;
        if let Ok(o) = out {
            if !o.status.success() {
                return err_resp(StatusCode::BAD_GATEWAY, format!("docker update 失败: {}", String::from_utf8_lossy(&o.stderr)));
            }
        }
    }

    let _ = sqlx::query("UPDATE instances SET cpus = ?, memory_mib = ?, disk_mib = ? WHERE id = ?")
        .bind(cpus)
        .bind(mem_mib)
        .bind(disk_mib)
        .bind(&inst.id)
        .execute(&state.db)
        .await;
    Json(json!({ "ok": true, "cpus": cpus, "memoryMib": mem_mib, "diskMib": disk_mib })).into_response()
}

pub async fn get_processes(
    auth: AuthContext,
    Query(nq): Query<NodeQuery>,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Response {
    if auth.is_super_admin() {
        if let Some(ref nid) = nq.node_id {
            if let Some(ep) = resolve_remote_endpoint(&state, nid).await {
                return proxy_json_request(&state, &ep, reqwest::Method::GET, "/api/v1/processes", auth_hdr_str(&headers), None).await;
            }
        }
    }
    Json(list_processes_with_dict(&state)).into_response()
}

#[derive(Deserialize)]
pub struct ForceQuery {
    pub force: Option<bool>,
    #[serde(rename = "nodeId")]
    pub node_id: Option<String>,
}

pub async fn delete_process(
    auth: AuthContext,
    Path(pid): Path<u32>,
    Query(q): Query<ForceQuery>,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Response {
    if auth.is_super_admin() {
        if let Some(ref nid) = q.node_id {
            if let Some(ep) = resolve_remote_endpoint(&state, nid).await {
                let path = format!("/api/v1/processes/{pid}?force={}", q.force.unwrap_or(false));
                return proxy_json_request(&state, &ep, reqwest::Method::DELETE, &path, auth_hdr_str(&headers), None).await;
            }
        }
    }
    match kill_process_guarded(&state, pid, q.force.unwrap_or(false), auth.is_super_admin()).await {
        Ok(res) => Json(res).into_response(),
        Err(e) => err_resp(StatusCode::FORBIDDEN, e.to_string()),
    }
}

pub async fn get_clamav(_auth: AuthContext, State(state): State<AppState>) -> Json<Value> {
    let last = get_setting(&state.db, "last_clamav_scan")
        .await
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .unwrap_or_else(|| json!({ "ok": true, "status": "idle", "output": "尚未触发病毒查杀" }));
    Json(last)
}

pub async fn post_clamav(
    _auth: AuthContext,
    State(state): State<AppState>,
    body: Option<Json<Value>>,
) -> Response {
    let target = body.as_ref().and_then(|b| b.0["target"].as_str());
    match run_clamav_scan(&state, target).await {
        Ok(res) => Json(res).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

pub async fn list_backups(_auth: AuthContext, State(state): State<AppState>) -> Json<Value> {
    let rows: Vec<(String, String, String, String, i64, String, String, String)> = sqlx::query_as(
        "SELECT id, kind, target, path, size_bytes, status, detail, created_at FROM backups ORDER BY created_at DESC",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    let list: Vec<Value> = rows
        .into_iter()
        .map(|r| json!({
            "id": r.0, "kind": r.1, "target": r.2, "path": r.3,
            "sizeBytes": r.4, "status": r.5, "detail": r.6, "createdAt": r.7
        }))
        .collect();
    Json(json!({ "ok": true, "backups": list }))
}

pub async fn list_backup_mounts(auth: AuthContext) -> Response {
    if !auth.is_admin_or_above() {
        return err_resp(StatusCode::FORBIDDEN, "需要管理员权限");
    }
    let mounts = crate::ops::discover_backup_mounts().await;
    Json(json!({ "ok": true, "mounts": mounts })).into_response()
}

pub async fn post_backup(
    _auth: AuthContext,
    State(state): State<AppState>,
    Json(req): Json<BackupReq>,
) -> Response {
    match create_backup_archive(&state, req).await {
        Ok(res) => Json(res).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

pub async fn download_backup(
    _auth: AuthContext,
    Path(id): Path<String>,
    State(state): State<AppState>,
) -> Response {
    let path_opt: Option<String> = sqlx::query_scalar("SELECT path FROM backups WHERE id = ?")
        .bind(&id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten();
    let Some(path) = path_opt else {
        return err_resp(StatusCode::NOT_FOUND, "备份归档不存在");
    };
    match std::fs::read(&path) {
        Ok(bytes) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "application/gzip"),
                (header::CONTENT_DISPOSITION, "attachment; filename=\"cyanbox-backup.tar.gz\""),
            ],
            bytes,
        )
            .into_response(),
        Err(e) => err_resp(StatusCode::NOT_FOUND, e.to_string()),
    }
}

pub async fn list_webhooks(_auth: AuthContext, State(state): State<AppState>) -> Json<Value> {
    let rows: Vec<(String, String, String, i64, String)> = sqlx::query_as(
        "SELECT id, url, events_json, enabled, created_at FROM webhooks ORDER BY created_at DESC",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    let hooks: Vec<Value> = rows
        .into_iter()
        .map(|r| json!({ "id": r.0, "url": r.1, "events": serde_json::from_str::<Value>(&r.2).unwrap_or(json!(["*"])), "enabled": r.3 != 0, "createdAt": r.4 }))
        .collect();
    Json(json!({ "ok": true, "webhooks": hooks }))
}

pub async fn create_webhook(
    _auth: AuthContext,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Json<Value> {
    let id = format!("wh-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    let url = v["url"].as_str().unwrap_or("");
    let secret = v["secret"].as_str().unwrap_or("");
    let events_json = v["events"].is_array().then(|| v["events"].to_string()).unwrap_or_else(|| "[\"*\"]".to_string());
    let now = Utc::now().to_rfc3339();
    let _ = sqlx::query("INSERT INTO webhooks(id, url, secret, events_json, enabled, created_at) VALUES(?, ?, ?, ?, 1, ?)")
        .bind(&id)
        .bind(url)
        .bind(secret)
        .bind(&events_json)
        .bind(&now)
        .execute(&state.db)
        .await;
    Json(json!({ "ok": true, "id": id, "url": url }))
}

pub async fn delete_webhook(
    _auth: AuthContext,
    Query(q): Query<DeleteTokenQuery>,
    State(state): State<AppState>,
) -> Json<Value> {
    let id = q.id.unwrap_or_default();
    let _ = sqlx::query("DELETE FROM webhooks WHERE id = ?")
        .bind(&id)
        .execute(&state.db)
        .await;
    Json(json!({ "ok": true }))
}

pub async fn get_notifications(_auth: AuthContext, State(state): State<AppState>) -> Json<Value> {
    let keys = [
        "ntfy_url",
        "ntfy_topic",
        "s3_endpoint",
        "telegram_imgbed_url",
        "resend_api_key",
        "edge_gateway_url",
        "alert_cpu",
        "alert_mem",
        "alert_disk",
    ];
    let mut map = serde_json::Map::new();
    for k in keys {
        if let Some(v) = get_setting(&state.db, k).await {
            if k == "resend_api_key" && !v.is_empty() {
                map.insert(k.to_string(), json!("***configured***"));
            } else {
                map.insert(k.to_string(), json!(v));
            }
        }
    }
    Json(json!({ "ok": true, "notifications": Value::Object(map) }))
}

pub async fn put_notifications(
    _auth: AuthContext,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Json<Value> {
    if let Some(obj) = v.as_object() {
        for (k, val) in obj {
            if let Some(s) = val.as_str() {
                if s != "***configured***" {
                    let _ = set_setting(&state.db, k, s).await;
                }
            } else {
                let _ = set_setting(&state.db, k, &val.to_string()).await;
            }
        }
    }
    Json(json!({ "ok": true }))
}

pub async fn list_agent_runs(_auth: AuthContext, State(state): State<AppState>) -> Json<Value> {
    let rows: Vec<(String, String, String, String, String, String)> = sqlx::query_as(
        "SELECT id, kind, status, input_json, output_json, created_at FROM agent_runs ORDER BY created_at DESC LIMIT 50",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    let runs: Vec<Value> = rows
        .into_iter()
        .map(|r| json!({
            "id": r.0, "kind": r.1, "status": r.2,
            "input": serde_json::from_str::<Value>(&r.3).unwrap_or(json!({})),
            "output": serde_json::from_str::<Value>(&r.4).unwrap_or(json!({})),
            "createdAt": r.5
        }))
        .collect();
    Json(json!({ "ok": true, "runs": runs }))
}

pub async fn post_agent_run(
    _auth: AuthContext,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Json<Value> {
    let id = format!("run-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    let kind = v["kind"].as_str().unwrap_or("agent-task");
    let now = Utc::now().to_rfc3339();
    let out = json!({ "summary": format!("任务 {kind} 已由控制面就绪记录"), "nodeId": state.config.node_id });
    let _ = sqlx::query(
        "INSERT INTO agent_runs(id, kind, status, input_json, output_json, created_at, updated_at) VALUES(?, ?, 'completed', ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(kind)
    .bind(v.to_string())
    .bind(out.to_string())
    .bind(&now)
    .bind(&now)
    .execute(&state.db)
    .await;
    state
        .emit_event("ok", "Agent", format!("AI Agent 任务 {kind} ({id}) 完成"))
        .await;
    Json(json!({ "ok": true, "id": id, "status": "completed", "output": out }))
}

pub async fn list_tasks(_auth: AuthContext, State(state): State<AppState>) -> Json<Value> {
    let rows: Vec<(String, String, String, String, String, String, String)> = sqlx::query_as(
        "SELECT id, kind, status, input_json, output_json, created_at, updated_at FROM agent_runs ORDER BY created_at DESC LIMIT 100",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    let tasks: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            let out: Value = serde_json::from_str(&r.4).unwrap_or_else(|_| json!({}));
            let logs = out["logs"].as_array().cloned().unwrap_or_default();
            json!({
                "id": r.0,
                "kind": r.1,
                "status": r.2,
                "input": serde_json::from_str::<Value>(&r.3).unwrap_or(json!({})),
                "output": out,
                "logs": logs,
                "summary": out["summary"].as_str().unwrap_or(""),
                "createdAt": r.5,
                "updatedAt": r.6
            })
        })
        .collect();
    Json(json!({ "ok": true, "tasks": tasks }))
}

pub async fn get_task_by_id(
    _auth: AuthContext,
    Path(id): Path<String>,
    State(state): State<AppState>,
) -> Response {
    let row: Option<(String, String, String, String, String, String)> = sqlx::query_as(
        "SELECT id, kind, status, input_json, output_json, updated_at FROM agent_runs WHERE id = ?",
    )
    .bind(&id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();
    if let Some(r) = row {
        let out: Value = serde_json::from_str(&r.4).unwrap_or_else(|_| json!({}));
        let logs = out["logs"].as_array().cloned().unwrap_or_default();
        return Json(json!({
            "ok": true,
            "task": {
                "id": r.0, "kind": r.1, "status": r.2,
                "input": serde_json::from_str::<Value>(&r.3).unwrap_or(json!({})),
                "output": out,
                "logs": logs,
                "updatedAt": r.5
            }
        }))
        .into_response();
    }
    err_resp(StatusCode::NOT_FOUND, "未找到任务")
}

#[derive(Deserialize)]
pub struct ImageQuery {
    pub image: String,
}

pub async fn a3s_image_has(
    _auth: AuthContext,
    Query(q): Query<ImageQuery>,
) -> Response {
    let mut has = false;
    if let Some((a3s_bin, a3s_dir)) = crate::supervisor::resolve_sidecar_binary("a3s-box") {
        let mut cmd = tokio::process::Command::new(&a3s_bin);
        if let Some(ref dir) = a3s_dir {
            let ds = dir.to_string_lossy().to_string();
            let cur_ld = std::env::var("LD_LIBRARY_PATH").unwrap_or_default();
            cmd.env("LD_LIBRARY_PATH", if cur_ld.is_empty() { ds } else { format!("{ds}:{cur_ld}") });
        }
        if let Ok(out) = cmd.arg("images").output().await {
            if out.status.success() && String::from_utf8_lossy(&out.stdout).contains(&q.image) {
                has = true;
            }
        }
    }
    Json(json!({ "ok": true, "image": q.image, "has": has })).into_response()
}

pub async fn a3s_image_load(
    _auth: AuthContext,
    Query(q): Query<ImageQuery>,
    State(state): State<AppState>,
    body: axum::body::Bytes,
) -> Response {
    let Some((a3s_bin, a3s_dir)) = crate::supervisor::resolve_sidecar_binary("a3s-box") else {
        return err_resp(StatusCode::BAD_GATEWAY, "未找到 a3s-box 侧车二进制");
    };
    let tmp_dir = state.config.data_dir.join("tmp");
    let _ = tokio::fs::create_dir_all(&tmp_dir).await;
    let tar_path = tmp_dir.join(format!("a3s-load-{}.tar", uuid::Uuid::new_v4().simple()));
    if let Err(e) = tokio::fs::write(&tar_path, &body).await {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, format!("写入临时镜像包失败: {e}"));
    }
    let mut cmd = tokio::process::Command::new(&a3s_bin);
    if let Some(ref dir) = a3s_dir {
        let ds = dir.to_string_lossy().to_string();
        let cur_ld = std::env::var("LD_LIBRARY_PATH").unwrap_or_default();
        cmd.env("LD_LIBRARY_PATH", if cur_ld.is_empty() { ds } else { format!("{ds}:{cur_ld}") });
    }
    let tar_str = tar_path.to_string_lossy().to_string();
    let out = cmd.args(["load", "-i", &tar_str, "-t", &q.image]).output().await;
    let _ = tokio::fs::remove_file(&tar_path).await;
    match out {
        Ok(o) if o.status.success() => Json(json!({ "ok": true, "image": q.image })).into_response(),
        Ok(o) => err_resp(StatusCode::BAD_GATEWAY, format!("a3s-box load 失败: {}", String::from_utf8_lossy(&o.stderr))),
        Err(e) => err_resp(StatusCode::BAD_GATEWAY, format!("执行 a3s-box load 失败: {e}")),
    }
}

#[derive(Deserialize, Default)]
pub struct InstFileQuery {
    pub path: Option<String>,
    #[serde(rename = "nodeId")]
    pub node_id: Option<String>,
}

async fn proxy_inst_file_req(
    state: &AppState,
    ep: &str,
    method: reqwest::Method,
    path_and_query: &str,
    auth_hdr: Option<&str>,
    json_body: Option<Value>,
) -> Response {
    let url = format!("{}{}", ep.trim_end_matches('/'), path_and_query);
    let mut req = state.http.request(method, &url).timeout(std::time::Duration::from_secs(60));
    if let Some(a) = auth_hdr {
        req = req.header(header::AUTHORIZATION, a);
    }
    if let Some(b) = json_body {
        req = req.json(&b);
    }
    match req.send().await {
        Ok(resp) => {
            let status = resp.status();
            let ct = resp
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("application/json")
                .to_string();
            let bytes = resp.bytes().await.unwrap_or_default();
            (status, [(header::CONTENT_TYPE, ct)], bytes).into_response()
        }
        Err(e) => err_resp(StatusCode::BAD_GATEWAY, format!("远端实例文件代理失败: {e}")),
    }
}

pub async fn instance_files_list(
    auth: AuthContext,
    Path(name): Path<String>,
    Query(q): Query<InstFileQuery>,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Response {
    let p = q.path.clone().unwrap_or_else(|| "/".to_string());
    if auth.is_super_admin() {
        if let Some((_, ep)) = resolve_remote_for_instance(&state, &name, q.node_id.as_deref()).await {
            let pq = format!("/api/v1/instances/{}/files?path={}", urlencoding::encode(&name), urlencoding::encode(&p));
            return proxy_inst_file_req(&state, &ep, reqwest::Method::GET, &pq, auth_hdr_str(&headers), None).await;
        }
    }
    let cname = crate::compute::resolve_docker_container_name(&state, &name).await;
    let esc = p.replace('\'', "");
    let cmd_s = format!("ls -lAp --time-style='+%Y-%m-%d %H:%M:%S' '{esc}' 2>/dev/null || ls -1Ap '{esc}'");
    let mut entries = Vec::new();
    if let Ok(out) = tokio::process::Command::new("docker").args(["exec", &cname, "sh", "-c", &cmd_s]).output().await {
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let raw = line.trim();
            if raw.is_empty() || raw.starts_with("total ") { continue; }
            let cols: Vec<&str> = raw.split_whitespace().collect();
            let (fname_raw, size, modified_at) = if cols.len() >= 8 {
                (cols[7..].join(" "), cols[4].parse::<u64>().unwrap_or(0), format!("{} {}", cols[5], cols[6]))
            } else {
                (raw.to_string(), 0, "-".to_string())
            };
            if fname_raw == "." || fname_raw == "./" || fname_raw == ".." || fname_raw == "../" { continue; }
            let is_dir = fname_raw.ends_with('/') || raw.starts_with('d');
            let fname = fname_raw.trim_end_matches('/').to_string();
            let ep_path = if p == "/" { format!("/{fname}") } else { format!("{}/{fname}", p.trim_end_matches('/')) };
            entries.push(json!({ "name": fname, "path": ep_path, "isDir": is_dir, "size": size, "modifiedAt": modified_at }));
        }
    }
    Json(json!({ "ok": true, "path": p, "entries": entries })).into_response()
}

pub async fn instance_files_read(
    auth: AuthContext,
    Path(name): Path<String>,
    Query(q): Query<InstFileQuery>,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Response {
    let p = q.path.clone().unwrap_or_else(|| "/".to_string());
    if auth.is_super_admin() {
        if let Some((_, ep)) = resolve_remote_for_instance(&state, &name, q.node_id.as_deref()).await {
            let pq = format!("/api/v1/instances/{}/files/read?path={}", urlencoding::encode(&name), urlencoding::encode(&p));
            return proxy_inst_file_req(&state, &ep, reqwest::Method::GET, &pq, auth_hdr_str(&headers), None).await;
        }
    }
    let cname = crate::compute::resolve_docker_container_name(&state, &name).await;
    match tokio::process::Command::new("docker").args(["exec", &cname, "cat", &p]).output().await {
        Ok(o) if o.status.success() => Json(json!({ "ok": true, "path": p, "content": String::from_utf8_lossy(&o.stdout).to_string() })).into_response(),
        Ok(o) => err_resp(StatusCode::NOT_FOUND, String::from_utf8_lossy(&o.stderr).to_string()),
        Err(e) => err_resp(StatusCode::BAD_GATEWAY, e.to_string()),
    }
}

pub async fn instance_files_save(
    auth: AuthContext,
    Path(name): Path<String>,
    Query(q): Query<InstFileQuery>,
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Response {
    if auth.is_super_admin() {
        if let Some((_, ep)) = resolve_remote_for_instance(&state, &name, q.node_id.as_deref()).await {
            let pq = format!("/api/v1/instances/{}/files/save", urlencoding::encode(&name));
            return proxy_inst_file_req(&state, &ep, reqwest::Method::POST, &pq, auth_hdr_str(&headers), Some(body)).await;
        }
    }
    let p = body["path"].as_str().or(q.path.as_deref()).unwrap_or("");
    let content = body["content"].as_str().unwrap_or("");
    let cname = crate::compute::resolve_docker_container_name(&state, &name).await;
    let esc = p.replace('\'', "");
    let mut child = match tokio::process::Command::new("docker")
        .args(["exec", "-i", &cname, "sh", "-c", &format!("mkdir -p \"$(dirname '{esc}')\" && cat > '{esc}'")])
        .stdin(std::process::Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return err_resp(StatusCode::BAD_GATEWAY, e.to_string()),
    };
    if let Some(mut stdin) = child.stdin.take() {
        use tokio::io::AsyncWriteExt;
        let _ = stdin.write_all(content.as_bytes()).await;
    }
    let st = child.wait().await;
    if st.map(|s| s.success()).unwrap_or(false) {
        Json(json!({ "ok": true, "path": p })).into_response()
    } else {
        err_resp(StatusCode::BAD_GATEWAY, "保存文件失败")
    }
}

pub async fn instance_files_upload(
    auth: AuthContext,
    Path(name): Path<String>,
    Query(q): Query<InstFileQuery>,
    headers: HeaderMap,
    State(state): State<AppState>,
    body: axum::body::Bytes,
) -> Response {
    let p = q.path.clone().unwrap_or_else(|| "/upload.bin".to_string());
    if auth.is_super_admin() {
        if let Some((_, ep)) = resolve_remote_for_instance(&state, &name, q.node_id.as_deref()).await {
            let url = format!("{}/api/v1/instances/{}/files/upload?path={}", ep.trim_end_matches('/'), urlencoding::encode(&name), urlencoding::encode(&p));
            let mut req = state.http.post(&url).timeout(std::time::Duration::from_secs(120)).body(body.to_vec());
            if let Some(a) = auth_hdr_str(&headers) { req = req.header(header::AUTHORIZATION, a); }
            if let Ok(resp) = req.send().await {
                let st = resp.status();
                let bytes = resp.bytes().await.unwrap_or_default();
                return (st, bytes).into_response();
            }
            return err_resp(StatusCode::BAD_GATEWAY, "远端文件上传代理失败");
        }
    }
    let cname = crate::compute::resolve_docker_container_name(&state, &name).await;
    let esc = p.replace('\'', "");
    let mut child = match tokio::process::Command::new("docker")
        .args(["exec", "-i", &cname, "sh", "-c", &format!("mkdir -p \"$(dirname '{esc}')\" && cat > '{esc}'")])
        .stdin(std::process::Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return err_resp(StatusCode::BAD_GATEWAY, e.to_string()),
    };
    if let Some(mut stdin) = child.stdin.take() {
        use tokio::io::AsyncWriteExt;
        let _ = stdin.write_all(&body).await;
    }
    let st = child.wait().await;
    if st.map(|s| s.success()).unwrap_or(false) {
        Json(json!({ "ok": true, "path": p })).into_response()
    } else {
        err_resp(StatusCode::BAD_GATEWAY, "上传文件失败")
    }
}

pub async fn instance_files_download(
    auth: AuthContext,
    Path(name): Path<String>,
    Query(q): Query<InstFileQuery>,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Response {
    let p = q.path.clone().unwrap_or_else(|| "/".to_string());
    if auth.is_super_admin() {
        if let Some((_, ep)) = resolve_remote_for_instance(&state, &name, q.node_id.as_deref()).await {
            let pq = format!("/api/v1/instances/{}/files/download?path={}", urlencoding::encode(&name), urlencoding::encode(&p));
            return proxy_inst_file_req(&state, &ep, reqwest::Method::GET, &pq, auth_hdr_str(&headers), None).await;
        }
    }
    let cname = crate::compute::resolve_docker_container_name(&state, &name).await;
    match tokio::process::Command::new("docker").args(["exec", &cname, "cat", &p]).output().await {
        Ok(o) if o.status.success() => (StatusCode::OK, [(header::CONTENT_TYPE, "application/octet-stream")], o.stdout).into_response(),
        _ => err_resp(StatusCode::NOT_FOUND, "下载文件失败"),
    }
}

pub async fn instance_files_mkdir(
    auth: AuthContext,
    Path(name): Path<String>,
    Query(q): Query<InstFileQuery>,
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Response {
    if auth.is_super_admin() {
        if let Some((_, ep)) = resolve_remote_for_instance(&state, &name, q.node_id.as_deref()).await {
            let pq = format!("/api/v1/instances/{}/files/mkdir", urlencoding::encode(&name));
            return proxy_inst_file_req(&state, &ep, reqwest::Method::POST, &pq, auth_hdr_str(&headers), Some(body)).await;
        }
    }
    let p = body["path"].as_str().or(q.path.as_deref()).unwrap_or("");
    let cname = crate::compute::resolve_docker_container_name(&state, &name).await;
    match tokio::process::Command::new("docker").args(["exec", &cname, "mkdir", "-p", p]).output().await {
        Ok(o) if o.status.success() => Json(json!({ "ok": true, "path": p })).into_response(),
        Ok(o) => err_resp(StatusCode::BAD_GATEWAY, String::from_utf8_lossy(&o.stderr).to_string()),
        Err(e) => err_resp(StatusCode::BAD_GATEWAY, e.to_string()),
    }
}

pub async fn instance_files_delete(
    auth: AuthContext,
    Path(name): Path<String>,
    Query(q): Query<InstFileQuery>,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Response {
    let p = q.path.clone().unwrap_or_default();
    if auth.is_super_admin() {
        if let Some((_, ep)) = resolve_remote_for_instance(&state, &name, q.node_id.as_deref()).await {
            let pq = format!("/api/v1/instances/{}/files?path={}", urlencoding::encode(&name), urlencoding::encode(&p));
            return proxy_inst_file_req(&state, &ep, reqwest::Method::DELETE, &pq, auth_hdr_str(&headers), None).await;
        }
    }
    if p.trim().is_empty() || p == "/" {
        return err_resp(StatusCode::BAD_REQUEST, "拒绝删除根目录");
    }
    let cname = crate::compute::resolve_docker_container_name(&state, &name).await;
    match tokio::process::Command::new("docker").args(["exec", &cname, "rm", "-rf", &p]).output().await {
        Ok(o) if o.status.success() => Json(json!({ "ok": true, "path": p })).into_response(),
        Ok(o) => err_resp(StatusCode::BAD_GATEWAY, String::from_utf8_lossy(&o.stderr).to_string()),
        Err(e) => err_resp(StatusCode::BAD_GATEWAY, e.to_string()),
    }
}
