use std::net::UdpSocket;
use std::process::Stdio;
use std::time::Duration;
use base64::Engine;

use axum::{
    extract::{Path, State},
    http::{header, HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
    Json,
};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use tokio::process::Command;

use crate::auth::AuthContext;
use crate::compute::{
    create_and_start_instance, create_cow_snapshot, delete_instance_by_name, get_instance_by_name,
    instance_lifecycle_action,
};
use crate::db::get_setting;
use crate::state::AppState;

fn err_json(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(json!({ "ok": false, "error": msg.into() }))).into_response()
}

// ============================================================================
// [2.1] Scheduled Auto-Backups + Logical DB Hot Dump + ImgBed Upload
// ============================================================================
pub async fn list_backup_schedules(auth: AuthContext, State(state): State<AppState>) -> Response {
    if !auth.is_admin_or_above() {
        return err_json(StatusCode::FORBIDDEN, "需要管理员权限");
    }
    let rows: Vec<(String, String, String, String, i64, String, i64, i64, String, String)> = sqlx::query_as(
        "SELECT id, target_type, target_id, cron_expr, retention, destination, include_oci, enabled, last_run_at, created_at FROM backup_schedules ORDER BY created_at DESC",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    let list: Vec<Value> = rows
        .into_iter()
        .map(|r| json!({
            "id": r.0, "targetType": r.1, "targetId": r.2, "cronExpr": r.3,
            "retention": r.4, "destination": r.5, "includeOci": r.6 != 0,
            "enabled": r.7 != 0, "lastRunAt": r.8, "createdAt": r.9
        }))
        .collect();
    Json(json!({ "ok": true, "schedules": list })).into_response()
}

pub async fn create_backup_schedule(
    auth: AuthContext,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    if !auth.is_admin_or_above() {
        return err_json(StatusCode::FORBIDDEN, "需要管理员权限");
    }
    let id = format!("bsched-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    let target_type = v["targetType"].as_str().unwrap_or("instance");
    let target_id = v["targetId"].as_str().unwrap_or("all");
    let cron_expr = v["cronExpr"].as_str().unwrap_or("0 3 * * *");
    let retention = v["retention"].as_i64().unwrap_or(7).max(1);
    let destination = v["destination"].as_str().unwrap_or("local");
    let include_oci = if v["includeOci"].as_bool().unwrap_or(false) { 1 } else { 0 };
    let now = Utc::now().to_rfc3339();
    let _ = sqlx::query(
        "INSERT INTO backup_schedules(id, target_type, target_id, cron_expr, retention, destination, include_oci, enabled, last_run_at, created_at) VALUES(?, ?, ?, ?, ?, ?, ?, 1, '', ?)",
    )
    .bind(&id)
    .bind(target_type)
    .bind(target_id)
    .bind(cron_expr)
    .bind(retention)
    .bind(destination)
    .bind(include_oci)
    .bind(&now)
    .execute(&state.db)
    .await;
    Json(json!({ "ok": true, "id": id })).into_response()
}

pub async fn delete_backup_schedule(
    auth: AuthContext,
    Path(id): Path<String>,
    State(state): State<AppState>,
) -> Response {
    if !auth.is_admin_or_above() {
        return err_json(StatusCode::FORBIDDEN, "需要管理员权限");
    }
    let _ = sqlx::query("DELETE FROM backup_schedules WHERE id = ?")
        .bind(&id)
        .execute(&state.db)
        .await;
    Json(json!({ "ok": true })).into_response()
}

pub async fn run_backup_now(
    auth: AuthContext,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    if !auth.is_admin_or_above() {
        return err_json(StatusCode::FORBIDDEN, "需要管理员权限");
    }
    let target = v["targetId"].as_str().unwrap_or("all").to_string();
    let target_ids: Vec<String> = v["targetIds"]
        .as_array()
        .map(|arr| arr.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    let is_targeted = |name: &str| -> bool {
        if !target_ids.is_empty() {
            return target_ids.iter().any(|t| t == "all" || t == name);
        }
        target == "all" || target == name
    };
    let include_oci = v["includeOci"].as_bool().unwrap_or(false);
    let destination = v["destination"].as_str().unwrap_or("local").to_string();
    let retention = v["retention"].as_u64().unwrap_or(7).max(1) as usize;

    let backup_dir = state.config.data_dir.join("backups");
    let _ = std::fs::create_dir_all(&backup_dir);
    let stamp = Utc::now().format("%Y%m%d-%H%M%S").to_string();
    let work_dir = backup_dir.join(format!("run-{stamp}"));
    let _ = std::fs::create_dir_all(&work_dir);
    let mut dumped_items: Vec<String> = Vec::new();

    // 1. Logical DB hot dumps
    let dbs: Vec<(String, String, String, i64, String, String)> = sqlx::query_as(
        "SELECT id, name, engine, port, username, password FROM managed_databases",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    for (_did, dname, engine, port, user, pass) in dbs {
        if !is_targeted(&dname) && !is_targeted(&format!("db:{dname}")) {
            continue;
        }
        let cname = format!("cyanbox-db-{dname}");
        let low = engine.to_ascii_lowercase();
        let dump_path = work_dir.join(format!("db-{dname}.sql"));
        if low.contains("postgres") {
            if let Ok(out) = Command::new("docker")
                .args(["exec", "-e", &format!("PGPASSWORD={pass}"), &cname, "pg_dumpall", "-U", &user])
                .output()
                .await
            {
                if out.status.success() && !out.stdout.is_empty() {
                    let _ = std::fs::write(&dump_path, &out.stdout);
                    dumped_items.push(format!("db:{dname}({}B)", out.stdout.len()));
                }
            }
        } else if low.contains("mysql") || low.contains("maria") {
            if let Ok(out) = Command::new("docker")
                .args(["exec", &cname, "mysqldump", &format!("-u{user}"), &format!("-p{pass}"), "--all-databases"])
                .output()
                .await
            {
                if out.status.success() && !out.stdout.is_empty() {
                    let _ = std::fs::write(&dump_path, &out.stdout);
                    dumped_items.push(format!("db:{dname}({}B)", out.stdout.len()));
                }
            }
        } else if low.contains("redis") {
            let _ = Command::new("docker")
                .args(["exec", &cname, "redis-cli", "-p", &port.to_string(), "BGSAVE"])
                .output()
                .await;
            if let Ok(out) = Command::new("docker")
                .args(["cp", &format!("{cname}:/data/dump.rdb"), &work_dir.join(format!("db-{dname}.rdb")).to_string_lossy()])
                .output()
                .await
            {
                if out.status.success() {
                    dumped_items.push(format!("db:{dname}(rdb)"));
                }
            }
        }
    }

    // 2. Instance mounts + /workspace data + optional OCI image export
    let insts: Vec<(String, String)> = sqlx::query_as("SELECT name, image FROM instances")
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();
    for (iname, image) in insts {
        if !is_targeted(&iname) && !is_targeted(&format!("inst:{iname}")) {
            continue;
        }
        let mut src_dirs: Vec<std::path::PathBuf> = Vec::new();
        let ws = state.config.data_dir.join("instances").join(&iname);
        if ws.is_dir() && std::fs::read_dir(&ws).map(|mut d| d.next().is_some()).unwrap_or(false) {
            src_dirs.push(ws.clone());
        }
        for cname in [format!("cyanbox-{iname}"), iname.clone()] {
            if let Ok(out) = Command::new("docker")
                .args(["inspect", "--format", "{{range .Mounts}}{{.Source}} {{end}}", &cname])
                .output()
                .await
            {
                if out.status.success() {
                    let s = String::from_utf8_lossy(&out.stdout);
                    for token in s.split_whitespace() {
                        let p = std::path::PathBuf::from(token);
                        if p.is_dir() && !src_dirs.contains(&p) {
                            src_dirs.push(p);
                        }
                    }
                    break;
                }
            }
        }
        if !src_dirs.is_empty() {
            let stage = work_dir.join(format!("stage-{iname}"));
            let _ = std::fs::create_dir_all(&stage);
            for (idx, sd) in src_dirs.iter().enumerate() {
                let sub = stage.join(format!("mount-{idx}"));
                let _ = std::fs::create_dir_all(&sub);
                let _ = Command::new("cp")
                    .args(["-a", &format!("{}/.", sd.display()), &sub.to_string_lossy()])
                    .output()
                    .await;
            }
            let dest_tar = work_dir.join(format!("inst-{iname}-data.tar.gz"));
            let _ = Command::new("tar")
                .args(["-czf", &dest_tar.to_string_lossy(), "-C", &stage.to_string_lossy(), "."])
                .output()
                .await;
            let _ = std::fs::remove_dir_all(&stage);
            if let Ok(meta) = std::fs::metadata(&dest_tar) {
                dumped_items.push(format!("inst:{iname}({}B)", meta.len()));
            }
        }
        if include_oci {
            let oci_tar = work_dir.join(format!("inst-{iname}-oci.tar"));
            let _ = Command::new("docker")
                .args(["save", "-o", &oci_tar.to_string_lossy(), &image])
                .output()
                .await;
        }
    }

    let archive_name = format!("cyanbox-backup-{stamp}.tar.gz");
    let archive_path = backup_dir.join(&archive_name);
    let _ = Command::new("tar")
        .args(["-czf", &archive_path.to_string_lossy(), "-C", &work_dir.to_string_lossy(), "."])
        .output()
        .await;
    let _ = std::fs::remove_dir_all(&work_dir);

    let size_bytes = std::fs::metadata(&archive_path).map(|m| m.len() as i64).unwrap_or(0);
    let mut detail = format!("本地归档: {}", archive_path.display());

    // Optional CloudFlare-ImgBed /upload
    if destination == "imgbed" || destination == "telegram" {
        if let Some(imgbed_url) = get_setting(&state.db, "imgbed_url").await.filter(|s| !s.trim().is_empty()) {
            if let Ok(bytes) = std::fs::read(&archive_path) {
                let part = reqwest::multipart::Part::bytes(bytes).file_name(archive_name.clone());
                let form = reqwest::multipart::Form::new().part("file", part);
                let mut req = state.http.post(format!("{}/upload", imgbed_url.trim_end_matches('/'))).multipart(form);
                if let Some(tok) = get_setting(&state.db, "imgbed_token").await.filter(|s| !s.trim().is_empty()) {
                    req = req.header("Authorization", format!("Bearer {tok}"));
                }
                if let Ok(resp) = req.send().await {
                    detail = format!("{detail} | ImgBed HTTP {}", resp.status());
                }
            }
        }
    }

    // Enforce retention count
    if let Ok(entries) = std::fs::read_dir(&backup_dir) {
        let mut files: Vec<_> = entries
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("cyanbox-backup-"))
            .collect();
        files.sort_by_key(|e| e.file_name());
        if files.len() > retention {
            for old in &files[..files.len() - retention] {
                let _ = std::fs::remove_file(old.path());
            }
        }
    }

    let bid = format!("bak-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    let now = Utc::now().to_rfc3339();
    let _ = sqlx::query(
        "INSERT INTO backups(id, kind, target, path, size_bytes, status, detail, created_at) VALUES(?, ?, ?, ?, ?, 'completed', ?, ?)",
    )
    .bind(&bid)
    .bind(&destination)
    .bind(&target)
    .bind(archive_path.to_string_lossy().as_ref())
    .bind(size_bytes)
    .bind(&detail)
    .bind(&now)
    .execute(&state.db)
    .await;

    Json(json!({ "ok": true, "id": bid, "path": archive_path.to_string_lossy(), "sizeBytes": size_bytes, "detail": detail })).into_response()
}

// ============================================================================
// [2.2] Native Config Disaster Recovery (isolated from WuYuan keys)
// ============================================================================
pub async fn export_recovery_bundle(auth: AuthContext, State(state): State<AppState>) -> Response {
    if !auth.is_super_admin() {
        return err_json(StatusCode::FORBIDDEN, "仅 SuperAdmin 可导出容灾配置包");
    }
    let tmp_dir = state.config.data_dir.join("tmp").join(format!("dr-{}", uuid::Uuid::new_v4().simple()));
    let _ = std::fs::create_dir_all(&tmp_dir);
    let db_src = state.config.data_dir.join("cyanbox.db");
    if db_src.is_file() {
        let _ = std::fs::copy(&db_src, tmp_dir.join("cyanbox.db"));
    }
    let home = std::env::var("HOME").map(std::path::PathBuf::from).unwrap_or_else(|_| state.config.data_dir.clone());
    let stacks_src = home.join(".cyanbox").join("stacks");
    if stacks_src.is_dir() {
        let _ = Command::new("cp").args(["-a", &stacks_src.to_string_lossy(), &tmp_dir.join("stacks").to_string_lossy()]).output().await;
    }
    let out_tar = state.config.data_dir.join("tmp").join("cyanbox-recovery.tar.gz");
    let _ = Command::new("tar")
        .args(["-czf", &out_tar.to_string_lossy(), "-C", &tmp_dir.to_string_lossy(), "."])
        .output()
        .await;
    let bytes = std::fs::read(&out_tar).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let _ = std::fs::remove_file(&out_tar);

    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/gzip"),
            (header::CONTENT_DISPOSITION, "attachment; filename=\"cyanbox-recovery.tar.gz\""),
        ],
        bytes,
    )
        .into_response()
}

pub async fn restore_recovery_bundle(
    auth: AuthContext,
    State(state): State<AppState>,
    body: axum::body::Bytes,
) -> Response {
    if !auth.is_super_admin() {
        return err_json(StatusCode::FORBIDDEN, "仅 SuperAdmin 可恢复容灾配置");
    }
    if body.is_empty() {
        return err_json(StatusCode::BAD_REQUEST, "上传内容为空");
    }
    let tmp_tar = state.config.data_dir.join("tmp").join(format!("restore-{}.tar.gz", uuid::Uuid::new_v4().simple()));
    let ext_dir = state.config.data_dir.join("tmp").join(format!("restore-ext-{}", uuid::Uuid::new_v4().simple()));
    let _ = std::fs::create_dir_all(&ext_dir);
    if let Err(e) = std::fs::write(&tmp_tar, &body) {
        return err_json(StatusCode::INTERNAL_SERVER_ERROR, format!("写入临时归档失败: {e}"));
    }
    let out = Command::new("tar")
        .args(["-xzf", &tmp_tar.to_string_lossy(), "-C", &ext_dir.to_string_lossy()])
        .output()
        .await;
    let _ = std::fs::remove_file(&tmp_tar);
    if !matches!(out, Ok(ref o) if o.status.success()) {
        let _ = std::fs::remove_dir_all(&ext_dir);
        return err_json(StatusCode::BAD_REQUEST, "解压容灾归档失败");
    }
    // Strictly restore stacks & cyanbox.db only (never touch commons/wuyuan keys)
    let home = std::env::var("HOME").map(std::path::PathBuf::from).unwrap_or_else(|_| state.config.data_dir.clone());
    if ext_dir.join("stacks").is_dir() {
        let _ = std::fs::create_dir_all(home.join(".cyanbox"));
        let _ = Command::new("cp").args(["-a", &ext_dir.join("stacks").to_string_lossy(), &home.join(".cyanbox").to_string_lossy()]).output().await;
    }
    let _ = std::fs::remove_dir_all(&ext_dir);
    state.emit_event("ok", "容灾恢复", "已从配置归档恢复编排与模板配置（无垣密钥已严格隔离）").await;
    Json(json!({ "ok": true, "message": "容灾配置已恢复" })).into_response()
}

// ============================================================================
// [2.3] PVE Lightweight Integration + WOL + Power/Cost
// ============================================================================
pub async fn list_pve_nodes(auth: AuthContext, State(state): State<AppState>) -> Response {
    if !auth.is_admin_or_above() {
        return err_json(StatusCode::FORBIDDEN, "需要管理员权限");
    }
    // Deduplicate pve_nodes by api_url, keeping the most recent entry
    let _ = sqlx::query(
        "DELETE FROM pve_nodes WHERE id NOT IN (SELECT id FROM pve_nodes p2 WHERE p2.api_url = pve_nodes.api_url ORDER BY p2.created_at DESC LIMIT 1)",
    )
    .execute(&state.db)
    .await;
    let rows: Vec<(String, String, String, String, String, String)> = sqlx::query_as(
        "SELECT id, name, api_url, token_id, node_name, created_at FROM pve_nodes ORDER BY created_at DESC",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    let list: Vec<Value> = rows
        .into_iter()
        .map(|r| json!({
            "id": r.0, "name": r.1, "apiUrl": r.2, "tokenId": r.3, "nodeName": r.4, "createdAt": r.5
        }))
        .collect();
    Json(json!({ "ok": true, "pveNodes": list })).into_response()
}

fn normalize_pve_token(raw_id: &str, raw_sec: &str) -> (String, String) {
    let tid = raw_id.trim();
    let tsec = raw_sec.trim();
    if let Some((id_part, sec_part)) = tid.split_once('=') {
        let id_clean = id_part.trim().to_string();
        let sec_clean = if tsec.is_empty() { sec_part.trim().to_string() } else { tsec.to_string() };
        (id_clean, sec_clean)
    } else {
        (tid.to_string(), tsec.to_string())
    }
}

pub async fn add_pve_node(
    auth: AuthContext,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    if !auth.is_super_admin() {
        return err_json(StatusCode::FORBIDDEN, "仅 SuperAdmin 可添加 PVE 节点");
    }
    let id = format!("pve-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    let name = v["name"].as_str().unwrap_or("pve-main");
    let api_url = v["apiUrl"].as_str().unwrap_or("").trim().trim_end_matches('/');
    let (token_id, token_secret) = normalize_pve_token(
        v["tokenId"].as_str().unwrap_or(""),
        v["tokenSecret"].as_str().unwrap_or(""),
    );
    let node_name = v["nodeName"].as_str().unwrap_or("pve").trim();
    if api_url.is_empty() || token_id.is_empty() || token_secret.is_empty() {
        return err_json(StatusCode::BAD_REQUEST, "缺少 PVE API URL / Token ID / Secret");
    }
    let now = Utc::now().to_rfc3339();
    let _ = sqlx::query(
        "INSERT INTO pve_nodes(id, name, api_url, token_id, token_secret, node_name, verify_tls, created_at) VALUES(?, ?, ?, ?, ?, ?, 0, ?)",
    )
    .bind(&id)
    .bind(name)
    .bind(api_url)
    .bind(&token_id)
    .bind(&token_secret)
    .bind(node_name)
    .bind(&now)
    .execute(&state.db)
    .await;
    Json(json!({ "ok": true, "id": id })).into_response()
}

pub async fn update_pve_node(
    auth: AuthContext,
    Path(id): Path<String>,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    if !auth.is_super_admin() {
        return err_json(StatusCode::FORBIDDEN, "仅 SuperAdmin 可更新 PVE 节点");
    }
    let (token_id, token_secret) = normalize_pve_token(
        v["tokenId"].as_str().unwrap_or(""),
        v["tokenSecret"].as_str().unwrap_or(""),
    );
    if token_id.is_empty() || token_secret.is_empty() {
        return err_json(StatusCode::BAD_REQUEST, "缺少 Token ID / Secret");
    }
    let _ = sqlx::query("UPDATE pve_nodes SET token_id = ?, token_secret = ? WHERE id = ?")
        .bind(&token_id)
        .bind(&token_secret)
        .bind(&id)
        .execute(&state.db)
        .await;
    Json(json!({ "ok": true })).into_response()
}

pub async fn delete_pve_node(
    auth: AuthContext,
    Path(id): Path<String>,
    State(state): State<AppState>,
) -> Response {
    if !auth.is_super_admin() {
        return err_json(StatusCode::FORBIDDEN, "需要 SuperAdmin 权限");
    }
    let _ = sqlx::query("DELETE FROM pve_nodes WHERE id = ?").bind(&id).execute(&state.db).await;
    Json(json!({ "ok": true })).into_response()
}

pub async fn pve_list_resources(
    auth: AuthContext,
    Path(id): Path<String>,
    State(state): State<AppState>,
) -> Response {
    if !auth.is_admin_or_above() {
        return err_json(StatusCode::FORBIDDEN, "需要管理员权限");
    }
    let row: Option<(String, String, String, String)> = sqlx::query_as(
        "SELECT api_url, token_id, token_secret, node_name FROM pve_nodes WHERE id = ?",
    )
    .bind(&id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();
    let Some((api_url, tok_id, tok_sec, node)) = row else {
        return err_json(StatusCode::NOT_FOUND, "未找到 PVE 节点");
    };
    let client = reqwest::Client::builder()
        .danger_accept_invalid_certs(true)
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap_or_default();
    let auth_hdr = format!("PVEAPIToken={tok_id}={tok_sec}");
    let qemu: Value = match client
        .get(format!("{api_url}/api2/json/nodes/{node}/qemu"))
        .header("Authorization", &auth_hdr)
        .send()
        .await
    {
        Ok(r) => r.json().await.unwrap_or(json!({})),
        Err(_) => json!({}),
    };
    let lxc: Value = match client
        .get(format!("{api_url}/api2/json/nodes/{node}/lxc"))
        .header("Authorization", &auth_hdr)
        .send()
        .await
    {
        Ok(r) => r.json().await.unwrap_or(json!({})),
        Err(_) => json!({}),
    };
    Json(json!({
        "ok": true,
        "node": node,
        "apiUrl": api_url,
        "qemu": qemu["data"].as_array().cloned().unwrap_or_default(),
        "lxc": lxc["data"].as_array().cloned().unwrap_or_default(),
    }))
    .into_response()
}

pub async fn pve_vm_action(
    auth: AuthContext,
    Path(id): Path<String>,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    if !auth.is_super_admin() {
        return err_json(StatusCode::FORBIDDEN, "仅 SuperAdmin 可操作 PVE");
    }
    let row: Option<(String, String, String, String)> = sqlx::query_as(
        "SELECT api_url, token_id, token_secret, node_name FROM pve_nodes WHERE id = ?",
    )
    .bind(&id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();
    let Some((api_url, tok_id, tok_sec, node)) = row else {
        return err_json(StatusCode::NOT_FOUND, "未找到 PVE 节点");
    };
    let kind = v["kind"].as_str().unwrap_or("qemu"); // qemu | lxc
    let vmid = v["vmid"].as_u64().unwrap_or(0);
    let action = v["action"].as_str().unwrap_or("start"); // start | stop | suspend | snapshot | rollback
    let client = reqwest::Client::builder()
        .danger_accept_invalid_certs(true)
        .timeout(Duration::from_secs(15))
        .build()
        .unwrap_or_default();
    let auth_hdr = format!("PVEAPIToken={tok_id}={tok_sec}");
    let url = match action {
        "snapshot" => format!("{api_url}/api2/json/nodes/{node}/{kind}/{vmid}/snapshot"),
        "rollback" => {
            let snap = v["snapname"].as_str().unwrap_or("snap1");
            format!("{api_url}/api2/json/nodes/{node}/{kind}/{vmid}/snapshot/{snap}/rollback")
        }
        other => format!("{api_url}/api2/json/nodes/{node}/{kind}/{vmid}/status/{other}"),
    };
    let mut req = client.post(&url).header("Authorization", &auth_hdr);
    if action == "snapshot" {
        let snap = v["snapname"].as_str().unwrap_or("cyanbox_snap");
        req = req
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(format!("snapname={}", urlencoding::encode(snap)));
    }
    match req.send().await {
        Ok(r) => {
            let ok = r.status().is_success();
            let body: Value = r.json().await.unwrap_or(json!({}));
            Json(json!({ "ok": ok, "result": body })).into_response()
        }
        Err(e) => err_json(StatusCode::BAD_GATEWAY, format!("PVE 请求失败: {e}")),
    }
}

pub async fn pve_cluster_instances(auth: AuthContext, State(state): State<AppState>) -> Response {
    if !auth.is_admin_or_above() {
        return err_json(StatusCode::FORBIDDEN, "需要管理员权限");
    }
    let nodes: Vec<(String, String, String, String, String, String)> = sqlx::query_as(
        "SELECT id, name, api_url, token_id, token_secret, node_name FROM pve_nodes ORDER BY created_at DESC",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let client = reqwest::Client::builder()
        .danger_accept_invalid_certs(true)
        .timeout(Duration::from_secs(6))
        .build()
        .unwrap_or_default();

    let mut groups = Vec::new();
    let mut errors = Vec::new();
    for (pid, pname, api_url_raw, tok_id_raw, tok_sec_raw, default_node) in nodes {
        let api_url = api_url_raw.trim().trim_end_matches('/').to_string();
        let (tok_id, tok_sec) = normalize_pve_token(&tok_id_raw, &tok_sec_raw);
        let auth_hdr = format!("PVEAPIToken={tok_id}={tok_sec}");
        let mut pve_error: Option<String> = None;
        let res_val: Value = match client
            .get(format!("{api_url}/api2/json/cluster/resources"))
            .header("Authorization", &auth_hdr)
            .send()
            .await
        {
            Ok(r) => {
                let st = r.status();
                if !st.is_success() {
                    let body_txt = r.text().await.unwrap_or_default();
                    let hint = if st.as_u16() == 401 {
                        "（请在 PVE 宿主机执行: pveum user token add root@pam cyanbox --privsep=0）"
                    } else {
                        ""
                    };
                    let msg = format!("PVE {pname} ({api_url}) 认证/请求失败 HTTP {}{hint}: {}", st.as_u16(), body_txt.chars().take(160).collect::<String>());
                    pve_error = Some(msg.clone());
                    errors.push(msg);
                    json!({})
                } else {
                    r.json().await.unwrap_or(json!({}))
                }
            }
            Err(e) => {
                let msg = format!("PVE {pname} ({api_url}) 连接失败: {e}");
                pve_error = Some(msg.clone());
                errors.push(msg);
                json!({})
            }
        };
        let mut items = Vec::new();
        if let Some(arr) = res_val["data"].as_array() {
            for r in arr {
                let rtype = r["type"].as_str().unwrap_or("");
                if rtype != "qemu" && rtype != "lxc" {
                    continue;
                }
                let vmid = r["vmid"].as_u64().unwrap_or(0);
                let node = r["node"].as_str().unwrap_or(&default_node);
                let name = r["name"].as_str().unwrap_or("").to_string();
                let status = r["status"].as_str().unwrap_or("unknown");
                let mut ip = String::new();
                if rtype == "qemu" && status == "running" {
                    if let Ok(Ok(ar)) = tokio::time::timeout(
                        Duration::from_millis(1200),
                        client
                            .get(format!("{api_url}/api2/json/nodes/{node}/qemu/{vmid}/agent/network-get-interfaces"))
                            .header("Authorization", &auth_hdr)
                            .send(),
                    )
                    .await
                    {
                        if let Ok(aj) = ar.json::<Value>().await {
                            if let Some(ifaces) = aj["data"]["result"].as_array() {
                                'outer: for iface in ifaces {
                                    if let Some(addrs) = iface["ip-addresses"].as_array() {
                                        for a in addrs {
                                            if a["ip-address-type"].as_str() == Some("ipv4") {
                                                let s = a["ip-address"].as_str().unwrap_or("");
                                                if !s.is_empty() && !s.starts_with("127.") {
                                                    ip = s.to_string();
                                                    break 'outer;
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                items.push(json!({
                    "id": format!("pve-{pid}-{rtype}-{vmid}"),
                    "pveId": pid,
                    "pveName": pname,
                    "pveNode": node,
                    "vmid": vmid,
                    "kind": rtype,
                    "name": if name.is_empty() { format!("{rtype}-{vmid}") } else { name },
                    "status": status,
                    "ip": ip,
                    "vcpu": r["maxcpu"].as_u64().unwrap_or(1),
                    "ramGiB": ((r["maxmem"].as_f64().unwrap_or(0.0) / 1073741824.0) * 10.0).round() / 10.0,
                    "diskGiB": ((r["maxdisk"].as_f64().unwrap_or(0.0) / 1073741824.0) * 10.0).round() / 10.0,
                    "consoleUrl": format!("{api_url}/?console={}&novnc=1&vmid={vmid}&node={node}", if rtype == "lxc" { "lxc" } else { "kvm" }),
                    "termUrl": format!("{api_url}/?console={}&xtermjs=1&vmid={vmid}&node={node}", if rtype == "lxc" { "lxc" } else { "kvm" }),
                }));
            }
        }
        groups.push(json!({
            "pveId": pid,
            "pveName": pname,
            "apiUrl": api_url,
            "error": pve_error,
            "instances": items
        }));
    }
    Json(json!({ "ok": true, "pveGroups": groups, "errors": errors })).into_response()
}

pub async fn pve_install_cyanbox_node(
    auth: AuthContext,
    Path(id): Path<String>,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    if !auth.is_super_admin() {
        return err_json(StatusCode::FORBIDDEN, "仅 SuperAdmin 可执行一键安装节点");
    }
    let row: Option<(String, String, String, String)> = sqlx::query_as(
        "SELECT api_url, token_id, token_secret, node_name FROM pve_nodes WHERE id = ?",
    )
    .bind(&id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();
    let Some((api_url, tok_id, tok_sec, default_node)) = row else {
        return err_json(StatusCode::NOT_FOUND, "未找到 PVE 节点");
    };
    let node = v["pveNode"].as_str().unwrap_or(&default_node);
    let vmid = v["vmid"].as_u64().unwrap_or(0);
    let hub_url = v["hubUrl"].as_str().unwrap_or(&state.config.hub_url);
    let install_cmd = format!(
        "curl -fsSL https://get.cyanbox.cloud/install.sh | bash -s -- --mode=admin --hub-url={hub_url}"
    );
    let client = reqwest::Client::builder()
        .danger_accept_invalid_certs(true)
        .timeout(Duration::from_secs(15))
        .build()
        .unwrap_or_default();
    let auth_hdr = format!("PVEAPIToken={tok_id}={tok_sec}");
    let url = format!("{api_url}/api2/json/nodes/{node}/qemu/{vmid}/agent/exec");
    match client
        .post(&url)
        .header("Authorization", &auth_hdr)
        .json(&json!({ "command": ["/bin/sh", "-c", install_cmd] }))
        .send()
        .await
    {
        Ok(r) => {
            let ok = r.status().is_success();
            let body: Value = r.json().await.unwrap_or(json!({}));
            Json(json!({ "ok": ok, "result": body, "command": install_cmd })).into_response()
        }
        Err(e) => err_json(StatusCode::BAD_GATEWAY, format!("QEMU Guest Agent 执行失败: {e}")),
    }
}

pub async fn send_wol_packet(auth: AuthContext, Json(v): Json<Value>) -> Response {
    if !auth.is_admin_or_above() {
        return err_json(StatusCode::FORBIDDEN, "需要管理员权限");
    }
    let mac_str = v["mac"].as_str().unwrap_or("").trim();
    let hex_clean: String = mac_str.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex_clean.len() != 12 {
        return err_json(StatusCode::BAD_REQUEST, "无效的 MAC 地址");
    }
    let mut mac = [0u8; 6];
    for i in 0..6 {
        mac[i] = u8::from_str_radix(&hex_clean[i * 2..i * 2 + 2], 16).unwrap_or(0);
    }
    let mut pkt = vec![0xFFu8; 6];
    for _ in 0..16 {
        pkt.extend_from_slice(&mac);
    }
    let bcast = v["broadcast"].as_str().unwrap_or("255.255.255.255:9");
    match UdpSocket::bind("0.0.0.0:0") {
        Ok(sock) => {
            let _ = sock.set_broadcast(true);
            match sock.send_to(&pkt, bcast) {
                Ok(_) => Json(json!({ "ok": true, "mac": mac_str, "broadcast": bcast })).into_response(),
                Err(e) => err_json(StatusCode::BAD_GATEWAY, format!("发送 WOL 失败: {e}")),
            }
        }
        Err(e) => err_json(StatusCode::INTERNAL_SERVER_ERROR, format!("UDP Socket 失败: {e}")),
    }
}

pub async fn get_power_cost_stats(State(state): State<AppState>) -> Response {
    let mut gpu_watts = 0.0_f64;
    if let Ok(out) = Command::new("nvidia-smi")
        .args(["--query-gpu=power.draw", "--format=csv,noheader,nounits"])
        .output()
        .await
    {
        if out.status.success() {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                if let Ok(w) = line.trim().parse::<f64>() {
                    gpu_watts += w;
                }
            }
        }
    }
    let snap = crate::ops::collect_system_snapshot(&state);
    let local_base_watts = snap["powerWatts"].as_f64().unwrap_or(25.0);
    // Account for 85% PSU efficiency: wall_watts = (cpu_sys + gpu) / 0.85
    let local_watts = ((local_base_watts + gpu_watts) / 0.85).round();
    let kwh_price = get_setting(&state.db, "electricity_price_cny")
        .await
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.60);

    let mut nodes_out = vec![json!({
        "nodeId": state.config.node_id,
        "name": state.config.node_name,
        "watts": local_watts,
        "gpuWatts": gpu_watts,
        "monthlyKwh": ((local_watts * 24.0 * 30.0 / 1000.0) * 10.0).round() / 10.0,
        "monthlyCostCny": ((local_watts * 24.0 * 30.0 / 1000.0) * kwh_price * 100.0).round() / 100.0,
    })];
    let mut total_watts = local_watts;

    let remote_rows: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT node_id, name, meta_json FROM cluster_nodes WHERE node_id != ?",
    )
    .bind(&state.config.node_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    for (nid, nname, meta_json) in remote_rows {
        let meta = serde_json::from_str::<Value>(&meta_json).unwrap_or(json!({}));
        let cpu_pct = meta["cpuPct"].as_f64().unwrap_or(0.0);
        let r_gpu_w = meta["gpuWatts"].as_f64().unwrap_or(0.0);
        let w = meta["powerWatts"]
            .as_f64()
            .map(|pw| ((pw + r_gpu_w) / 0.85).round())
            .unwrap_or_else(|| ((18.0 + cpu_pct * 0.45 + r_gpu_w) / 0.85).round());
        let mk = (w * 24.0 * 30.0 / 1000.0 * 10.0).round() / 10.0;
        let mc = ((w * 24.0 * 30.0 / 1000.0) * kwh_price * 100.0).round() / 100.0;
        total_watts += w;
        nodes_out.push(json!({
            "nodeId": nid,
            "name": nname,
            "watts": w,
            "gpuWatts": 0.0,
            "monthlyKwh": mk,
            "monthlyCostCny": mc,
        }));
    }

    let monthly_kwh = total_watts * 24.0 * 30.0 / 1000.0;
    let monthly_cost_cny = (monthly_kwh * kwh_price * 100.0).round() / 100.0;
    Json(json!({
        "ok": true,
        "gpuWatts": gpu_watts,
        "totalWatts": total_watts.round(),
        "kwhPriceCny": kwh_price,
        "monthlyKwh": (monthly_kwh * 10.0).round() / 10.0,
        "monthlyCostCny": monthly_cost_cny,
        "nodes": nodes_out,
    }))
    .into_response()
}

pub async fn get_docker_daemon_config(auth: AuthContext) -> Response {
    if !auth.is_admin_or_above() {
        return err_json(StatusCode::FORBIDDEN, "需要管理员权限");
    }
    let raw = tokio::fs::read_to_string("/etc/docker/daemon.json").await.unwrap_or_else(|_| "{}".to_string());
    let val: Value = serde_json::from_str(&raw).unwrap_or(json!({}));
    let data_root = val["data-root"].as_str().unwrap_or("/var/lib/docker");
    let mirrors = val["registry-mirrors"].as_array().cloned().unwrap_or_default();
    Json(json!({
        "ok": true,
        "dataRoot": data_root,
        "registryMirrors": mirrors,
        "presets": [
            "https://docker.1ms.run",
            "https://docker.xuanyuan.me",
            "https://docker.m.daocloud.io",
            "https://docker-0.unsee.tech"
        ]
    }))
    .into_response()
}

pub async fn set_docker_daemon_config(auth: AuthContext, Json(v): Json<Value>) -> Response {
    if !auth.is_admin_or_above() {
        return err_json(StatusCode::FORBIDDEN, "需要管理员权限");
    }
    let raw = tokio::fs::read_to_string("/etc/docker/daemon.json").await.unwrap_or_else(|_| "{}".to_string());
    let mut cfg: Value = serde_json::from_str(&raw).unwrap_or(json!({}));
    if let Some(obj) = cfg.as_object_mut() {
        if let Some(dr) = v["dataRoot"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
            let _ = tokio::fs::create_dir_all(dr).await;
            obj.insert("data-root".to_string(), json!(dr));
        }
        if let Some(ms) = v["registryMirrors"].as_array() {
            obj.insert("registry-mirrors".to_string(), Value::Array(ms.clone()));
        }
    }
    let serialized = serde_json::to_string_pretty(&cfg).unwrap_or_else(|_| "{}".to_string());
    let mut written = tokio::fs::write("/etc/docker/daemon.json", &serialized).await.is_ok();
    if !written {
        if let Ok(mut child) = Command::new("sudo")
            .args(["-n", "tee", "/etc/docker/daemon.json"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut sin) = child.stdin.take() {
                use tokio::io::AsyncWriteExt;
                let _ = sin.write_all(serialized.as_bytes()).await;
                let _ = sin.shutdown().await;
            }
            if let Ok(st) = child.wait().await {
                written = st.success();
            }
        }
    }
    if !written {
        let b64 = base64::engine::general_purpose::STANDARD.encode(serialized.as_bytes());
        let cmd_hint = format!("echo '{b64}' | base64 -d | sudo tee /etc/docker/daemon.json && sudo systemctl reload-or-restart docker");
        return Json(json!({
            "ok": false,
            "requiresElevation": true,
            "manualCommand": cmd_hint,
            "message": format!("需要管理员权限写入 /etc/docker/daemon.json，请在终端执行: {cmd_hint}")
        })).into_response();
    }
    let restart = Command::new("systemctl").args(["reload-or-restart", "docker"]).output().await;
    let ok_restart = if matches!(restart, Ok(ref o) if o.status.success()) {
        true
    } else {
        matches!(Command::new("sudo").args(["-n", "systemctl", "reload-or-restart", "docker"]).output().await, Ok(ref o) if o.status.success())
    };
    Json(json!({ "ok": ok_restart, "message": if ok_restart { "Docker 配置已保存并重载" } else { "配置已写入，请手动执行: sudo systemctl reload-or-restart docker" } })).into_response()
}

pub async fn docker_prune_unused(auth: AuthContext) -> Response {
    if !auth.is_admin_or_above() {
        return err_json(StatusCode::FORBIDDEN, "需要管理员权限");
    }
    let net_out = Command::new("docker").args(["network", "prune", "-f"]).output().await;
    let img_out = Command::new("docker").args(["image", "prune", "-f"]).output().await;
    let net_msg = net_out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    let img_msg = img_out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    Json(json!({ "ok": true, "networks": net_msg, "images": img_msg })).into_response()
}

pub async fn docker_mirror_speedtest(auth: AuthContext, State(state): State<AppState>) -> Response {
    if !auth.is_admin_or_above() {
        return err_json(StatusCode::FORBIDDEN, "需要管理员权限");
    }
    let mirrors = [
        "https://docker.1ms.run",
        "https://docker.xuanyuan.me",
        "https://docker.m.daocloud.io",
        "https://docker-0.unsee.tech",
    ];
    let mut results = Vec::new();
    for url in mirrors {
        let t0 = std::time::Instant::now();
        let res = tokio::time::timeout(
            Duration::from_secs(4),
            state.http.get(format!("{url}/v2/")).send(),
        )
        .await;
        let ms = t0.elapsed().as_millis() as u64;
        let ok = matches!(res, Ok(Ok(_)));
        results.push(json!({ "url": url, "latencyMs": ms, "ok": ok }));
    }
    Json(json!({ "ok": true, "results": results })).into_response()
}

// ============================================================================
// [2.5] On-Demand Scale-to-Zero
// ============================================================================
pub async fn set_scale_to_zero(
    auth: AuthContext,
    Path(name): Path<String>,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    let Ok(Some(inst)) = get_instance_by_name(&state, &name).await else {
        return err_json(StatusCode::NOT_FOUND, "实例不存在");
    };
    if !auth.can_access_tenant(&inst.tenant_id) {
        return err_json(StatusCode::FORBIDDEN, "无权操作");
    }
    let enabled = if v["enabled"].as_bool().unwrap_or(true) { 1 } else { 0 };
    let idle_secs = v["idleTimeoutSecs"].as_i64().unwrap_or(300).max(30);
    let now = Utc::now().to_rfc3339();
    let _ = sqlx::query("UPDATE instances SET scale_to_zero = ?, idle_timeout_secs = ?, last_active_at = ? WHERE id = ?")
        .bind(enabled)
        .bind(idle_secs)
        .bind(&now)
        .bind(&inst.id)
        .execute(&state.db)
        .await;
    Json(json!({ "ok": true, "scaleToZero": enabled != 0, "idleTimeoutSecs": idle_secs })).into_response()
}

pub async fn wake_or_proxy_instance(
    Path(name): Path<String>,
    State(state): State<AppState>,
) -> Response {
    let Ok(Some(inst)) = get_instance_by_name(&state, &name).await else {
        return err_json(StatusCode::NOT_FOUND, "实例不存在");
    };
    let now = Utc::now().to_rfc3339();
    let _ = sqlx::query("UPDATE instances SET last_active_at = ? WHERE id = ?")
        .bind(&now)
        .bind(&inst.id)
        .execute(&state.db)
        .await;

    if inst.status != "running" {
        let st = state.clone();
        let iname = inst.name.clone();
        tokio::spawn(async move {
            let _ = instance_lifecycle_action(&st, &iname, "start").await;
        });
        return Html(format!(
            "<!doctype html><meta charset=\"utf-8\"><meta http-equiv=\"refresh\" content=\"2\"><title>唤醒中 · {}</title><body style=\"background:#05080b;color:#e4e4e7;font-family:monospace;display:flex;align-items:center;justify-content:center;height:100vh;margin:0\"><div style=\"text-align:center\"><h2>⚡ 实例 {} 正在按需唤醒中...</h2><p>Scale-to-Zero 正在拉起容器/微虚机，页面每 2 秒自动刷新</p></div></body>",
            inst.name, inst.name
        ))
        .into_response();
    }
    let port = if inst.primary_port > 0 { inst.primary_port } else { 8080 };
    let target = format!("http://127.0.0.1:{port}/");
    match state.http.get(&target).timeout(Duration::from_secs(5)).send().await {
        Ok(resp) => {
            let status = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::OK);
            let body = resp.bytes().await.unwrap_or_default();
            (status, body).into_response()
        }
        Err(_) => Html(format!(
            "<!doctype html><meta charset=\"utf-8\"><meta http-equiv=\"refresh\" content=\"2\"><title>服务启动中 · {}</title><body style=\"background:#05080b;color:#e4e4e7;font-family:monospace;padding:40px\"><h3>实例 {} 已启动，等待端口 {port} 就绪...</h3></body>",
            inst.name, inst.name
        ))
        .into_response(),
    }
}

// ============================================================================
// [2.6] Homepage One-Click "一次性安全屋"
// ============================================================================
pub async fn launch_safehouse(State(state): State<AppState>, Json(v): Json<Value>) -> Response {
    let mode = v["mode"].as_str().unwrap_or("browser"); // browser | dwm | redroid
    let (tpl, kind, img) = match mode {
        "redroid" => ("redroid", "container", Some("redroid/redroid:13.0.0-latest")),
        "dwm" => ("dwm", "microvm", None),
        _ => ("chromium", "microvm", None),
    };
    let name = format!("safe-{}", &uuid::Uuid::new_v4().simple().to_string()[..6]);
    let expires_at = (Utc::now() + chrono::Duration::minutes(30)).to_rfc3339();
    match create_and_start_instance(&state, &name, tpl, Some(kind), img, "default", vec![]).await {
        Ok(inst) => {
            let _ = sqlx::query("UPDATE instances SET ephemeral = 1, expires_at = ? WHERE id = ?")
                .bind(&expires_at)
                .bind(&inst.id)
                .execute(&state.db)
                .await;
            let vnc_url = format!("/vnc.html?path=/api/v1/instances/{}/vnc/ws&autoconnect=1", inst.name);
            Json(json!({
                "ok": true,
                "instance": inst,
                "vncUrl": vnc_url,
                "expiresAt": expires_at
            }))
            .into_response()
        }
        Err(e) => err_json(StatusCode::BAD_GATEWAY, format!("一次性安全屋拉起失败: {e}")),
    }
}

// ============================================================================
// [2.4] & [2.7] Alipay Webhook + Redeem Codes + Auto-Reclaim Loop
// ============================================================================
pub async fn alipay_notify_webhook(
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    if let Some(expected) = get_setting(&state.db, "alipay_webhook_secret").await.filter(|s| !s.trim().is_empty()) {
        let provided = headers
            .get("x-webhook-secret")
            .and_then(|x| x.to_str().ok())
            .or_else(|| headers.get(header::AUTHORIZATION).and_then(|x| x.to_str().ok()).and_then(|s| s.strip_prefix("Bearer ")))
            .unwrap_or("");
        if provided != expected {
            return err_json(StatusCode::UNAUTHORIZED, "Webhook 密钥校验失败");
        }
    }

    let amount_cents = v["amountCents"]
        .as_i64()
        .or_else(|| v["amountCents"].as_str().and_then(|s| s.trim().parse::<i64>().ok()))
        .or_else(|| v["amount"].as_f64().map(|f| (f * 100.0).round() as i64))
        .or_else(|| v["amount"].as_str().and_then(|s| s.trim().parse::<f64>().ok()).map(|f| (f * 100.0).round() as i64))
        .unwrap_or(0);
    if amount_cents <= 0 {
        return err_json(StatusCode::BAD_REQUEST, "无效收款金额");
    }

    let pay_matched: Option<(String, String)> = sqlx::query_as(
        "SELECT id, lease_id FROM storefront_payments WHERE status = 'PENDING_PAYMENT' AND amount_cents = ? ORDER BY created_at DESC LIMIT 1",
    )
    .bind(amount_cents)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();

    let Some((pay_id, lease_id)) = pay_matched else {
        return err_json(StatusCode::NOT_FOUND, format!("未匹配到金额 {amount_cents} 分的待支付订单"));
    };

    let _ = sqlx::query("UPDATE storefront_payments SET status = 'PAID', raw_payload = ? WHERE id = ?")
        .bind(v.to_string())
        .bind(&pay_id)
        .execute(&state.db)
        .await;

    if !lease_id.is_empty() {
        let _ = sqlx::query("UPDATE storefront_leases SET status = 'REVIEW' WHERE id = ?")
            .bind(&lease_id)
            .execute(&state.db)
            .await;
    }

    state
        .emit_event("ok", "收款", format!("支付宝到账 {} 元 -> 支付单 {pay_id} 已标记 PAID", amount_cents as f64 / 100.0))
        .await;

    Json(json!({ "ok": true, "paymentId": pay_id, "leaseId": lease_id, "status": "PAID" })).into_response()
}

pub async fn list_redeem_codes(auth: AuthContext, State(state): State<AppState>) -> Response {
    if !auth.is_super_admin() {
        return err_json(StatusCode::FORBIDDEN, "需要 SuperAdmin 权限");
    }
    let rows: Vec<(String, String, i64, i64, i64, String, String)> = sqlx::query_as(
        "SELECT code, plan_id, duration_hours, max_uses, used_count, expires_at, created_at FROM redeem_codes ORDER BY created_at DESC",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    let list: Vec<Value> = rows
        .into_iter()
        .map(|r| json!({
            "code": r.0, "planId": r.1, "durationHours": r.2, "maxUses": r.3,
            "usedCount": r.4, "expiresAt": r.5, "createdAt": r.6
        }))
        .collect();
    Json(json!({ "ok": true, "codes": list })).into_response()
}

pub async fn create_redeem_code(
    auth: AuthContext,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    if !auth.is_super_admin() {
        return err_json(StatusCode::FORBIDDEN, "需要 SuperAdmin 权限");
    }
    let code = v["code"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("CB-{}", &uuid::Uuid::new_v4().simple().to_string()[..8].to_uppercase()));
    let plan_id = v["planId"].as_str().unwrap_or("trial");
    let duration_hours = v["durationHours"].as_i64().unwrap_or(24).max(1);
    let max_uses = v["maxUses"].as_i64().unwrap_or(1).max(1);
    let now = Utc::now().to_rfc3339();
    let _ = sqlx::query(
        "INSERT INTO redeem_codes(code, plan_id, duration_hours, max_uses, used_count, expires_at, created_at) VALUES(?, ?, ?, ?, 0, '', ?) ON CONFLICT(code) DO UPDATE SET duration_hours=excluded.duration_hours, max_uses=excluded.max_uses",
    )
    .bind(&code)
    .bind(plan_id)
    .bind(duration_hours)
    .bind(max_uses)
    .bind(&now)
    .execute(&state.db)
    .await;
    Json(json!({ "ok": true, "code": code, "planId": plan_id, "durationHours": duration_hours })).into_response()
}

pub fn spawn_background_reapers(state: AppState) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(30));
        loop {
            ticker.tick().await;
            let now = Utc::now();

            // 1. Scale-to-Zero idle reaper
            let s2z_rows: Vec<(String, String, i64, String)> = sqlx::query_as(
                "SELECT id, name, idle_timeout_secs, last_active_at FROM instances WHERE scale_to_zero = 1 AND status = 'running'",
            )
            .fetch_all(&state.db)
            .await
            .unwrap_or_default();
            for (_id, name, timeout_s, last_act) in s2z_rows {
                if let Ok(dt) = DateTime::parse_from_rfc3339(&last_act) {
                    if (now - dt.with_timezone(&Utc)).num_seconds() >= timeout_s {
                        let _ = instance_lifecycle_action(&state, &name, "stop").await;
                    }
                }
            }

            // 2. Ephemeral Safehouse & Trial Lease expiry reaper
            let exp_insts: Vec<(String, String, String)> = sqlx::query_as(
                "SELECT id, name, expires_at FROM instances WHERE ephemeral = 1 AND expires_at != ''",
            )
            .fetch_all(&state.db)
            .await
            .unwrap_or_default();
            for (_id, name, exp) in exp_insts {
                if let Ok(dt) = DateTime::parse_from_rfc3339(&exp) {
                    if now >= dt.with_timezone(&Utc) {
                        let _ = delete_instance_by_name(&state, &name).await;
                    }
                }
            }

            // 3. Storefront lease expiry -> snapshot archive + release
            let exp_leases: Vec<(String, String, String, String)> = sqlx::query_as(
                "SELECT id, instance_id, prefix, expires_at FROM storefront_leases WHERE status IN ('ACTIVE', 'REVIEW') AND expires_at != ''",
            )
            .fetch_all(&state.db)
            .await
            .unwrap_or_default();
            for (lid, iid, prefix, exp) in exp_leases {
                if let Ok(dt) = DateTime::parse_from_rfc3339(&exp) {
                    if now >= dt.with_timezone(&Utc) {
                        let _ = create_cow_snapshot(&state, &iid, Some(&format!("expire-{prefix}"))).await;
                        let _ = instance_lifecycle_action(&state, &iid, "stop").await;
                        let _ = sqlx::query("UPDATE storefront_leases SET status = 'EXPIRED' WHERE id = ?")
                            .bind(&lid)
                            .execute(&state.db)
                            .await;
                        state.emit_event("warn", "到期回收", format!("试用/租期 {prefix} 已到期，已自动快照归档并释放算力")).await;
                    }
                }
            }
        }
    });
}
