use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;

use chrono::Utc;
use serde_json::{json, Value};
use tokio::process::Command;

static LOG_LOCK: OnceLock<std::sync::Mutex<()>> = OnceLock::new();

pub fn log_file_path() -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".cyanbox").join("logs").join("cyanbox.log")
}

pub fn init_structured_logging() {
    let path = log_file_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if !path.exists() {
        let _ = OpenOptions::new().create(true).append(true).open(&path);
    }
    #[cfg(target_os = "linux")]
    {
        let link = Path::new("/tmp/cyanbox.log");
        let _ = fs::remove_file(link);
        let _ = std::os::unix::fs::symlink(&path, link);
    }
}

pub fn log_event(category: &str, level: &str, fields: Value) {
    let path = log_file_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut obj = match fields {
        Value::Object(m) => m,
        other => {
            let mut m = serde_json::Map::new();
            m.insert("detail".to_string(), other);
            m
        }
    };
    obj.insert("ts".to_string(), json!(Utc::now().to_rfc3339()));
    obj.insert("level".to_string(), json!(level));
    obj.insert("category".to_string(), json!(category));

    let line = serde_json::to_string(&Value::Object(obj)).unwrap_or_else(|_| "{}".to_string());
    let lock = LOG_LOCK.get_or_init(|| std::sync::Mutex::new(()));
    if let Ok(_guard) = lock.lock() {
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
            let _ = writeln!(f, "{line}");
        }
    }
}

pub fn read_system_log_lines(limit: usize) -> Vec<String> {
    let path = log_file_path();
    let Ok(bytes) = fs::read(&path) else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&bytes);
    let all: Vec<String> = text.lines().map(|s| s.to_string()).collect();
    let n = limit.clamp(1, 5000);
    if all.len() <= n {
        all
    } else {
        all[all.len() - n..].to_vec()
    }
}

fn truncate_str(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes;
    while !s.is_char_boundary(end) && end > 0 {
        end -= 1;
    }
    format!("{}...(truncated)", &s[..end])
}

pub async fn run_logged_command(
    program: &str,
    resolved_bin: Option<&Path>,
    args: &[&str],
    envs: &[(&str, &str)],
    cwd: Option<&Path>,
) -> anyhow::Result<std::process::Output> {
    let bin = resolved_bin
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| program.to_string());
    let mut cmd = Command::new(&bin);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in envs {
        cmd.env(k, v);
    }
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    let out = cmd.output().await?;
    let code = out.status.code().unwrap_or(-1);
    let stdout_s = String::from_utf8_lossy(&out.stdout);
    let stderr_s = String::from_utf8_lossy(&out.stderr);
    log_event(
        "sidecar_cmd",
        if out.status.success() { "info" } else { "error" },
        json!({
            "program": program,
            "bin": bin,
            "argv": args,
            "exit_code": code,
            "stdout": truncate_str(&stdout_s, 4096),
            "stderr": truncate_str(&stderr_s, 4096),
        }),
    );
    Ok(out)
}
