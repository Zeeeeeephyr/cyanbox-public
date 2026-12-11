use std::io::{Read, Write};
use std::path::PathBuf;

use axum::{
    body::Body,
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, Query, Request, State,
    },
    http::{header, HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
    Json,
};
use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use serde::Deserialize;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::compute::get_instance_by_name;
use crate::auth::AuthContext;
use crate::routes::{resolve_remote_endpoint, resolve_remote_for_instance, NodeQuery};
use crate::state::AppState;

fn auth_header_owned(headers: &HeaderMap) -> Option<String> {
    headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).map(str::to_string)
}

fn to_ws_url(endpoint: &str, path_and_query: &str) -> String {
    let base = endpoint.trim_end_matches('/');
    let ws_base = if let Some(rest) = base.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = base.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        base.to_string()
    };
    format!("{ws_base}{path_and_query}")
}

async fn bridge_remote_ws(mut client_ws: WebSocket, upstream_url: String, auth_header: Option<String>) {
    use tokio_tungstenite::tungstenite::{client::IntoClientRequest, Message as TMsg};

    let Ok(mut req) = upstream_url.clone().into_client_request() else {
        let _ = client_ws.send(Message::Text("invalid remote ws url".into())).await;
        return;
    };
    if let Some(auth) = auth_header {
        if let Ok(val) = axum::http::HeaderValue::from_str(&auth) {
            req.headers_mut().insert(header::AUTHORIZATION, val);
        }
    }
    let Ok((upstream_ws, _)) = tokio_tungstenite::connect_async(req).await else {
        crate::logging::log_event("cluster_ws", "error", serde_json::json!({ "upstream": upstream_url, "error": "connect_async failed" }));
        let _ = client_ws.send(Message::Text("\r\n[错误] 远端节点 WebSocket 连接失败\r\n".into())).await;
        return;
    };

    let (mut c_tx, mut c_rx) = client_ws.split();
    let (mut u_tx, mut u_rx) = upstream_ws.split();

    let mut c_to_u = tokio::spawn(async move {
        while let Some(Ok(msg)) = c_rx.next().await {
            let tmsg = match msg {
                Message::Text(t) => TMsg::Text(t.to_string().into()),
                Message::Binary(b) => TMsg::Binary(b),
                Message::Ping(p) => TMsg::Ping(p),
                Message::Pong(p) => TMsg::Pong(p),
                Message::Close(_) => break,
            };
            if u_tx.send(tmsg).await.is_err() {
                break;
            }
        }
        let _ = u_tx.close().await;
    });

    let mut u_to_c = tokio::spawn(async move {
        while let Some(Ok(msg)) = u_rx.next().await {
            let cmsg = match msg {
                TMsg::Text(t) => Message::Text(t.to_string().into()),
                TMsg::Binary(b) => Message::Binary(b),
                TMsg::Ping(p) => Message::Ping(p),
                TMsg::Pong(p) => Message::Pong(p),
                TMsg::Close(_) => break,
                _ => continue,
            };
            if c_tx.send(cmsg).await.is_err() {
                break;
            }
        }
        let _ = c_tx.close().await;
    });

    tokio::select! {
        _ = &mut c_to_u => { u_to_c.abort(); },
        _ = &mut u_to_c => { c_to_u.abort(); },
    }
}

#[derive(Deserialize)]
pub struct UploadQuery {
    pub name: Option<String>,
    #[serde(rename = "nodeId")]
    pub node_id: Option<String>,
}

pub async fn ws_vnc_handler(
    auth: AuthContext,
    ws: WebSocketUpgrade,
    Path(name): Path<String>,
    Query(nq): Query<NodeQuery>,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Response {
    if auth.is_super_admin() {
        if let Some((_, ep)) = resolve_remote_for_instance(&state, &name, nq.node_id.as_deref()).await {
            let upstream = to_ws_url(&ep, &format!("/api/v1/instances/{}/vnc/ws", urlencoding::encode(&name)));
            let auth_hdr = auth_header_owned(&headers);
            return ws.on_upgrade(move |socket| bridge_remote_ws(socket, upstream, auth_hdr));
        }
    }
    match get_instance_by_name(&state, &name).await {
        Ok(Some(inst)) if auth.can_access_tenant(&inst.tenant_id) => {},
        Ok(Some(_)) => return StatusCode::FORBIDDEN.into_response(),
        _ => return StatusCode::NOT_FOUND.into_response(),
    }
    ws.on_upgrade(move |socket| handle_vnc_ws(socket, name, state))
}

async fn handle_vnc_ws(mut ws: WebSocket, name: String, state: AppState) {
    let inst = match get_instance_by_name(&state, &name).await {
        Ok(Some(i)) => i,
        _ => {
            let _ = ws.send(Message::Text("instance not found".into())).await;
            return;
        }
    };

    // Prefer VNC RFB port (5901 / 5900), fallback to bound loopback ports
    let candidates = [
        (inst.ip.clone(), 5901u16),
        (inst.ip.clone(), 5900u16),
        ("127.0.0.1".to_string(), 5901u16),
        ("127.0.0.1".to_string(), 5900u16),
    ];

    let mut tcp_opt = None;
    for (host, port) in candidates {
        if let Ok(s) = TcpStream::connect((host.as_str(), port)).await {
            tcp_opt = Some(s);
            break;
        }
    }

    let Some(tcp) = tcp_opt else {
        let _ = ws
            .send(Message::Text(
                format!("VNC 服务暂未就绪 ({}): 请先启动桌面/ReDroid 实例", inst.name).into(),
            ))
            .await;
        return;
    };

    let (mut tcp_r, mut tcp_w) = tcp.into_split();
    let (mut ws_tx, mut ws_rx) = ws.split();

    let mut to_ws = tokio::spawn(async move {
        let mut buf = [0u8; 16384];
        loop {
            match tcp_r.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if ws_tx.send(Message::Binary(buf[..n].to_vec().into())).await.is_err() {
                        break;
                    }
                }
            }
        }
        let _ = ws_tx.close().await;
    });

    let mut to_tcp = tokio::spawn(async move {
        while let Some(Ok(msg)) = ws_rx.next().await {
            match msg {
                Message::Binary(b) => {
                    if tcp_w.write_all(&b).await.is_err() {
                        break;
                    }
                }
                Message::Text(t) => {
                    if tcp_w.write_all(t.as_bytes()).await.is_err() {
                        break;
                    }
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
        let _ = tcp_w.shutdown().await;
    });

    tokio::select! {
        _ = &mut to_ws => { to_tcp.abort(); },
        _ = &mut to_tcp => { to_ws.abort(); },
    }
}

pub async fn ws_tty_handler(
    auth: AuthContext,
    ws: WebSocketUpgrade,
    Path(name): Path<String>,
    Query(nq): Query<NodeQuery>,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Response {
    if auth.is_super_admin() {
        if let Some((_, ep)) = resolve_remote_for_instance(&state, &name, nq.node_id.as_deref()).await {
            let upstream = to_ws_url(&ep, &format!("/api/v1/instances/{}/tty/ws", urlencoding::encode(&name)));
            let auth_hdr = auth_header_owned(&headers);
            return ws.on_upgrade(move |socket| bridge_remote_ws(socket, upstream, auth_hdr));
        }
    }
    match get_instance_by_name(&state, &name).await {
        Ok(Some(inst)) if auth.can_access_tenant(&inst.tenant_id) && inst.status == "running" => {},
        Ok(Some(inst)) if !auth.can_access_tenant(&inst.tenant_id) => return StatusCode::FORBIDDEN.into_response(),
        _ => return StatusCode::NOT_FOUND.into_response(),
    }
    ws.on_upgrade(move |socket| handle_tty_ws(socket, name, state))
}

pub async fn ws_node_tty_handler(
    auth: AuthContext,
    ws: WebSocketUpgrade,
    Path(node_id): Path<String>,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Response {
    let is_local = node_id == "host" || node_id == "local" || node_id == state.config.node_id;
    if is_local {
        if !auth.is_super_admin() && auth.tenant_id != "default" {
            return StatusCode::FORBIDDEN.into_response();
        }
    } else if !auth.is_super_admin() {
        return StatusCode::FORBIDDEN.into_response();
    } else if let Some(ep) = resolve_remote_endpoint(&state, &node_id).await {
        let upstream = to_ws_url(&ep, "/api/v1/nodes/local/tty/ws");
        let auth_hdr = auth_header_owned(&headers);
        return ws.on_upgrade(move |socket| bridge_remote_ws(socket, upstream, auth_hdr));
    } else {
        return StatusCode::NOT_FOUND.into_response();
    }
    let dir = state.config.data_dir.clone();
    ws.on_upgrade(move |socket| async move {
        let mut cmd = CommandBuilder::new("/bin/sh");
        cmd.args(["-c", "command -v bash >/dev/null 2>&1 && exec bash -il || exec sh -i"]);
        cmd.cwd(dir);
        run_pty_ws(socket, cmd, None).await;
    })
}

async fn handle_tty_ws(mut ws: WebSocket, name: String, state: AppState) {
    let inst = get_instance_by_name(&state, &name).await.ok().flatten();
    let Some(i) = inst else {
        let _ = ws.send(Message::Text("[错误] 实例不存在，禁止回退宿主机 Shell\r\n".into())).await;
        return;
    };
    if i.status != "running" {
        let _ = ws.send(Message::Text(format!("[错误] 实例 {} 当前状态为 {}，请先启动实例\r\n", i.name, i.status).into())).await;
        return;
    }

    let cname = format!("cyanbox-{}", i.name);
    let sid = uuid::Uuid::new_v4().simple().to_string();

    if i.engine == "a3s-box" {
        if let Some((a3s_bin, a3s_dir)) = crate::supervisor::resolve_sidecar_binary("a3s-box") {
            let mut c = CommandBuilder::new(a3s_bin);
            if let Some(dir) = a3s_dir {
                let dir_str = dir.to_string_lossy().to_string();
                let sep = if cfg!(target_os = "windows") { ";" } else { ":" };
                let cur_path = std::env::var("PATH").unwrap_or_default();
                c.env("PATH", if cur_path.is_empty() { dir_str.clone() } else { format!("{dir_str}{sep}{cur_path}") });
                #[cfg(target_os = "linux")]
                {
                    let cur_ld = std::env::var("LD_LIBRARY_PATH").unwrap_or_default();
                    c.env("LD_LIBRARY_PATH", if cur_ld.is_empty() { dir_str } else { format!("{dir_str}:{cur_ld}") });
                }
            }
            c.args(["exec", "-it", &cname, "--", "/bin/sh", "-c", "command -v bash >/dev/null 2>&1 && exec bash || exec sh"]);
            run_pty_ws(ws, c, None).await;
            return;
        }
        // Fallback to guest SSH if a3s-box CLI is absent, never host shell
        if !i.ip.is_empty() && i.ip != "127.0.0.1" {
            let mut c = CommandBuilder::new("ssh");
            c.args(["-o", "StrictHostKeyChecking=no", "-o", "ConnectTimeout=5", &format!("root@{}", i.ip)]);
            run_pty_ws(ws, c, None).await;
            return;
        }
        let _ = ws.send(Message::Text("[错误] MicroVM 终端不可达（未检测到 a3s-box 或独立 Guest IP），已拒绝回退宿主机 Shell\r\n".into())).await;
        return;
    }

    // Verify container is actually running in Docker before attaching
    let cname = crate::compute::resolve_docker_container_name(&state, &i.name).await;
    let running = tokio::process::Command::new("docker")
        .args(["inspect", "-f", "{{.State.Running}}", &cname])
        .output()
        .await
        .map(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == "true")
        .unwrap_or(false);
    if !running {
        let _ = ws.send(Message::Text(format!("[错误] 目标容器 {cname} 未在 Docker 运行，拒绝回退宿主机 Shell\r\n").into())).await;
        return;
    }

    let mut c = CommandBuilder::new("docker");
    c.args([
        "exec",
        "-it",
        "-e",
        &format!("CYANBOX_TTY_SID={sid}"),
        &cname,
        "/bin/sh",
        "-c",
        "command -v bash >/dev/null 2>&1 && exec bash || exec sh",
    ]);
    run_pty_ws(ws, c, Some((cname, sid))).await;
}

async fn run_pty_ws(ws: WebSocket, mut cmd: CommandBuilder, container_cleanup: Option<(String, String)>) {
    let pty_system = native_pty_system();
    let Ok(pair) = pty_system.openpty(PtySize {
        rows: 30,
        cols: 110,
        pixel_width: 0,
        pixel_height: 0,
    }) else {
        return;
    };
    cmd.env("TERM", "xterm-256color");

    let Ok(mut child) = pair.slave.spawn_command(cmd) else {
        return;
    };
    drop(pair.slave);

    let Ok(mut reader) = pair.master.try_clone_reader() else {
        drop(pair.master);
        let _ = child.kill();
        let _ = child.wait();
        return;
    };
    let Ok(mut writer) = pair.master.take_writer() else {
        drop(reader);
        drop(pair.master);
        let _ = child.kill();
        let _ = child.wait();
        return;
    };

    let (mut ws_tx, mut ws_rx) = ws.split();
    let (tx_bytes, mut rx_bytes) = tokio::sync::mpsc::channel::<Vec<u8>>(64);

    // Blocking reader thread -> mpsc -> WebSocket binary frames (supports ZMODEM & xterm.js)
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if tx_bytes.blocking_send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
            }
        }
    });

    let mut send_task = tokio::spawn(async move {
        while let Some(chunk) = rx_bytes.recv().await {
            if ws_tx.send(Message::Binary(chunk.into())).await.is_err() {
                break;
            }
        }
        let _ = ws_tx.close().await;
    });

    let (tx_in, mut rx_in) = tokio::sync::mpsc::channel::<Vec<u8>>(64);
    let (tx_resize, mut rx_resize) = tokio::sync::mpsc::channel::<(u16, u16)>(16);
    std::thread::spawn(move || {
        while let Some(data) = rx_in.blocking_recv() {
            if writer.write_all(&data).is_err() {
                break;
            }
            let _ = writer.flush();
        }
    });

    let master = pair.master;
    std::thread::spawn(move || {
        while let Some((cols, rows)) = rx_resize.blocking_recv() {
            let _ = master.resize(PtySize {
                rows: rows.max(4),
                cols: cols.max(10),
                pixel_width: 0,
                pixel_height: 0,
            });
        }
        drop(master);
    });

    let mut recv_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = ws_rx.next().await {
            match msg {
                Message::Text(t) => {
                    let s = t.trim();
                    if s.starts_with('{') {
                        if let Ok(v) = serde_json::from_str::<serde_json::Value>(s) {
                            if v["type"].as_str() == Some("resize") {
                                let cols = v["cols"].as_u64().unwrap_or(110) as u16;
                                let rows = v["rows"].as_u64().unwrap_or(30) as u16;
                                let _ = tx_resize.send((cols, rows)).await;
                                continue;
                            }
                        }
                    }
                    if tx_in.send(t.as_bytes().to_vec()).await.is_err() {
                        break;
                    }
                }
                Message::Binary(b) => {
                    if tx_in.send(b.to_vec()).await.is_err() {
                        break;
                    }
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
    });

    tokio::select! {
        _ = &mut send_task => { recv_task.abort(); },
        _ = &mut recv_task => { send_task.abort(); },
    }
    let _ = child.kill();
    let _ = tokio::task::spawn_blocking(move || {
        let _ = child.wait();
    })
    .await;
    if let Some((cname, sid)) = container_cleanup {
        let script = format!(
            "for e in /proc/[0-9]*/environ; do grep -qz 'CYANBOX_TTY_SID={sid}' \"$e\" 2>/dev/null && kill -HUP \"$(echo \"$e\" | cut -d/ -f3)\" 2>/dev/null; done; true"
        );
        let _ = tokio::process::Command::new("docker")
            .args(["exec", &cname, "/bin/sh", "-c", &script])
            .output()
            .await;
    }
}

fn scope_root(state: &AppState, scope: &str) -> PathBuf {
    if scope == "host" {
        PathBuf::from("/")
    } else if let Some(inst_name) = scope.strip_prefix("inst-") {
        let clean = inst_name.replace("..", "_");
        let dir = state.config.data_dir.join("instances").join(clean);
        let _ = std::fs::create_dir_all(&dir);
        dir
    } else {
        state.config.data_dir.clone()
    }
}

async fn resolve_remote_file_target(
    state: &AppState,
    scope: &str,
    node_id_hint: Option<&str>,
) -> Option<(String, String)> {
    if let Some(nid) = node_id_hint.map(str::trim).filter(|s| !s.is_empty()) {
        if nid != state.config.node_id && nid != "local" && nid != "host" {
            if let Some(ep) = resolve_remote_endpoint(state, nid).await {
                return Some((ep, scope.to_string()));
            }
        }
    }
    if let Some(nid) = scope.strip_prefix("node:") {
        if let Some(ep) = resolve_remote_endpoint(state, nid).await {
            return Some((ep, "host".to_string()));
        }
    } else if scope.starts_with("node-") {
        if let Some(ep) = resolve_remote_endpoint(state, scope).await {
            return Some((ep, "host".to_string()));
        }
    } else if let Some(name) = scope.strip_prefix("inst-") {
        if let Some((_, ep)) = resolve_remote_for_instance(state, name, node_id_hint).await {
            return Some((ep, scope.to_string()));
        }
    }
    None
}

async fn authorize_file_scope(auth: &AuthContext, state: &AppState, scope: &str, node_id_hint: Option<&str>) -> bool {
    if scope == "host" { return auth.is_super_admin() || auth.tenant_id == "default"; }
    if scope.starts_with("node:") || scope.starts_with("node-") {
        return auth.is_super_admin() && resolve_remote_file_target(state, scope, node_id_hint).await.is_some();
    }
    if let Some(name) = scope.strip_prefix("inst-") {
        if let Ok(Some(inst)) = get_instance_by_name(state, name).await {
            return auth.can_access_tenant(&inst.tenant_id);
        }
        return auth.is_super_admin() && resolve_remote_for_instance(state, name, node_id_hint).await.is_some();
    }
    false
}

pub async fn files_upload_handler(
    auth: AuthContext,
    Path(scope): Path<String>,
    Query(q): Query<UploadQuery>,
    State(state): State<AppState>,
    req: Request,
) -> impl IntoResponse {
    if !authorize_file_scope(&auth, &state, &scope, q.node_id.as_deref()).await { return StatusCode::FORBIDDEN.into_response(); }
    let raw_name = q.name.unwrap_or_else(|| "upload.bin".to_string());
    if raw_name.contains("..") || raw_name.to_ascii_lowercase().contains("%2e") || raw_name.contains('\0') {
        return StatusCode::FORBIDDEN.into_response();
    }
    if let Some((ep, target_scope)) = resolve_remote_file_target(&state, &scope, q.node_id.as_deref()).await {
        let url = format!("{}/_files/{}/api/upload?name={}", ep.trim_end_matches('/'), urlencoding::encode(&target_scope), urlencoding::encode(&raw_name));
        let auth_hdr = auth_header_owned(req.headers());
        let stream = req.into_body().into_data_stream();
        let mut out = state.http.post(&url).body(reqwest::Body::wrap_stream(stream));
        if let Some(a) = auth_hdr { out = out.header(header::AUTHORIZATION, a); }
        if let Ok(resp) = out.send().await {
            if let Ok(v) = resp.json::<serde_json::Value>().await {
                return Json(v).into_response();
            }
        }
        return StatusCode::BAD_GATEWAY.into_response();
    }
    let file_name = std::path::Path::new(&raw_name)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("upload.bin")
        .to_string();
    let Ok((dest, _, _)) = resolve_scoped_path(&state, &scope, &file_name) else {
        return StatusCode::FORBIDDEN.into_response();
    };
    let Ok(mut file) = tokio::fs::File::create(&dest).await else {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "ok": false, "error": "创建上传文件失败" }))).into_response();
    };
    let mut written: usize = 0;
    let mut stream = req.into_body().into_data_stream();
    while let Some(chunk_res) = stream.next().await {
        match chunk_res {
            Ok(chunk) => {
                if let Err(e) = file.write_all(&chunk).await {
                    return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "ok": false, "error": e.to_string() }))).into_response();
                }
                written += chunk.len();
            }
            Err(e) => {
                return (StatusCode::BAD_REQUEST, Json(json!({ "ok": false, "error": e.to_string() }))).into_response();
            }
        }
    }
    let _ = file.flush().await;
    state
        .emit_event("ok", "文件", format!("已流式上传 {} ({} bytes) 至 {}", file_name, written, scope))
        .await;
    Json(json!({ "ok": true, "name": file_name, "size": written, "path": dest.to_string_lossy() })).into_response()
}

pub async fn files_proxy_root(
    auth: AuthContext,
    Path(scope): Path<String>,
    Query(nq): Query<NodeQuery>,
    State(state): State<AppState>,
    req: Request,
) -> Response {
    if !authorize_file_scope(&auth, &state, &scope, nq.node_id.as_deref()).await { return StatusCode::FORBIDDEN.into_response(); }
    if let Some((ep, target_scope)) = resolve_remote_file_target(&state, &scope, nq.node_id.as_deref()).await {
        let query = req.uri().query().map(|q| format!("?{q}")).unwrap_or_default();
        let url = format!("{}/_files/{}/{query}", ep.trim_end_matches('/'), urlencoding::encode(&target_scope));
        return proxy_http_stream(&state.http, &url, req, None, |b| b.to_vec()).await.unwrap_or_else(|_| StatusCode::BAD_GATEWAY.into_response());
    }
    files_proxy_inner(state, scope, String::new(), req).await
}

pub async fn files_proxy_sub(
    auth: AuthContext,
    Path((scope, rest)): Path<(String, String)>,
    Query(nq): Query<NodeQuery>,
    State(state): State<AppState>,
    req: Request,
) -> Response {
    if !authorize_file_scope(&auth, &state, &scope, nq.node_id.as_deref()).await { return StatusCode::FORBIDDEN.into_response(); }
    if let Some((ep, target_scope)) = resolve_remote_file_target(&state, &scope, nq.node_id.as_deref()).await {
        let query = req.uri().query().map(|q| format!("?{q}")).unwrap_or_default();
        let url = format!("{}/_files/{}/{rest}{query}", ep.trim_end_matches('/'), urlencoding::encode(&target_scope));
        return proxy_http_stream(&state.http, &url, req, None, |b| b.to_vec()).await.unwrap_or_else(|_| StatusCode::BAD_GATEWAY.into_response());
    }
    files_proxy_inner(state, scope, rest, req).await
}

async fn running_instance_container(state: &AppState, scope: &str) -> Option<String> {
    let inst_name = scope.strip_prefix("inst-")?;
    let cname = crate::compute::resolve_docker_container_name(state, inst_name).await;
    let ok = tokio::process::Command::new("docker")
        .args(["inspect", "-f", "{{.State.Running}}", &cname])
        .output()
        .await
        .map(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == "true")
        .unwrap_or(false);
    if ok { Some(cname) } else { None }
}

async fn files_proxy_inner(
    state: AppState,
    scope: String,
    rest: String,
    req: Request,
) -> Response {
    if !rest.is_empty() && !rest.starts_with("__dufs_v") && resolve_scoped_path(&state, &scope, &rest).is_err() {
        return StatusCode::FORBIDDEN.into_response();
    }

    // For running container/VM instances, serve the live guest filesystem directly via docker exec
    if let Some(cname) = running_instance_container(&state, &scope).await {
        let guest_path = format!("/{}", rest.trim_start_matches('/'));
        let is_dir = tokio::process::Command::new("docker")
            .args(["exec", &cname, "test", "-d", &guest_path])
            .status()
            .await
            .map(|s| s.success())
            .unwrap_or(false);
        if is_dir {
            let out = tokio::process::Command::new("docker")
                .args(["exec", &cname, "ls", "-1Ap", &guest_path])
                .output()
                .await;
            let mut rows = String::new();
            if let Ok(o) = out {
                for line in String::from_utf8_lossy(&o.stdout).lines() {
                    let name = line.trim();
                    if name.is_empty() { continue; }
                    let is_d = name.ends_with('/');
                    let clean = name.trim_end_matches('/');
                    let href = if guest_path == "/" {
                        format!("/_files/{scope}/{}", urlencoding::encode(clean))
                    } else {
                        format!("/_files/{scope}/{}/{}", guest_path.trim_start_matches('/'), urlencoding::encode(clean))
                    };
                    rows.push_str(&format!(
                        "<tr><td><a href=\"{href}\">{}</a></td><td>{}</td></tr>",
                        html_escape(name),
                        if is_d { "目录" } else { "文件" }
                    ));
                }
            }
            let html = format!(
                "<!doctype html><meta charset=\"utf-8\"><title>实例文件 · {}</title><body style=\"font-family:monospace;background:#09090b;color:#e4e4e7;padding:20px\"><h3>实例实时文件系统 ({} : {})</h3><table border=\"1\" cellpadding=\"6\" style=\"border-collapse:collapse;border-color:#27272a;width:100%\"><tr><th>名称</th><th>类型</th></tr>{}</table></body>",
                html_escape(&scope), html_escape(&cname), html_escape(&guest_path), rows
            );
            return (StatusCode::OK, [(header::CONTENT_TYPE, "text/html; charset=utf-8")], html).into_response();
        } else {
            let out = tokio::process::Command::new("docker")
                .args(["exec", &cname, "cat", &guest_path])
                .output()
                .await;
            if let Ok(o) = out {
                if o.status.success() {
                    let mime = mime_guess::from_path(&guest_path).first_or_octet_stream();
                    return (StatusCode::OK, [(header::CONTENT_TYPE, mime.as_ref())], o.stdout).into_response();
                }
            }
            return StatusCode::NOT_FOUND.into_response();
        }
    }
    let root = scope_root(&state, &scope);
    let prefix_sub = if scope == "host" {
        String::new()
    } else if let Some(inst) = scope.strip_prefix("inst-") {
        format!("instances/{inst}")
    } else {
        String::new()
    };

    let query = req.uri().query().map(|q| format!("?{q}")).unwrap_or_default();
    let scope_prefix = format!("/_files/{scope}");

    // 1. Prefer native SFTPGo Web UI when running on sftpgo_port
    if tokio::net::TcpStream::connect(("127.0.0.1", state.config.sftpgo_port)).await.is_ok() {
        let sftpgo_url = if rest.is_empty() {
            format!("http://127.0.0.1:{}/{query}", state.config.sftpgo_port)
        } else {
            format!("http://127.0.0.1:{}/{rest}{query}", state.config.sftpgo_port)
        };
        if let Ok(resp) = proxy_http_stream(&state.http, &sftpgo_url, req, None, |bytes| bytes.to_vec()).await {
            return resp;
        }
        return StatusCode::BAD_GATEWAY.into_response();
    }

    // 2. Fallback to dufs (port 18083)
    let dufs_url = if rest.starts_with("__dufs_v") {
        format!("http://127.0.0.1:{}/{rest}{query}", state.config.dufs_port)
    } else if prefix_sub.is_empty() {
        format!("http://127.0.0.1:{}/{rest}{query}", state.config.dufs_port)
    } else if rest.is_empty() {
        format!("http://127.0.0.1:{}/{prefix_sub}/{query}", state.config.dufs_port)
    } else {
        format!("http://127.0.0.1:{}/{prefix_sub}/{rest}{query}", state.config.dufs_port)
    };
    if let Ok(resp) = proxy_http_stream(&state.http, &dufs_url, req, Some((&scope_prefix, &prefix_sub)), |bytes| {
        rewrite_dufs_html(bytes, &scope, &prefix_sub)
    }).await {
        return resp;
    }

    // Fallback built-in bidirectional file manager UI (zero 502 guarantee)
    let mut rows = String::new();
    if let Ok(entries) = std::fs::read_dir(&root) {
        for e in entries.flatten() {
            let meta = e.metadata().ok();
            let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
            let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let fname = e.file_name().to_string_lossy().to_string();
            rows.push_str(&format!(
                "<tr><td>{}</td><td>{}</td><td>{} B</td></tr>",
                html_escape(&fname),
                if is_dir { "目录" } else { "文件" },
                size
            ));
        }
    }
    let html = format!(
        r#"<!doctype html><meta charset="utf-8"><title>CyanBox 文件管理 · {scope}</title>
<style>body{{font-family:ui-monospace,monospace;background:#09090b;color:#e4e4e7;margin:0;padding:18px}}
table{{width:100%;border-collapse:collapse;margin-top:12px}}td,th{{border-bottom:1px solid #27272a;padding:8px;text-align:left;font-size:12px}}
.bar{{display:flex;justify-content:space-between;align-items:center;border-bottom:1px solid #27272a;padding-bottom:10px}}
input[type=file]{{color:#a1a1aa}}</style>
<div class="bar"><div><strong>SFTPGo / dufs 文件沙盒</strong> · {scope} ({})</div>
<input type="file" onchange="up(this.files[0])"></div>
<table><thead><tr><th>名称</th><th>类型</th><th>大小</th></tr></thead><tbody>{rows}</tbody></table>
<script>async function up(f){{if(!f)return;const r=await fetch('/_files/{scope}/api/upload?name='+encodeURIComponent(f.name),{{method:'POST',body:f}});if(r.ok)location.reload();}}</script>"#,
        html_escape(&root.display().to_string()),
        scope = html_escape(&scope)
    );
    Html(html).into_response()
}

pub async fn wuyuan_proxy_root(
    _auth: AuthContext,
    State(state): State<AppState>,
    req: Request,
) -> Response {
    wuyuan_proxy_inner(state, String::new(), req).await
}

pub async fn wuyuan_proxy_sub(
    _auth: AuthContext,
    Path(rest): Path<String>,
    State(state): State<AppState>,
    req: Request,
) -> Response {
    wuyuan_proxy_inner(state, rest, req).await
}

async fn wuyuan_proxy_inner(state: AppState, rest: String, req: Request) -> Response {
    let query = req.uri().query().map(|q| format!("?{q}")).unwrap_or_default();
    let target = if rest.is_empty() {
        format!("http://127.0.0.1:{}/{query}", state.config.wuyuan_port)
    } else {
        format!("http://127.0.0.1:{}/{rest}{query}", state.config.wuyuan_port)
    };
    if let Ok(resp) = proxy_http_stream(&state.http, &target, req, None, |b| {
        let s = String::from_utf8_lossy(&b);
        if s.contains("/api/") {
            s.replace("'/api/", "'/_wuyuan/api/")
                .replace("\"/api/", "\"/_wuyuan/api/")
                .replace("`/api/", "`/_wuyuan/api/")
                .into_bytes()
        } else {
            b.to_vec()
        }
    }).await {
        if resp.status() != StatusCode::NOT_FOUND {
            return resp;
        }
    }
    let wy_status = crate::wuyuan::fetch_daemon_status(&state).await;
    let html = format!(
        "<!doctype html><html lang='zh-CN'><head><meta charset='utf-8'><title>WuYuan Gateway</title><style>body{{font-family:monospace;background:#0a0c10;color:#e4e4e7;padding:20px;margin:0}}pre{{background:#11141b;padding:12px;border:1px solid #27272a;overflow:auto}}</style></head><body><h3>无垣网关原生守护进程 (127.0.0.1:{})</h3><pre>{}</pre></body></html>",
        state.config.wuyuan_port,
        html_escape(&serde_json::to_string_pretty(&wy_status).unwrap_or_default())
    );
    (StatusCode::OK, [(axum::http::header::CONTENT_TYPE, "text/html; charset=utf-8")], html).into_response()
}

pub async fn serve_native_vnc_html() -> Response {
    let html = r#"<!doctype html>
<html lang="zh-CN">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width,initial-scale=1" />
  <title>CyanBox noVNC</title>
  <style>
    html,body{margin:0;padding:0;width:100%;height:100%;background:#000;color:#e4e4e7;font-family:monospace;overflow:hidden;display:flex;flex-direction:column}
    #bar{height:34px;background:#0e1014;border-bottom:1px solid #27272a;display:flex;align-items:center;justify-content:space-between;padding:0 10px;font-size:12px}
    #bar button{background:#18181b;color:#e4e4e7;border:1px solid #3f3f46;padding:3px 8px;cursor:pointer;font-family:inherit;font-size:11px}
    #screen{flex:1;min-height:0;width:100%;background:#000}
  </style>
</head>
<body>
  <div id="bar">
    <span id="status">正在连接 noVNC...</span>
    <div style="display:flex;gap:6px">
      <button id="scaleBtn" type="button">缩放: 自适应</button>
      <button id="clipBtn" type="button">同步剪贴板</button>
      <button id="cadBtn" type="button">Ctrl+Alt+Del</button>
      <button id="fsBtn" type="button">全屏</button>
    </div>
  </div>
  <div id="screen"></div>
  <script type="module">
    import RFB from 'https://cdn.jsdelivr.net/npm/@novnc/novnc@1.7.0/+esm';
    const q = new URLSearchParams(location.search);
    const path = (q.get('path') || '').replace(/^\/+/, '');
    const proto = location.protocol === 'https:' ? 'wss://' : 'ws://';
    const rfb = new RFB(document.getElementById('screen'), proto + location.host + '/' + path);
    rfb.scaleViewport = q.get('resize') !== 'off';
    rfb.resizeSession = true;
    rfb.addEventListener('connect', () => { document.getElementById('status').textContent = '已连接 · noVNC v1.7.0'; });
    rfb.addEventListener('disconnect', () => { document.getElementById('status').textContent = '连接已断开'; });
    document.getElementById('scaleBtn').onclick = (e) => { rfb.scaleViewport = !rfb.scaleViewport; e.target.textContent = rfb.scaleViewport ? '缩放: 自适应' : '缩放: 1:1'; };
    document.getElementById('cadBtn').onclick = () => rfb.sendCtrlAltDel();
    document.getElementById('clipBtn').onclick = async () => { try { const t = await navigator.clipboard.readText(); if (t) rfb.clipboardPasteFrom(t); } catch {} };
    document.getElementById('fsBtn').onclick = () => { if (document.fullscreenElement) document.exitFullscreen(); else document.documentElement.requestFullscreen(); };
  </script>
</body>
</html>"#;
    (StatusCode::OK, [(header::CONTENT_TYPE, "text/html; charset=utf-8")], html).into_response()
}

pub async fn scrcpy_proxy_root(
    _auth: AuthContext,
    Path(name): Path<String>,
    State(state): State<AppState>,
    req: Request,
) -> Response {
    scrcpy_proxy_inner(state, name, String::new(), req).await
}

pub async fn scrcpy_proxy_sub(
    _auth: AuthContext,
    Path((name, rest)): Path<(String, String)>,
    State(state): State<AppState>,
    req: Request,
) -> Response {
    scrcpy_proxy_inner(state, name, rest, req).await
}

async fn ensure_ws_scrcpy_container() -> Option<String> {
    let cname = "cyanbox-ws-scrcpy";
    let inspect = tokio::process::Command::new("docker")
        .args(["inspect", "-f", "{{.State.Running}}", cname])
        .output()
        .await;
    let running = inspect
        .as_ref()
        .map(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == "true")
        .unwrap_or(false);
    if !running {
        let _ = tokio::process::Command::new("docker")
            .args(["rm", "-f", cname])
            .output()
            .await;
        let img = if std::env::consts::ARCH == "aarch64" {
            "haris132/ws-scrcpy"
        } else {
            "scavin/ws-scrcpy"
        };
        let out = tokio::process::Command::new("docker")
            .args([
                "run",
                "-d",
                "--name",
                cname,
                "--restart",
                "unless-stopped",
                "-p",
                "127.0.0.1:8000:8000",
                img,
            ])
            .output()
            .await;
        if !matches!(out, Ok(ref o) if o.status.success()) {
            return None;
        }
        tokio::time::sleep(std::time::Duration::from_millis(800)).await;
    }
    Some(cname.to_string())
}

async fn scrcpy_proxy_inner(state: AppState, name: String, rest: String, req: Request) -> Response {
    let scrcpy_cname = ensure_ws_scrcpy_container().await;
    let mut redroid_ip = get_instance_by_name(&state, &name)
        .await
        .ok()
        .flatten()
        .map(|i| i.ip)
        .unwrap_or_default();
    if redroid_ip.is_empty() || redroid_ip == "127.0.0.1" {
        if let Ok(out) = tokio::process::Command::new("docker")
            .args(["inspect", "-f", "{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}", &format!("cyanbox-{name}")])
            .output()
            .await
        {
            let ip = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !ip.is_empty() {
                redroid_ip = ip;
            }
        }
    }
    if let (Some(sc_name), false) = (&scrcpy_cname, redroid_ip.is_empty() || redroid_ip == "127.0.0.1") {
        let _ = tokio::process::Command::new("docker")
            .args(["exec", sc_name, "adb", "connect", &format!("{redroid_ip}:5555")])
            .output()
            .await;
    }
    let query = req.uri().query().map(|q| format!("?{q}")).unwrap_or_default();
    let target = if rest.is_empty() {
        format!("http://127.0.0.1:8000/{query}")
    } else {
        format!("http://127.0.0.1:8000/{rest}{query}")
    };
    if let Ok(resp) = proxy_http_stream(&state.http, &target, req, None, |b| b.to_vec()).await {
        return resp;
    }
    let html = format!(
        "<!doctype html><meta charset=\"utf-8\"><title>ws-scrcpy · {}</title><body style=\"font-family:monospace;background:#09090b;color:#e4e4e7;padding:20px\"><h3>ws-scrcpy 安卓触控流 ({})</h3><p>ADB 目标: <code>{}:5555</code> · 正在连接 ws-scrcpy 容器 (127.0.0.1:8000)...</p></body>",
        html_escape(&name), html_escape(&name), html_escape(if redroid_ip.is_empty() { &name } else { &redroid_ip })
    );
    (StatusCode::OK, [(header::CONTENT_TYPE, "text/html; charset=utf-8")], html).into_response()
}

pub async fn db_proxy_root(
    auth: AuthContext,
    Path(id): Path<String>,
    State(state): State<AppState>,
    req: Request,
) -> Response {
    db_proxy_inner(auth, state, id, String::new(), req).await
}

pub async fn ensure_whodb_addr(state: &AppState) -> anyhow::Result<String> {
    let port = state.config.whodb_port;
    if tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
        return Ok(format!("127.0.0.1:{port}"));
    }
    crate::supervisor::sync_whodb_with_credentials(state).await;
    tokio::time::sleep(std::time::Duration::from_millis(700)).await;
    if tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
        return Ok(format!("127.0.0.1:{port}"));
    }
    // Fallback: auto-start clidey/whodb container on shared Docker network
    let cname = "cyanbox-whodb";
    let _ = tokio::process::Command::new("docker")
        .args(["rm", "-f", cname])
        .output()
        .await;
    let out = tokio::process::Command::new("docker")
        .args([
            "run",
            "-d",
            "--name",
            cname,
            "--restart",
            "unless-stopped",
            "--add-host",
            "host.docker.internal:host-gateway",
            "-p",
            &format!("127.0.0.1:{port}:8080"),
            "clidey/whodb",
        ])
        .output()
        .await?;
    if !out.status.success() {
        anyhow::bail!("自动启动 clidey/whodb 失败: {}", String::from_utf8_lossy(&out.stderr));
    }
    for _ in 0..20 {
        if tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
            return Ok(format!("127.0.0.1:{port}"));
        }
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    }
    anyhow::bail!("WhoDB 未能在 127.0.0.1:{port} 就绪")
}

pub async fn whodb_proxy_root(
    _auth: AuthContext,
    State(state): State<AppState>,
    req: Request,
) -> Response {
    whodb_proxy_inner(state, String::new(), req).await
}

pub async fn whodb_proxy_sub(
    _auth: AuthContext,
    Path(rest): Path<String>,
    State(state): State<AppState>,
    req: Request,
) -> Response {
    whodb_proxy_inner(state, rest, req).await
}

fn rewrite_whodb_origin_html(bytes: &[u8]) -> Vec<u8> {
    let Ok(s) = std::str::from_utf8(bytes) else {
        return bytes.to_vec();
    };
    if !s.contains("<head") && !s.contains("<html") && !s.contains("<!doctype") && !s.contains("<!DOCTYPE") {
        return bytes.to_vec();
    }
    let hook = r#"<base href="/_whodb/"><script>(function(){var P="/_whodb";var oF=window.fetch;if(oF){window.fetch=function(u,o){if(typeof u==="string"&&u.startsWith("/")&&!u.startsWith(P)){u=P+u;}return oF.call(this,u,o);};}})();</script>"#;
    let out = s
        .replace("src=\"/", "src=\"/_whodb/")
        .replace("href=\"/", "href=\"/_whodb/")
        .replace("<head>", &format!("<head>{hook}"));
    out.into_bytes()
}

async fn whodb_proxy_inner(state: AppState, rest: String, req: Request) -> Response {
    let addr = match ensure_whodb_addr(&state).await {
        Ok(a) => a,
        Err(e) => {
            return (
                StatusCode::BAD_GATEWAY,
                Json(json!({ "ok": false, "error": e.to_string() })),
            )
                .into_response();
        }
    };
    let query = req.uri().query().map(|q| format!("?{q}")).unwrap_or_default();
    let clean_rest = rest.trim_start_matches('/');
    let target = format!("http://{addr}/{clean_rest}{query}");
    match proxy_http_stream(&state.http, &target, req, None, rewrite_whodb_origin_html).await {
        Ok(resp) => resp,
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "ok": false, "error": format!("WhoDB 代理失败: {e}") })),
        )
            .into_response(),
    }
}

pub async fn db_proxy_sub(
    auth: AuthContext,
    Path((id, rest)): Path<(String, String)>,
    State(state): State<AppState>,
    req: Request,
) -> Response {
    db_proxy_inner(auth, state, id, rest, req).await
}

async fn db_proxy_inner(auth: AuthContext, state: AppState, id: String, rest: String, req: Request) -> Response {
    let row: Option<(String, String, String, i64, String, String, String)> = sqlx::query_as(
        "SELECT name, engine, host, port, username, password, tenant_id FROM managed_databases WHERE id = ?",
    )
    .bind(&id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();

    let Some(ref r) = row else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !auth.can_access_tenant(&r.6) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let creds = (r.0.clone(), r.1.clone(), r.2.clone(), r.3, r.4.clone(), r.5.clone());

    let query = req.uri().query().map(|q| format!("?{q}")).unwrap_or_default();
    let target = format!("http://127.0.0.1:{}/{rest}{query}", state.config.whodb_port);
    if !tokio::net::TcpStream::connect(("127.0.0.1", state.config.whodb_port)).await.is_ok() {
        crate::supervisor::sync_whodb_with_credentials(&state).await;
        tokio::time::sleep(std::time::Duration::from_millis(600)).await;
    }
    if let Ok(resp) = proxy_http_stream(&state.http, &target, req, None, |bytes| {
        rewrite_whodb_html(bytes, &id, Some(&creds))
    }).await {
        return resp;
    }

    (
        StatusCode::BAD_GATEWAY,
        Json(json!({ "ok": false, "error": format!("WhoDB 进程未在 127.0.0.1:{} 运行，请检查 <data_dir>/bin/whodb", state.config.whodb_port) })),
    )
        .into_response()
}

fn build_iframe_safe_response(status: StatusCode, resp_headers: &HeaderMap, body: Body) -> Response {
    let mut builder = Response::builder().status(status);
    for (k, v) in resp_headers.iter() {
        let kl = k.as_str().to_ascii_lowercase();
        if kl == "transfer-encoding"
            || kl == "content-length"
            || kl == "content-encoding"
            || kl == "x-frame-options"
            || kl == "content-security-policy"
            || kl == "content-security-policy-report-only"
        {
            continue;
        }
        builder = builder.header(k, v);
    }
    builder.body(body).unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn rewrite_dufs_html(bytes: &[u8], scope: &str, prefix_sub: &str) -> Vec<u8> {
    let mut html = String::from_utf8_lossy(bytes).to_string();
    let base_prefix = format!("/_files/{scope}");
    html = html.replace("href=\"/__dufs_", &format!("href=\"{base_prefix}/__dufs_"));
    html = html.replace("src=\"/__dufs_", &format!("src=\"{base_prefix}/__dufs_"));

    if let Some(start) = html.find("<template id=\"index-data\">") {
        let b64_start = start + "<template id=\"index-data\">".len();
        if let Some(rel_end) = html[b64_start..].find("</template>") {
            let b64 = &html[b64_start..b64_start + rel_end];
            if let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(b64.trim()) {
                if let Ok(mut json_val) = serde_json::from_slice::<serde_json::Value>(&decoded) {
                    json_val["uri_prefix"] = json!(format!("{base_prefix}/"));
                    if !prefix_sub.is_empty() {
                        if let Some(href) = json_val["href"].as_str() {
                            let trim_p = format!("/{prefix_sub}");
                            let new_href = href.strip_prefix(&trim_p).unwrap_or(href);
                            let normalized = if new_href.is_empty() { "/" } else { new_href };
                            json_val["href"] = json!(normalized);
                        }
                    }
                    if let Ok(encoded_str) = serde_json::to_string(&json_val) {
                        let new_b64 = base64::engine::general_purpose::STANDARD.encode(encoded_str.as_bytes());
                        html.replace_range(b64_start..b64_start + rel_end, &new_b64);
                    }
                }
            }
        }
    }
    html.into_bytes()
}

fn whodb_source_type(engine: &str) -> &'static str {
    let e = engine.to_ascii_lowercase();
    if e.contains("mysql") {
        "MySQL"
    } else if e.contains("redis") {
        "Redis"
    } else if e.contains("sqlite") {
        "Sqlite3"
    } else {
        "Postgres"
    }
}

fn rewrite_whodb_html(
    bytes: &[u8],
    id: &str,
    row: Option<&(String, String, String, i64, String, String)>,
) -> Vec<u8> {
    let mut html = String::from_utf8_lossy(bytes).to_string();
    let db_prefix = format!("/_db/{id}");
    let creds_json = if let Some((name, engine, host, port, user, pass)) = row {
        let mut values = vec![
            json!({ "Key": "Hostname", "Value": host }),
            json!({ "Key": "Port", "Value": port.to_string() }),
            json!({ "Key": "Username", "Value": user }),
            json!({ "Key": "Password", "Value": pass }),
            json!({ "Key": "Database", "Value": name }),
        ];
        if whodb_source_type(engine) == "Postgres" {
            values.push(json!({ "Key": "SSL Mode", "Value": "disable" }));
        }
        json!({
            "id": id,
            "sourceType": whodb_source_type(engine),
            "values": values
        })
        .to_string()
    } else {
        "null".to_string()
    };

    let shim = format!(
        r#"<base href="{db_prefix}/" /><script>
(function(){{
  var P="{db_prefix}";
  var origFetch=window.fetch;
  window.fetch=function(u,o){{
    if(typeof u==="string"&&u.charAt(0)==="/"&&u.indexOf(P)!==0){{u=P+u;}}
    return origFetch.call(this,u,o);
  }};
  var cfg={creds_json};
  if(cfg&&!sessionStorage.getItem("cb_whodb_v2_"+cfg.id)){{
    var attempts=0;
    var login=function(){{
    attempts++;
    origFetch.call(window,P+"/api/query",{{
      method:"POST",
      headers:{{"Content-Type":"application/json"}},
      credentials:"include",
      body:JSON.stringify({{
        operationName:"LoginSource",
        query:"mutation LoginSource($credentials: SourceLoginInput!) {{ LoginSource(credentials: $credentials) {{ Status }} }}",
        variables:{{credentials:{{SourceType:cfg.sourceType,Values:cfg.values}}}}
      }})
    }}).then(function(r){{return r.json();}}).then(function(j){{
      if(j&&j.data&&j.data.LoginSource&&j.data.LoginSource.Status){{
        sessionStorage.setItem("cb_whodb_v2_"+cfg.id,"1"); location.replace(P+"/");
      }} else if(attempts<15){{setTimeout(login,1000);}}
    }}).catch(function(){{if(attempts<15){{setTimeout(login,1000);}}}});
    }};
    login();
  }}
}})();
</script>"#
    );

    if html.contains("<base href=\"/\" />") {
        html = html.replacen("<base href=\"/\" />", &shim, 1);
    } else if html.contains("<base href=\"/\">") {
        html = html.replacen("<base href=\"/\">", &shim, 1);
    } else if html.contains("<head>") {
        html = html.replacen("<head>", &format!("<head>{shim}"), 1);
    }
    html.into_bytes()
}

async fn proxy_http_stream<F>(
    client: &reqwest::Client,
    target_url: &str,
    req: Request,
    dufs_rewrite: Option<(&str, &str)>,
    html_rewriter: F,
) -> anyhow::Result<Response>
where
    F: FnOnce(&[u8]) -> Vec<u8>,
{
    let method = req.method().clone();
    let headers = req.headers().clone();
    let stream = req.into_body().into_data_stream();

    let mut out_req = client.request(method, target_url).body(reqwest::Body::wrap_stream(stream));
    for (k, v) in headers.iter() {
        if k == header::HOST || k == header::CONTENT_LENGTH || k == header::ACCEPT_ENCODING {
            continue;
        }
        if let Some((scope_prefix, sub_prefix)) = dufs_rewrite {
            if k.as_str().eq_ignore_ascii_case("destination") {
                if let Ok(dest_str) = v.to_str() {
                    let rewritten = if let Some(idx) = dest_str.find(scope_prefix) {
                        let tail = &dest_str[idx + scope_prefix.len()..];
                        if sub_prefix.is_empty() {
                            format!("{}{tail}", &dest_str[..idx])
                        } else {
                            format!("{}/{sub_prefix}{tail}", &dest_str[..idx])
                        }
                    } else {
                        dest_str.to_string()
                    };
                    out_req = out_req.header(k, rewritten);
                    continue;
                }
            }
        }
        out_req = out_req.header(k, v);
    }
    out_req = out_req.header(header::ACCEPT_ENCODING, "identity");
    let resp = out_req.send().await?;
    let status = resp.status();
    if status.as_u16() >= 500 {
        anyhow::bail!("upstream {}", status);
    }
    let resp_headers = resp.headers().clone();
    let ct = resp_headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ct.contains("text/html") {
        let bytes = resp.bytes().await?;
        let final_bytes = html_rewriter(&bytes);
        Ok(build_iframe_safe_response(status, &resp_headers, Body::from(final_bytes)))
    } else {
        Ok(build_iframe_safe_response(status, &resp_headers, Body::from_stream(resp.bytes_stream())))
    }
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[derive(Deserialize)]
pub struct FileApiQuery {
    pub scope: Option<String>,
    pub path: Option<String>,
    #[serde(rename = "nodeId")]
    pub node_id: Option<String>,
}

#[derive(Deserialize)]
pub struct FileWriteBody {
    pub scope: Option<String>,
    pub path: String,
    #[serde(default)]
    pub content: String,
    #[serde(rename = "contentBase64")]
    pub content_base64: Option<String>,
    #[serde(rename = "nodeId")]
    pub node_id: Option<String>,
}

fn resolve_scoped_path(state: &AppState, scope: &str, rel_path: &str) -> anyhow::Result<(PathBuf, String, String)> {
    let base = scope_root(state, scope);
    let canon_base = std::fs::canonicalize(&base).unwrap_or_else(|_| base.clone());
    // Reject URL-encoded or double-encoded traversal / null bytes before segment walk
    let lower = rel_path.to_ascii_lowercase();
    if lower.contains("%2e") || lower.contains("%252e") || rel_path.contains('\0') {
        anyhow::bail!("不允许的编码路径");
    }
    let decoded = urlencoding::decode(rel_path).unwrap_or(std::borrow::Cow::Borrowed(rel_path));
    if decoded.contains("..") || decoded.contains('\\') || decoded.contains('\0') {
        anyhow::bail!("不允许的穿越路径");
    }
    let clean_rel = decoded.trim().trim_start_matches('/');
    let mut target = canon_base.clone();
    for seg in clean_rel.split('/') {
        if seg == ".." || seg.contains('\\') { anyhow::bail!("不允许的路径"); }
        if seg.is_empty() || seg == "." {
            continue;
        }
        target.push(seg);
        if scope != "host" && std::fs::symlink_metadata(&target).map(|m| m.file_type().is_symlink()).unwrap_or(false) {
            anyhow::bail!("不允许符号链接");
        }
    }
    // Canonicalize check: verify existing target or nearest existing ancestor stays strictly within canon_base
    if target.exists() {
        let canon_target = std::fs::canonicalize(&target)?;
        if !canon_target.starts_with(&canon_base) {
            anyhow::bail!("路径越界");
        }
    } else {
        let mut anc = target.as_path();
        while !anc.exists() {
            let Some(p) = anc.parent() else { break; };
            anc = p;
        }
        let canon_anc = std::fs::canonicalize(anc)?;
        if !canon_anc.starts_with(&canon_base) {
            anyhow::bail!("路径越界");
        }
    }
    let norm_rel = target
        .strip_prefix(&canon_base)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();
    let cur = if norm_rel.is_empty() { "/".to_string() } else { format!("/{norm_rel}") };
    let parent = if norm_rel.is_empty() {
        "/".to_string()
    } else if let Some((p, _)) = norm_rel.rsplit_once('/') {
        format!("/{p}")
    } else {
        "/".to_string()
    };
    Ok((target, cur, parent))
}

pub async fn files_list_api(
    auth: AuthContext,
    Query(q): Query<FileApiQuery>,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Response {
    let scope = q.scope.unwrap_or_else(|| "host".to_string());
    if !authorize_file_scope(&auth, &state, &scope, q.node_id.as_deref()).await { return StatusCode::FORBIDDEN.into_response(); }
    let req_path = q.path.unwrap_or_else(|| "/".to_string());

    if let Some((ep, target_scope)) = resolve_remote_file_target(&state, &scope, q.node_id.as_deref()).await {
        let url = format!(
            "{}/api/v1/files/list?scope={}&path={}",
            ep.trim_end_matches('/'),
            urlencoding::encode(&target_scope),
            urlencoding::encode(&req_path)
        );
        let mut req = state.http.get(&url);
        if let Some(a) = auth_header_owned(&headers) { req = req.header(header::AUTHORIZATION, a); }
        if let Ok(resp) = req.send().await {
            if let Ok(v) = resp.json::<serde_json::Value>().await {
                return Json(v).into_response();
            }
        }
        return (StatusCode::BAD_GATEWAY, Json(json!({ "ok": false, "error": "远端节点文件列表代理失败" }))).into_response();
    }

    let Ok((dir, cur, parent)) = resolve_scoped_path(&state, &scope, &req_path) else { return StatusCode::FORBIDDEN.into_response(); };
    let mut entries = Vec::new();
    if let Some(cname) = running_instance_container(&state, &scope).await {
        if let Ok(out) = tokio::process::Command::new("docker")
            .args(["exec", &cname, "sh", "-c", &format!("ls -lAp --time-style='+%Y-%m-%d %H:%M:%S' '{}' 2>/dev/null || ls -1Ap '{}'", cur.replace('\'', ""), cur.replace('\'', ""))])
            .output()
            .await
        {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                let raw = line.trim();
                if raw.is_empty() || raw.starts_with("total ") { continue; }
                let cols: Vec<&str> = raw.split_whitespace().collect();
                let (fname_raw, size, modified_at) = if cols.len() >= 8 {
                    let f = cols[7..].join(" ");
                    let sz = cols[4].parse::<u64>().unwrap_or(0);
                    let mtime = format!("{} {}", cols[5], cols[6]);
                    (f, sz, mtime)
                } else {
                    (raw.to_string(), 0, "-".to_string())
                };
                if fname_raw == "." || fname_raw == "./" || fname_raw == ".." || fname_raw == "../" { continue; }
                let is_dir = fname_raw.ends_with('/') || raw.starts_with('d');
                let fname = fname_raw.trim_end_matches('/').to_string();
                let entry_path = if cur == "/" { format!("/{fname}") } else { format!("{cur}/{fname}") };
                entries.push(json!({ "name": fname, "path": entry_path, "isDir": is_dir, "size": size, "modifiedAt": modified_at }));
            }
        }
        entries.sort_by(|a, b| {
            let da = a["isDir"].as_bool().unwrap_or(false);
            let db = b["isDir"].as_bool().unwrap_or(false);
            db.cmp(&da).then_with(|| a["name"].as_str().cmp(&b["name"].as_str()))
        });
        return Json(json!({ "ok": true, "scope": scope, "path": cur, "parentPath": parent, "entries": entries })).into_response();
    }
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let meta = e.metadata().ok();
            let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
            let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let modified_at = meta
                .as_ref()
                .and_then(|m| m.modified().ok())
                .map(|st| {
                    let dt: chrono::DateTime<chrono::Utc> = st.into();
                    let shanghai = chrono::FixedOffset::east_opt(8 * 3600).unwrap();
                    dt.with_timezone(&shanghai).format("%Y-%m-%d %H:%M:%S").to_string()
                })
                .unwrap_or_else(|| "-".to_string());
            let fname = e.file_name().to_string_lossy().to_string();
            let entry_path = if cur == "/" {
                format!("/{fname}")
            } else {
                format!("{cur}/{fname}")
            };
            entries.push(json!({
                "name": fname,
                "path": entry_path,
                "isDir": is_dir,
                "size": size,
                "modifiedAt": modified_at,
            }));
        }
    }
    entries.sort_by(|a, b| {
        let da = a["isDir"].as_bool().unwrap_or(false);
        let db = b["isDir"].as_bool().unwrap_or(false);
        db.cmp(&da).then_with(|| a["name"].as_str().cmp(&b["name"].as_str()))
    });

    Json(json!({
        "ok": true,
        "scope": scope,
        "path": cur,
        "parentPath": parent,
        "entries": entries,
    }))
    .into_response()
}

pub async fn files_read_api(
    auth: AuthContext,
    Query(q): Query<FileApiQuery>,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Response {
    let scope = q.scope.unwrap_or_else(|| "host".to_string());
    if !authorize_file_scope(&auth, &state, &scope, q.node_id.as_deref()).await { return StatusCode::FORBIDDEN.into_response(); }
    let req_path = q.path.unwrap_or_default();
    if let Some((ep, target_scope)) = resolve_remote_file_target(&state, &scope, q.node_id.as_deref()).await {
        let url = format!(
            "{}/api/v1/files/read?scope={}&path={}",
            ep.trim_end_matches('/'),
            urlencoding::encode(&target_scope),
            urlencoding::encode(&req_path)
        );
        let mut req = state.http.get(&url);
        if let Some(a) = auth_header_owned(&headers) { req = req.header(header::AUTHORIZATION, a); }
        if let Ok(resp) = req.send().await {
            if let Ok(v) = resp.json::<serde_json::Value>().await {
                return Json(v).into_response();
            }
        }
        return (StatusCode::BAD_GATEWAY, Json(json!({ "ok": false, "error": "远端节点文件读取代理失败" }))).into_response();
    }
    let Ok((target, cur, _)) = resolve_scoped_path(&state, &scope, &req_path) else { return StatusCode::FORBIDDEN.into_response(); };
    if let Some(cname) = running_instance_container(&state, &scope).await {
        if let Ok(out) = tokio::process::Command::new("docker")
            .args(["exec", &cname, "cat", &cur])
            .output()
            .await
        {
            if out.status.success() {
                let content = String::from_utf8_lossy(&out.stdout).to_string();
                return Json(json!({ "ok": true, "scope": scope, "path": cur, "content": content, "size": out.stdout.len() })).into_response();
            }
        }
        return (StatusCode::NOT_FOUND, Json(json!({ "ok": false, "error": "容器内读取文件失败" }))).into_response();
    }
    match std::fs::read(&target) {
        Ok(bytes) => {
            let Ok(content) = String::from_utf8(bytes.clone()) else {
                return (StatusCode::UNSUPPORTED_MEDIA_TYPE, Json(json!({ "ok": false, "error": "该文件不是 UTF-8 文本" }))).into_response();
            };
            Json(json!({ "ok": true, "scope": scope, "path": cur, "content": content, "size": bytes.len() })).into_response()
        }
        Err(e) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": format!("读取文件失败: {e}") })),
        )
            .into_response(),
    }
}

pub async fn files_write_api(
    auth: AuthContext,
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(req): Json<FileWriteBody>,
) -> Response {
    let scope = req.scope.unwrap_or_else(|| "host".to_string());
    if !authorize_file_scope(&auth, &state, &scope, req.node_id.as_deref()).await { return StatusCode::FORBIDDEN.into_response(); }
    if let Some((ep, target_scope)) = resolve_remote_file_target(&state, &scope, req.node_id.as_deref()).await {
        let url = format!("{}/api/v1/files/write", ep.trim_end_matches('/'));
        let mut out = state.http.put(&url).json(&json!({
            "scope": target_scope,
            "path": req.path,
            "content": req.content,
            "contentBase64": req.content_base64,
        }));
        if let Some(a) = auth_header_owned(&headers) { out = out.header(header::AUTHORIZATION, a); }
        if let Ok(resp) = out.send().await {
            if let Ok(v) = resp.json::<serde_json::Value>().await {
                return Json(v).into_response();
            }
        }
        return (StatusCode::BAD_GATEWAY, Json(json!({ "ok": false, "error": "远端节点文件写入代理失败" }))).into_response();
    }
    let Ok((target, cur, _)) = resolve_scoped_path(&state, &scope, &req.path) else { return StatusCode::FORBIDDEN.into_response(); };
    if let Some(cname) = running_instance_container(&state, &scope).await {
        let data_bytes = if let Some(b64) = req.content_base64.as_ref() {
            use base64::Engine;
            base64::engine::general_purpose::STANDARD.decode(b64.trim()).unwrap_or_default()
        } else {
            req.content.clone().into_bytes()
        };
        let mut child = tokio::process::Command::new("docker")
            .args(["exec", "-i", &cname, "sh", "-c", &format!("mkdir -p \"$(dirname '{}')\" && cat > '{}'", cur.replace('\'', ""), cur.replace('\'', ""))])
            .stdin(std::process::Stdio::piped())
            .spawn()
            .ok();
        if let Some(mut ch) = child.take() {
            if let Some(mut stdin) = ch.stdin.take() {
                use tokio::io::AsyncWriteExt;
                let _ = stdin.write_all(&data_bytes).await;
            }
            if let Ok(st) = ch.wait().await {
                if st.success() {
                    return Json(json!({ "ok": true, "scope": scope, "path": cur, "size": data_bytes.len() })).into_response();
                }
            }
        }
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "ok": false, "error": "写入容器文件失败" }))).into_response();
    }
    if let Some(p) = target.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    let bytes = match req.content_base64 {
        Some(encoded) => match base64::engine::general_purpose::STANDARD.decode(encoded) {
            Ok(bytes) => bytes,
            Err(_) => return StatusCode::BAD_REQUEST.into_response(),
        },
        None => req.content.into_bytes(),
    };
    match std::fs::write(&target, &bytes) {
        Ok(_) => {
            state
                .emit_event("ok", "文件", format!("已保存 {cur} ({} bytes)", bytes.len()))
                .await;
            Json(json!({ "ok": true, "scope": scope, "path": cur, "size": bytes.len() })).into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": format!("保存文件失败: {e}") })),
        )
            .into_response(),
    }
}
