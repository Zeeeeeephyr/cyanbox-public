use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::net::TcpStream;
use tokio::process::Command;
use tracing::{info, warn};

use crate::state::AppState;

#[cfg(target_os = "linux")]
const EMBEDDED_COMMONS: &[u8] = include_bytes!("../vendor/wuyuan/linux/commons");
#[cfg(target_os = "windows")]
const EMBEDDED_COMMONS: &[u8] = include_bytes!("../vendor/wuyuan/windows/commons.exe");
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
const EMBEDDED_COMMONS: &[u8] = &[];

pub fn commons_binary_name() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "commons.exe"
    }
    #[cfg(not(target_os = "windows"))]
    {
        "commons"
    }
}

pub fn extract_embedded_commons(bin_dir: &Path) -> Option<PathBuf> {
    if EMBEDDED_COMMONS.is_empty() {
        return None;
    }
    let target = bin_dir.join(commons_binary_name());
    let needs_write = match std::fs::metadata(&target) {
        Ok(m) => m.len() != EMBEDDED_COMMONS.len() as u64,
        Err(_) => true,
    };
    if needs_write {
        if let Err(e) = std::fs::write(&target, EMBEDDED_COMMONS) {
            warn!("释放内嵌 commons 失败: {e}");
            return None;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755));
        }
        info!("已释放内嵌无垣网关二进制至 {}", target.display());
    }
    Some(target)
}

pub fn resolve_sidecar_binary(name: &str) -> Option<(PathBuf, Option<PathBuf>)> {
    let fname = if cfg!(target_os = "windows") && !name.to_ascii_lowercase().ends_with(".exe") {
        format!("{name}.exe")
    } else {
        name.to_string()
    };

    let mut search_dirs: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            search_dirs.push(dir.join("bin"));
        }
    }
    search_dirs.push(PathBuf::from("./bin"));
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        search_dirs.push(PathBuf::from(home).join(".cyanbox").join("bin"));
    }
    #[cfg(target_os = "linux")]
    search_dirs.push(PathBuf::from("/opt/cyanbox/bin"));

    for dir in search_dirs {
        let cand = dir.join(&fname);
        if cand.is_file() {
            return Some((cand, Some(dir)));
        }
    }

    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let p = dir.join(&fname);
            if p.is_file() {
                return Some((p, None));
            }
        }
    }
    None
}

pub fn resolve_binary(bin_dir: &Path, name: &str) -> Option<PathBuf> {
    let candidates = [
        bin_dir.join(name),
        #[cfg(target_os = "windows")]
        bin_dir.join(format!("{name}.exe")),
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("bin").join(name)))
            .unwrap_or_default(),
        #[cfg(unix)]
        dirs_home_bin(name),
    ];
    for c in candidates {
        if !c.as_os_str().is_empty() && c.is_file() {
            return Some(c);
        }
    }
    // Check PATH
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let p = dir.join(name);
            if p.is_file() {
                return Some(p);
            }
            #[cfg(target_os = "windows")]
            {
                let pw = dir.join(format!("{name}.exe"));
                if pw.is_file() {
                    return Some(pw);
                }
            }
        }
    }
    None
}

#[cfg(unix)]
fn dirs_home_bin(name: &str) -> PathBuf {
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".local/share/cyanbox/bin").join(name);
    }
    PathBuf::new()
}

async fn wait_tcp(port: u16, timeout_secs: u64) -> bool {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_secs);
    while tokio::time::Instant::now() < deadline {
        if TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    false
}

async fn record_pid(state: &AppState, name: &str, pid: u32, status: &str) {
    state.child_pids.write().await.insert(name.to_string(), pid);
    state
        .supervisor_status
        .write()
        .await
        .insert(name.to_string(), status.to_string());
}

async fn set_status(state: &AppState, name: &str, status: &str) {
    state
        .supervisor_status
        .write()
        .await
        .insert(name.to_string(), status.to_string());
}

pub async fn start_all_companions(state: AppState) {
    // Copy sibling binaries from exe/bin/ or ~/.local/share/cyanbox/bin if missing in data_dir/bin
    let _ = extract_embedded_commons(&state.config.bin_dir);
    sync_sibling_wuyuan_companions(&state.config.bin_dir);

    // Spawn WuYuan commons daemon
    let st_wy = state.clone();
    tokio::spawn(async move {
        start_wuyuan_daemon(&st_wy).await;
    });

    // Spawn dufs / sftpgo / whodb / soft-serve
    let st_tools = state.clone();
    tokio::spawn(async move {
        start_web_companions(&st_tools).await;
    });
}

fn sync_sibling_wuyuan_companions(bin_dir: &Path) {
    let names = ["caddy", "cloudflared", "tinyauth"];
    let exe_bin = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("bin")));
    for name in names {
        let dest = bin_dir.join(name);
        if dest.is_file() {
            continue;
        }
        let mut src_candidates = Vec::new();
        if let Some(ref eb) = exe_bin {
            src_candidates.push(eb.join(name));
        }
        #[cfg(unix)]
        src_candidates.push(dirs_home_bin(name));

        for src in src_candidates {
            if src.is_file() {
                if std::fs::copy(&src, &dest).is_ok() {
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        let _ = std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755));
                    }
                    break;
                }
            }
        }
    }
}

async fn persist_wuyuan_token(state: &AppState) -> String {
    let tok = crate::db::get_setting(&state.db, "wuyuan_hub_token")
        .await
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| crate::config::DEFAULT_WUYUAN_TOKEN.to_string());
    let _ = crate::db::set_setting(&state.db, "wuyuan_hub_token", &tok).await;
    if let Ok(home) = std::env::var("HOME") {
        let env_dir = std::path::PathBuf::from(home).join(".cyanbox");
        let _ = std::fs::create_dir_all(&env_dir);
        let env_path = env_dir.join(".env");
        let existing = std::fs::read_to_string(&env_path).unwrap_or_default();
        if !existing.contains("WUYUAN_HUB_TOKEN=") {
            let mut next = existing;
            if !next.is_empty() && !next.ends_with('\n') {
                next.push('\n');
            }
            next.push_str(&format!("WUYUAN_HUB_TOKEN={tok}\n"));
            let _ = std::fs::write(&env_path, next);
        }
    }
    tok
}

async fn start_wuyuan_daemon(state: &AppState) {
    let wy_token = persist_wuyuan_token(state).await;
    if wait_tcp(state.config.wuyuan_port, 1).await {
        set_status(state, "commons", "running (external)").await;
        return;
    }
    let Some(bin) = resolve_binary(&state.config.bin_dir, commons_binary_name()) else {
        set_status(state, "commons", "missing").await;
        return;
    };
    let home_bin = std::env::var("HOME")
        .map(|h| format!("{h}/.local/share/cyanbox/bin"))
        .unwrap_or_default();
    let path_env = if home_bin.is_empty() {
        format!(
            "{}:{}",
            state.config.bin_dir.display(),
            std::env::var("PATH").unwrap_or_default()
        )
    } else {
        format!(
            "{}:{home_bin}:{}",
            state.config.bin_dir.display(),
            std::env::var("PATH").unwrap_or_default()
        )
    };
    let mut command = Command::new(&bin);
    command.arg("daemon")
        .env("PATH", path_env)
        .env("COMMONS_CONTROL_ADDR", format!("127.0.0.1:{}", state.config.wuyuan_port))
        .env("WUYUAN_HUB_TOKEN", &wy_token)
        .env("COMMONS_GATEWAY_TOKEN", &wy_token)
        .current_dir(&state.config.bin_dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if state.config.wuyuan_port != 19527 {
        command.env("COMMONS_CONFIG_DIR", state.config.data_dir.join("commons"));
    }
    match command.spawn() {
        Ok(mut child) => {
            if let Some(pid) = child.id() {
                record_pid(state, "commons", pid, "starting").await;
            }
            if wait_tcp(state.config.wuyuan_port, 10).await {
                set_status(state, "commons", "running").await;
                info!("无垣网关守护进程已在 127.0.0.1:{} 就绪", state.config.wuyuan_port);
            } else {
                set_status(state, "commons", "unhealthy").await;
            }
            let _ = child.wait().await;
        }
        Err(e) => {
            warn!("启动无垣 commons 失败: {e}");
            set_status(state, "commons", "failed").await;
        }
    }
}

pub async fn sync_whodb_with_credentials(state: &AppState) {
    let Some(bin) = resolve_binary(&state.config.bin_dir, "whodb") else {
        set_status(state, "whodb", "missing").await;
        return;
    };
    let rows: Vec<(String, String, String, i64, String, String)> = sqlx::query_as(
        "SELECT name, engine, host, port, username, password FROM managed_databases ORDER BY created_at DESC",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let mut pg = Vec::new();
    let mut mysql = Vec::new();
    let mut mongo = Vec::new();
    let mut redis = Vec::new();

    for (name, engine, host, port, user, pass) in rows {
        let eng = engine.to_ascii_lowercase();
        let entry = serde_json::json!({
            "alias": name,
            "host": host,
            "port": port.to_string(),
            "user": user,
            "password": pass,
            "database": name,
        });
        if eng.contains("postgres") || eng == "pg" {
            pg.push(entry);
        } else if eng.contains("mysql") || eng.contains("mariadb") {
            mysql.push(entry);
        } else if eng.contains("mongo") {
            mongo.push(entry);
        } else if eng.contains("redis") {
            redis.push(entry);
        }
    }

    // Stop previous supervised whodb if we own its PID so updated env vars take effect
    if let Some(old_pid) = state.child_pids.write().await.remove("whodb") {
        #[cfg(unix)]
        let _ = Command::new("kill").arg("-TERM").arg(old_pid.to_string()).status().await;
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }

    // WhoDB requires a 64-char hex key (32 bytes)
    let raw_hex: String = state
        .config
        .node_id
        .as_bytes()
        .iter()
        .map(|b| format!("{:02x}", b))
        .collect();
    let enc_key = format!("{:0<64}", raw_hex);
    let enc_key = &enc_key[..64];

    let mut cmd = Command::new(&bin);
    cmd.env("PORT", state.config.whodb_port.to_string())
        .env("WHODB_PORT", state.config.whodb_port.to_string())
        .env("WHODB_LOG_LEVEL", "warn")
        .env("WHODB_ENCRYPTION_KEY", enc_key);

    if !pg.is_empty() {
        cmd.env("WHODB_POSTGRES", serde_json::to_string(&pg).unwrap_or_default());
    }
    if !mysql.is_empty() {
        cmd.env("WHODB_MYSQL", serde_json::to_string(&mysql).unwrap_or_default());
    }
    if !mongo.is_empty() {
        cmd.env("WHODB_MONGODB", serde_json::to_string(&mongo).unwrap_or_default());
    }
    if !redis.is_empty() {
        cmd.env("WHODB_REDIS", serde_json::to_string(&redis).unwrap_or_default());
    }

    if let Ok(child) = cmd.stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        if let Some(pid) = child.id() {
            record_pid(state, "whodb", pid, "running").await;
        }
        std::mem::forget(child);
        let _ = wait_tcp(state.config.whodb_port, 5).await;
    }
}

async fn start_web_companions(state: &AppState) {
    // 1. dufs for host / instances root file serving
    if !wait_tcp(state.config.dufs_port, 1).await {
        if let Some(bin) = resolve_binary(&state.config.bin_dir, "dufs") {
            let root = state.config.data_dir.clone();
            if let Ok(child) = Command::new(&bin)
                .arg(&root)
                .arg("--bind")
                .arg("127.0.0.1")
                .arg("--port")
                .arg(state.config.dufs_port.to_string())
                .arg("--allow-all")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                if let Some(pid) = child.id() {
                    record_pid(state, "dufs", pid, "running").await;
                }
                std::mem::forget(child);
            }
        } else {
            set_status(state, "dufs", "missing").await;
        }
    }

    // 2. sftpgo portable mode
    if !wait_tcp(state.config.sftpgo_port, 1).await {
        if let Some(bin) = resolve_binary(&state.config.bin_dir, "sftpgo") {
            let sg_dir = state.config.data_dir.join("sftpgo");
            let _ = std::fs::create_dir_all(&sg_dir);
            if let Ok(child) = Command::new(&bin)
                .args([
                    "portable",
                    "--directory",
                ])
                .arg(&state.config.data_dir)
                .args(["--httpd-port", &state.config.sftpgo_port.to_string()])
                .env("SFTPGO_HTTPD__BINDINGS__0__PORT", state.config.sftpgo_port.to_string())
                .env("SFTPGO_HTTPD__BINDINGS__0__ADDRESS", "127.0.0.1")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                if let Some(pid) = child.id() {
                    record_pid(state, "sftpgo", pid, "running").await;
                }
                std::mem::forget(child);
            }
        } else {
            set_status(state, "sftpgo", "missing").await;
        }
    }

    // 3. whodb (with pre-injected credentials & WHODB_ENCRYPTION_KEY)
    if !wait_tcp(state.config.whodb_port, 1).await {
        sync_whodb_with_credentials(state).await;
    }

    // 4. soft-serve git server
    if let Some(bin) = resolve_binary(&state.config.bin_dir, "soft") {
        let git_dir = state.config.data_dir.join("git");
        let key_dir = git_dir.join("ssh");
        let key_path = key_dir.join("cyanbox_control_ed25519");
        if let Err(e) = std::fs::create_dir_all(&key_dir) {
            warn!("创建 Git 密钥目录失败: {e}");
            return;
        }
        if !key_path.is_file() {
            match Command::new("ssh-keygen").args(["-q", "-t", "ed25519", "-N", "", "-f"]).arg(&key_path).status().await {
                Ok(status) if status.success() => {},
                other => { warn!("生成 Git 管理密钥失败: {other:?}"); return; }
            }
        }
        let public_key = match std::fs::read_to_string(key_path.with_extension("pub")) {
            Ok(key) => key,
            Err(e) => { warn!("读取 Git 公钥失败: {e}"); return; }
        };
        let norm_ctrl_key = public_key.split_whitespace().take(2).collect::<Vec<_>>().join(" ");
        let mut init_keys = vec![norm_ctrl_key.clone()];
        if let Ok(home) = std::env::var("HOME") {
            for cand in [".ssh/id_ed25519.pub", ".ssh/id_rsa.pub"] {
                if let Ok(k) = std::fs::read_to_string(std::path::PathBuf::from(&home).join(cand)) {
                    let kt = k.split_whitespace().take(2).collect::<Vec<_>>().join(" ");
                    if !kt.is_empty() && !init_keys.contains(&kt) {
                        init_keys.push(kt);
                    }
                }
            }
        }
        let init_keys_env = init_keys.join("\n");
        let ss_db = git_dir.join("soft-serve.db");
        let mut db_updated = false;
        if ss_db.is_file() {
            if let Ok(pool) = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect(&format!("sqlite://{}", ss_db.display())).await {
                let _ = sqlx::query("INSERT OR IGNORE INTO users(username, admin, created_at, updated_at) VALUES('admin', 1, datetime('now'), datetime('now'))").execute(&pool).await;
                let _ = sqlx::query("UPDATE users SET admin = 1 WHERE username = 'admin'").execute(&pool).await;
                if let Ok(uid) = sqlx::query_scalar::<_, i64>("SELECT id FROM users WHERE username = 'admin'").fetch_one(&pool).await {
                    for k in &init_keys {
                        let exists: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM public_keys WHERE user_id = ? AND public_key = ?")
                            .bind(uid)
                            .bind(k)
                            .fetch_one(&pool)
                            .await
                            .unwrap_or(0);
                        if exists == 0 {
                            let _ = sqlx::query("INSERT OR IGNORE INTO public_keys(user_id, public_key, created_at, updated_at) VALUES(?, ?, datetime('now'), datetime('now'))")
                                .bind(uid)
                                .bind(k)
                                .execute(&pool)
                                .await;
                            db_updated = true;
                        }
                    }
                }
            }
        }
        let already_up = wait_tcp(state.config.soft_serve_http_port, 1).await;
        if already_up && db_updated {
            let _ = Command::new("pkill").args(["-x", "soft"]).status().await;
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
        if !already_up || db_updated {
            if let Ok(child) = Command::new(&bin)
                .args(["serve"])
                .env("SOFT_SERVE_DATA_PATH", &git_dir)
                .env("SOFT_SERVE_INITIAL_ADMIN_KEYS", &init_keys_env)
                .env("SOFT_SERVE_SSH_LISTEN_ADDR", format!("127.0.0.1:{}", state.config.soft_serve_ssh_port))
                .env("SOFT_SERVE_HTTP_LISTEN_ADDR", format!("127.0.0.1:{}", state.config.soft_serve_http_port))
                .env("SOFT_SERVE_HTTP_PUBLIC_URL", format!("http://127.0.0.1:{}", state.config.soft_serve_http_port))
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                if let Some(pid) = child.id() {
                    record_pid(state, "soft-serve", pid, "running").await;
                }
                std::mem::forget(child);
            }
        }
    } else {
        set_status(state, "soft-serve", "missing").await;
    }
    if wait_tcp(state.config.soft_serve_ssh_port, 15).await {
        if let Err(e) = crate::gitci::ensure_registered(state).await {
            warn!("登记 Soft-Serve 管理公钥失败: {e}");
        }
    }
}
