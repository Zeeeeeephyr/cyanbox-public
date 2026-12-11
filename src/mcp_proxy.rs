use std::convert::Infallible;
use std::process::Stdio;
use std::time::Duration;

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    Json,
};
use base64::Engine;
use chrono::Utc;
use futures_util::stream;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use crate::auth::AuthContext;
use crate::compute::get_instance_by_name;
use crate::state::AppState;

fn err_json(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(json!({ "ok": false, "error": msg.into() }))).into_response()
}

fn derive_key(secret: &str) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"cyanbox-secret-key-v1:");
    h.update(secret.as_bytes());
    h.finalize().into()
}

pub fn encrypt_secret(master: &str, plaintext: &str) -> String {
    let key = derive_key(master);
    let data = plaintext.as_bytes();
    let mut out = Vec::with_capacity(data.len());
    for (i, b) in data.iter().enumerate() {
        out.push(b ^ key[i % key.len()]);
    }
    base64::engine::general_purpose::STANDARD.encode(out)
}

pub fn decrypt_secret(master: &str, ciphertext: &str) -> Option<String> {
    let key = derive_key(master);
    let raw = base64::engine::general_purpose::STANDARD.decode(ciphertext.trim()).ok()?;
    let mut out = Vec::with_capacity(raw.len());
    for (i, b) in raw.iter().enumerate() {
        out.push(b ^ key[i % key.len()]);
    }
    String::from_utf8(out).ok()
}

async fn exec_in_instance(
    state: &AppState,
    inst_name: &str,
    engine: &str,
    cmd_str: &str,
    stdin_bytes: Option<&[u8]>,
) -> anyhow::Result<(i32, String, String)> {
    let cname = format!("cyanbox-{inst_name}");
    let mut cmd = if engine == "a3s-box" {
        let (a3s_bin, a3s_dir) = crate::supervisor::resolve_sidecar_binary("a3s-box")
            .ok_or_else(|| anyhow::anyhow!("未找到 a3s-box 侧车二进制"))?;
        let mut c = Command::new(&a3s_bin);
        if let Some(dir) = a3s_dir {
            let d = dir.to_string_lossy().to_string();
            c.env("PATH", format!("{d}:{}", std::env::var("PATH").unwrap_or_default()));
            #[cfg(target_os = "linux")]
            c.env("LD_LIBRARY_PATH", format!("{d}:{}", std::env::var("LD_LIBRARY_PATH").unwrap_or_default()));
        }
        c.args(["exec", "-i", &cname, "--", "sh", "-lc", cmd_str]);
        c
    } else {
        let mut c = Command::new("docker");
        if stdin_bytes.is_some() {
            c.args(["exec", "-i", &cname, "--", "sh", "-lc", cmd_str]);
        } else {
            c.args(["exec", &cname, "sh", "-lc", cmd_str]);
        }
        c
    };

    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    if stdin_bytes.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }

    let mut child = cmd.spawn()?;
    if let Some(bytes) = stdin_bytes {
        if let Some(mut sin) = child.stdin.take() {
            let _ = sin.write_all(bytes).await;
            let _ = sin.shutdown().await;
        }
    }
    let out = tokio::time::timeout(Duration::from_secs(30), child.wait_with_output()).await??;
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    crate::logging::log_event(
        "host_exec",
        if code == 0 { "info" } else { "warn" },
        json!({ "instance": inst_name, "engine": engine, "cmd": cmd_str, "exit_code": code }),
    );
    Ok((code, stdout, stderr))
}

#[derive(Deserialize, serde::Serialize)]
pub struct ExecReq {
    pub cmd: String,
    pub workdir: Option<String>,
}

pub async fn instance_exec_api(
    auth: AuthContext,
    Path(id): Path<String>,
    State(state): State<AppState>,
    Json(req): Json<ExecReq>,
) -> Response {
    if auth.is_super_admin() {
        if let Some((_, ep)) = crate::routes::resolve_remote_for_instance(&state, &id, None).await {
            let url = format!("{}/api/v1/instances/{}/exec", ep.trim_end_matches('/'), urlencoding::encode(&id));
            if let Ok(resp) = state.http.post(&url).json(&req).send().await {
                if let Ok(v) = resp.json::<Value>().await {
                    return Json(v).into_response();
                }
            }
            return err_json(StatusCode::BAD_GATEWAY, "远端节点命令执行代理失败");
        }
    }
    let Ok(Some(inst)) = get_instance_by_name(&state, &id).await else {
        return err_json(StatusCode::NOT_FOUND, "实例不存在");
    };
    if !auth.can_access_tenant(&inst.tenant_id) {
        return err_json(StatusCode::FORBIDDEN, "无权执行该实例命令");
    }
    let full_cmd = if let Some(wd) = req.workdir.as_deref().filter(|s| !s.trim().is_empty()) {
        format!("cd '{}' && {}", wd.replace('\'', "'\\''"), req.cmd)
    } else {
        req.cmd.clone()
    };
    match exec_in_instance(&state, &inst.name, &inst.engine, &full_cmd, None).await {
        Ok((code, stdout, stderr)) => Json(json!({
            "ok": code == 0,
            "exitCode": code,
            "stdout": stdout,
            "stderr": stderr
        }))
        .into_response(),
        Err(e) => err_json(StatusCode::BAD_GATEWAY, format!("Exec 失败: {e}")),
    }
}

pub async fn instance_mcp_sse(
    auth: AuthContext,
    Path(id): Path<String>,
    State(state): State<AppState>,
) -> Response {
    let Ok(Some(inst)) = get_instance_by_name(&state, &id).await else {
        return err_json(StatusCode::NOT_FOUND, "实例不存在");
    };
    if !auth.can_access_tenant(&inst.tenant_id) {
        return err_json(StatusCode::FORBIDDEN, "无权访问该实例 MCP");
    }
    let ep = format!("/api/v1/instances/{}/mcp", inst.name);
    let ev = Event::default().event("endpoint").data(ep);
    let st = stream::once(async move { Ok::<Event, Infallible>(ev) });
    Sse::new(st)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
        .into_response()
}

pub async fn instance_mcp_post(
    auth: AuthContext,
    Path(id): Path<String>,
    State(state): State<AppState>,
    Json(req): Json<Value>,
) -> Response {
    let Ok(Some(inst)) = get_instance_by_name(&state, &id).await else {
        return err_json(StatusCode::NOT_FOUND, "实例不存在");
    };
    if !auth.can_access_tenant(&inst.tenant_id) {
        return err_json(StatusCode::FORBIDDEN, "无权访问该实例 MCP");
    }
    let rpc_id = req.get("id").cloned().unwrap_or(json!(1));
    let method = req["method"].as_str().unwrap_or("");
    let result = match method {
        "initialize" => json!({
            "protocolVersion": "2024-11-05",
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "cyanbox-host-mcp", "version": "0.2.0" }
        }),
        "tools/list" => json!({
            "tools": [
                {
                    "name": "bash_exec",
                    "description": "Execute a bash/shell command inside the sandbox via host runtime",
                    "inputSchema": {
                        "type": "object",
                        "properties": { "cmd": { "type": "string" } },
                        "required": ["cmd"]
                    }
                },
                {
                    "name": "read_file",
                    "description": "Read a file from the sandbox filesystem",
                    "inputSchema": {
                        "type": "object",
                        "properties": { "path": { "type": "string" } },
                        "required": ["path"]
                    }
                },
                {
                    "name": "write_file",
                    "description": "Write content to a file inside the sandbox",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "path": { "type": "string" },
                            "content": { "type": "string" }
                        },
                        "required": ["path", "content"]
                    }
                },
                {
                    "name": "list_dir",
                    "description": "List directory contents inside the sandbox",
                    "inputSchema": {
                        "type": "object",
                        "properties": { "path": { "type": "string" } }
                    }
                }
            ]
        }),
        "tools/call" => {
            let tool_name = req["params"]["name"].as_str().unwrap_or("");
            let args = &req["params"]["arguments"];
            let (exec_res, is_err) = match tool_name {
                "bash_exec" => {
                    let cmd = args["cmd"].as_str().unwrap_or("true");
                    match exec_in_instance(&state, &inst.name, &inst.engine, cmd, None).await {
                        Ok((code, out, err)) => (format!("exit={code}\n{out}{err}"), code != 0),
                        Err(e) => (e.to_string(), true),
                    }
                }
                "read_file" => {
                    let p = args["path"].as_str().unwrap_or("");
                    let cmd = format!("cat '{}'", p.replace('\'', "'\\''"));
                    match exec_in_instance(&state, &inst.name, &inst.engine, &cmd, None).await {
                        Ok((code, out, err)) => (if code == 0 { out } else { err }, code != 0),
                        Err(e) => (e.to_string(), true),
                    }
                }
                "write_file" => {
                    let p = args["path"].as_str().unwrap_or("");
                    let content = args["content"].as_str().unwrap_or("");
                    let cmd = format!("mkdir -p \"$(dirname '{}')\" && cat > '{}'", p.replace('\'', "'\\''"), p.replace('\'', "'\\''"));
                    match exec_in_instance(&state, &inst.name, &inst.engine, &cmd, Some(content.as_bytes())).await {
                        Ok((code, _, err)) => (if code == 0 { format!("Written {} bytes to {p}", content.len()) } else { err }, code != 0),
                        Err(e) => (e.to_string(), true),
                    }
                }
                "list_dir" => {
                    let p = args["path"].as_str().unwrap_or(".");
                    let cmd = format!("ls -la '{}'", p.replace('\'', "'\\''"));
                    match exec_in_instance(&state, &inst.name, &inst.engine, &cmd, None).await {
                        Ok((code, out, err)) => (if code == 0 { out } else { err }, code != 0),
                        Err(e) => (e.to_string(), true),
                    }
                }
                other => (format!("Unknown tool: {other}"), true),
            };
            json!({
                "content": [{ "type": "text", "text": exec_res }],
                "isError": is_err
            })
        }
        _ => json!({ "ok": true }),
    };

    Json(json!({
        "jsonrpc": "2.0",
        "id": rpc_id,
        "result": result
    }))
    .into_response()
}

pub async fn list_secrets_api(auth: AuthContext, State(state): State<AppState>) -> Response {
    if !auth.is_admin_or_above() {
        return err_json(StatusCode::FORBIDDEN, "需要管理员权限");
    }
    let rows: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT name, allowed_domains, created_at FROM secrets ORDER BY created_at DESC",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    let list: Vec<Value> = rows
        .into_iter()
        .map(|r| json!({
            "name": r.0,
            "placeholder": format!("cyanbox:secret:{}", r.0),
            "allowedDomains": r.1,
            "createdAt": r.2
        }))
        .collect();
    Json(json!({ "ok": true, "secrets": list })).into_response()
}

pub async fn upsert_secret_api(
    auth: AuthContext,
    State(state): State<AppState>,
    Json(v): Json<Value>,
) -> Response {
    if !auth.is_admin_or_above() {
        return err_json(StatusCode::FORBIDDEN, "需要管理员权限");
    }
    let name = v["name"].as_str().unwrap_or("").trim().to_string();
    let value = v["value"].as_str().unwrap_or("").to_string();
    let allowed = v["allowedDomains"].as_str().unwrap_or("*").trim().to_string();
    if name.is_empty() || value.is_empty() {
        return err_json(StatusCode::BAD_REQUEST, "缺少密钥名称或值");
    }
    let cipher = encrypt_secret(&state.config.hmac_secret, &value);
    let now = Utc::now().to_rfc3339();
    let _ = sqlx::query(
        "INSERT INTO secrets(name, ciphertext, allowed_domains, created_at) VALUES(?, ?, ?, ?) ON CONFLICT(name) DO UPDATE SET ciphertext=excluded.ciphertext, allowed_domains=excluded.allowed_domains",
    )
    .bind(&name)
    .bind(&cipher)
    .bind(&allowed)
    .bind(&now)
    .execute(&state.db)
    .await;
    Json(json!({
        "ok": true,
        "name": name,
        "placeholder": format!("cyanbox:secret:{name}"),
        "allowedDomains": allowed
    }))
    .into_response()
}

pub async fn delete_secret_api(
    auth: AuthContext,
    Path(name): Path<String>,
    State(state): State<AppState>,
) -> Response {
    if !auth.is_admin_or_above() {
        return err_json(StatusCode::FORBIDDEN, "需要管理员权限");
    }
    let _ = sqlx::query("DELETE FROM secrets WHERE name = ?")
        .bind(&name)
        .execute(&state.db)
        .await;
    Json(json!({ "ok": true })).into_response()
}

fn domain_allowed(host: &str, allowed_csv: &str) -> bool {
    let h = host.to_ascii_lowercase();
    for pat in allowed_csv.split(',').map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty()) {
        if pat == "*" || pat == h {
            return true;
        }
        if let Some(suffix) = pat.strip_prefix("*.") {
            if h == suffix || h.ends_with(&format!(".{suffix}")) {
                return true;
            }
        }
    }
    false
}

fn scrub_secrets_from_text(mut text: String, secrets: &[(String, String)]) -> String {
    for (name, val) in secrets {
        if val.is_empty() {
            continue;
        }
        let tag = format!("[REDACTED:cyanbox:secret:{name}]");
        text = text.replace(val, &tag);
        let url_enc = urlencoding::encode(val);
        if url_enc != *val {
            text = text.replace(url_enc.as_ref(), &tag);
        }
        let b64 = base64::engine::general_purpose::STANDARD.encode(val.as_bytes());
        if b64.len() >= 6 {
            text = text.replace(&b64, &tag);
        }
    }
    text
}

#[derive(Deserialize, serde::Serialize)]
pub struct OutboundProxyQuery {
    pub url: Option<String>,
}

pub async fn outbound_secret_proxy(
    State(state): State<AppState>,
    Query(q): Query<OutboundProxyQuery>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let raw_url = q
        .url
        .or_else(|| headers.get("x-target-url").and_then(|v| v.to_str().ok()).map(str::to_string))
        .or_else(|| body["url"].as_str().map(str::to_string))
        .unwrap_or_default();
    if raw_url.is_empty() {
        return err_json(StatusCode::BAD_REQUEST, "缺少目标 url");
    }
    let Ok(parsed) = reqwest::Url::parse(&raw_url) else {
        return err_json(StatusCode::BAD_REQUEST, "无效的目标 URL");
    };
    let host = parsed.host_str().unwrap_or("").to_string();

    let rows: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT name, ciphertext, allowed_domains FROM secrets",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let mut decrypted_all: Vec<(String, String, String)> = Vec::new();
    for (name, cipher, allowed) in rows {
        if let Some(plain) = decrypt_secret(&state.config.hmac_secret, &cipher) {
            decrypted_all.push((name, plain, allowed));
        }
    }

    let mut target_url = raw_url.clone();
    let mut payload_str = body["body"].as_str().map(str::to_string).unwrap_or_else(|| {
        if body.get("payload").is_some() { body["payload"].to_string() } else { String::new() }
    });
    let mut hdrs: Vec<(String, String)> = body["headers"]
        .as_object()
        .map(|m| m.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string()))).collect())
        .unwrap_or_default();

    for (name, plain, allowed) in &decrypted_all {
        if domain_allowed(&host, allowed) {
            let ph = format!("cyanbox:secret:{name}");
            target_url = target_url.replace(&ph, plain);
            payload_str = payload_str.replace(&ph, plain);
            for (_, v) in &mut hdrs {
                *v = v.replace(&ph, plain);
            }
        }
    }

    let method = reqwest::Method::from_bytes(body["method"].as_str().unwrap_or("GET").as_bytes())
        .unwrap_or(reqwest::Method::GET);
    let mut req = state.http.request(method, &target_url).timeout(Duration::from_secs(20));
    for (k, v) in hdrs {
        req = req.header(k, v);
    }
    if !payload_str.is_empty() {
        req = req.body(payload_str);
    }

    let resp = match req.send().await {
        Ok(r) => r,
        Err(e) => return err_json(StatusCode::BAD_GATEWAY, format!("出站代理请求失败: {e}")),
    };
    let status = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let resp_text = resp.text().await.unwrap_or_default();
    let pairs: Vec<(String, String)> = decrypted_all.into_iter().map(|(n, p, _)| (n, p)).collect();
    let scrubbed = scrub_secrets_from_text(resp_text, &pairs);

    Json(json!({
        "ok": status.is_success(),
        "status": status.as_u16(),
        "body": scrubbed
    }))
    .into_response()
}
