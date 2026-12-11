use std::path::{Component, Path, PathBuf};
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use tokio::{io::{AsyncBufReadExt, BufReader}, process::Command};
use std::process::Stdio;
use crate::{state::AppState, supervisor::resolve_binary};

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 80 && name.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.')) && name != "." && name != ".." && !name.contains("..")
}

fn shell_quote(s: &str) -> String { format!("'{}'", s.replace('\'', "'\\''")) }

fn ssh_config(state: &AppState) -> Result<String> {
    let dir = state.config.data_dir.join("git").join("ssh");
    let key = dir.join("cyanbox_control_ed25519");
    let host_key = std::fs::read_to_string(dir.join("soft_serve_host_ed25519.pub"))
        .context("读取 Soft-Serve 主机公钥失败")?;
    let known = dir.join("cyanbox_known_hosts");
    std::fs::write(&known, format!("[127.0.0.1]:{} {}\n", state.config.soft_serve_ssh_port, host_key.trim()))?;
    if !key.is_file() { bail!("Git 管理密钥尚未就绪"); }
    Ok(format!("ssh -o BatchMode=yes -o StrictHostKeyChecking=yes -o UserKnownHostsFile={} -o IdentitiesOnly=yes -i {}", shell_quote(&known.to_string_lossy()), shell_quote(&key.to_string_lossy())))
}

async fn output(cmd: &mut Command, what: &str) -> Result<String> {
    let result = cmd.output().await.with_context(|| format!("{what}启动失败"))?;
    if !result.status.success() { bail!("{what}失败: {}", String::from_utf8_lossy(&result.stderr).trim()); }
    Ok(String::from_utf8_lossy(&result.stdout).trim().to_string())
}

async fn ssh(state: &AppState, args: &[&str]) -> Result<String> {
    let dir = state.config.data_dir.join("git").join("ssh");
    let _ = ssh_config(state)?;
    let mut cmd = Command::new("ssh");
    cmd.args(["-o", "BatchMode=yes", "-o", "StrictHostKeyChecking=yes", "-o", "IdentitiesOnly=yes", "-o"])
        .arg(format!("UserKnownHostsFile={}", dir.join("cyanbox_known_hosts").display()))
        .arg("-i").arg(dir.join("cyanbox_control_ed25519"))
        .arg("-p").arg(state.config.soft_serve_ssh_port.to_string()).arg("admin@127.0.0.1").args(args);
    output(&mut cmd, "Soft-Serve SSH").await
}

pub async fn ensure_registered(state: &AppState) -> Result<()> {
    let key = std::fs::read_to_string(state.config.data_dir.join("git/ssh/cyanbox_control_ed25519.pub"))?;
    let fields: Vec<_> = key.split_whitespace().take(2).collect();
    if fields.len() != 2 || fields[0] != "ssh-ed25519" { bail!("Git 管理公钥格式无效"); }
    let existing = ssh(state, &["pubkey", "list"]).await?;
    if !existing.contains(fields[1]) {
        let quoted = format!("'{} {}'", fields[0], fields[1]);
        ssh(state, &["user", "add-pubkey", "admin", &quoted]).await?;
    }
    Ok(())
}

fn repo_path(state: &AppState, name: &str) -> Result<PathBuf> {
    if !valid_name(name) { bail!("仓库名仅支持字母、数字、点、连字符和下划线"); }
    Ok(state.config.data_dir.join("git").join("cyanbox-repos").join(name))
}

pub async fn list(state: &AppState) -> Result<Value> {
    let listing = ssh(state, &["repo", "list"]).await?;
    let repos: Vec<Value> = listing.lines().filter(|s| valid_name(s.trim())).map(|s| {
        let name = s.trim();
        json!({"name": name, "sshUrl": format!("ssh://admin@127.0.0.1:{}/{name}", state.config.soft_serve_ssh_port)})
    }).collect();
    Ok(json!({"ok": true, "repos": repos}))
}

pub async fn commit(state: &AppState, v: &Value) -> Result<Value> {
    let name = v["name"].as_str().context("缺少仓库名")?;
    let dir = repo_path(state, name)?;
    let config = ssh_config(state)?;
    let listing = ssh(state, &["repo", "list"]).await?;
    if !listing.lines().any(|s| s.trim() == name) { ssh(state, &["repo", "create", name, "-p"]).await?; }
    if !dir.join(".git").is_dir() {
        if dir.exists() { bail!("工作目录已存在但不是 Git 仓库"); }
        std::fs::create_dir_all(dir.parent().context("无仓库父目录")?)?;
        let url = format!("ssh://admin@127.0.0.1:{}/{name}", state.config.soft_serve_ssh_port);
        output(Command::new("git").arg("clone").arg(&url).arg(&dir).env("GIT_SSH_COMMAND", &config), "克隆私有仓库").await?;
    }
    if let Some(files) = v["files"].as_array() {
        for file in files {
            let path = file["path"].as_str().context("缺少文件路径")?;
            let content = file["content"].as_str().context("缺少文件内容")?;
            let mut dest = dir.clone();
            for component in Path::new(path).components() {
                let Component::Normal(segment) = component else { bail!("不允许的文件路径"); };
                if segment == ".git" { bail!("禁止写入 .git"); }
                dest.push(segment);
                if std::fs::symlink_metadata(&dest).map(|m| m.file_type().is_symlink()).unwrap_or(false) { bail!("不允许符号链接"); }
            }
            if dest == dir { bail!("文件路径不能为空"); }
            std::fs::create_dir_all(dest.parent().context("文件无父目录")?)?;
            std::fs::write(dest, content)?;
        }
    }
    let wf_path = dir.join(".github/workflows/ci.yml");
    if !wf_path.is_file() {
        std::fs::create_dir_all(wf_path.parent().context("无工作流目录")?)?;
        let cname = format!("cyanbox-git-{name}");
        let default_wf = format!(
            "name: cyanbox-deploy\non: [push]\njobs:\n  deploy:\n    runs-on: self-hosted\n    steps:\n      - name: Deploy persistent service\n        run: |\n          if [ -f compose.yaml ] || [ -f docker-compose.yml ]; then\n            docker compose up -d\n          else\n            docker rm -f {cname} >/dev/null 2>&1 || true\n            docker run -d --name {cname} --label cyanbox.managed=true --restart unless-stopped nginx:alpine\n          fi\n"
        );
        std::fs::write(wf_path, default_wf)?;
    }
    output(Command::new("git").args(["add", "--all"]).current_dir(&dir), "暂存文件").await?;
    let msg = v["message"].as_str().unwrap_or("chore: commit via CyanBox");
    output(Command::new("git").args(["-c", "user.name=CyanBox CI", "-c", "user.email=ci@cyanbox.local", "commit", "--allow-empty", "-m", msg]).current_dir(&dir), "创建提交").await?;
    output(Command::new("git").args(["push", "origin", "HEAD:refs/heads/main"]).current_dir(&dir).env("GIT_SSH_COMMAND", config), "推送私有仓库").await?;
    Ok(json!({"ok": true, "repo": {"name": name, "sshUrl": format!("ssh://admin@127.0.0.1:{}/{name}",state.config.soft_serve_ssh_port)}}))
}

pub async fn action(state: &AppState, name: &str) -> Result<Value> {
    let dir = repo_path(state, name)?;
    if !dir.join(".git").is_dir() { bail!("请先克隆或创建私有仓库"); }
    let config = ssh_config(state)?;
    output(Command::new("git").args(["pull", "--ff-only", "origin", "main"]).current_dir(&dir).env("GIT_SSH_COMMAND", config), "更新私有仓库").await?;
    let act = resolve_binary(&state.config.bin_dir, "act").context("未安装 act")?;
    let mut child = Command::new(act).args(["push", "--workflows", ".github/workflows", "-P", "self-hosted=-self-hosted"])
        .current_dir(&dir).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let stdout = child.stdout.take().context("无法读取 Action 输出")?;
    let stderr = child.stderr.take().context("无法读取 Action 错误输出")?;
    let s1 = state.clone(); let s2 = state.clone();
    let out = tokio::spawn(async move { stream(s1, stdout).await });
    let err = tokio::spawn(async move { stream(s2, stderr).await });
    let status = child.wait().await?;
    let logs = format!("{}{}", out.await??, err.await??);
    if !status.success() { bail!("Action 失败 ({status}): {logs}"); }
    sync_managed_docker_instances(state).await;
    Ok(json!({"ok": true, "exitCode": status.code(), "output": logs}))
}

pub async fn sync_managed_docker_instances(state: &AppState) {
    let _ = sqlx::query("DELETE FROM instances WHERE name LIKE 'db-%' OR name LIKE 'cyanbox-db-%'")
        .execute(&state.db)
        .await;
    let db_cids: Vec<(String, String)> = sqlx::query_as("SELECT name, container_id FROM managed_databases")
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();
    let Ok(out) = crate::logging::run_logged_command(
        "docker",
        None,
        &[
            "ps",
            "-a",
            "--format",
            "{{.ID}}\t{{.Names}}\t{{.Image}}\t{{.Label \"cyanbox.managed\"}}\t{{.Label \"com.docker.compose.project\"}}\t{{.State}}",
        ],
        &[],
        None,
    )
    .await
    else {
        return;
    };
    if !out.status.success() {
        return;
    }
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 3 {
            continue;
        }
        let cid = parts[0].trim();
        let raw_name = parts[1].trim();
        let image = parts[2].trim();
        let managed = parts.get(3).map(|s| s.trim() == "true").unwrap_or(false);
        let proj = parts.get(4).map(|s| s.trim()).unwrap_or("");
        let cstate = parts.get(5).map(|s| s.trim()).unwrap_or("running");
        if raw_name.starts_with("cyanbox-komodo-")
            || raw_name.starts_with("cyanbox-db-")
            || raw_name.starts_with("db-")
            || db_cids.iter().any(|(dn, dc)| {
                (!dc.is_empty() && (cid.starts_with(dc) || dc.starts_with(cid) || raw_name == dc))
                    || raw_name == format!("cyanbox-db-{dn}")
            })
        {
            continue;
        }
        let is_cyanbox = managed || raw_name.starts_with("cyanbox-") || proj.starts_with("cyanbox-");
        let tpl_tag = if is_cyanbox { "git-action" } else { "host-docker" };
        let inst_name = raw_name.strip_prefix("cyanbox-").unwrap_or(raw_name);
        let real_ports = inspect_container_host_ports(cid).await;
        let primary_port = real_ports.first().map(|p| p.1).unwrap_or(0) as i64;
        let mapped_status = match cstate {
            "running" => "running",
            "exited" | "dead" | "created" => "stopped",
            other => other,
        };

        let existing: Option<(String, i64)> =
            sqlx::query_as("SELECT id, primary_port FROM instances WHERE name = ?")
                .bind(inst_name)
                .fetch_optional(&state.db)
                .await
                .ok()
                .flatten();

        let inst_id = if let Some((eid, old_pp)) = existing {
            let new_pp = if primary_port > 0 { primary_port } else { old_pp };
            let _ = sqlx::query("UPDATE instances SET status = ?, primary_port = ?, runtime_ref = ? WHERE id = ?")
                .bind(mapped_status)
                .bind(new_pp)
                .bind(raw_name)
                .bind(&eid)
                .execute(&state.db)
                .await;
            eid
        } else {
            let id = format!("dk-{}", &cid.chars().take(8).collect::<String>());
            let now = chrono::Utc::now().to_rfc3339();
            let pp = if primary_port > 0 { primary_port } else { 0 };
            let _ = sqlx::query(
                "INSERT INTO instances(id, name, kind, engine, template_id, image, status, ip, primary_port, cpus, memory_mib, disk_mib, tenant_id, node_id, runtime_ref, created_at) VALUES(?, ?, 'container', 'kiri-docker', ?, ?, ?, '127.0.0.1', ?, 1, 512, 4096, 'default', ?, ?, ?)",
            )
            .bind(&id)
            .bind(inst_name)
            .bind(tpl_tag)
            .bind(image)
            .bind(mapped_status)
            .bind(pp)
            .bind(&state.config.node_id)
            .bind(raw_name)
            .bind(&now)
            .execute(&state.db)
            .await;
            id
        };

        for (cport, hport, proto) in real_ports {
            let pb_id = format!("pb-{}-{}", &inst_id, cport);
            let loopback = format!("127.0.0.1:{hport}");
            let label = if cport == 22 { "SSH" } else { "Docker 映射端口" };
            let _ = sqlx::query(
                "INSERT INTO port_bindings(id, instance_id, container_port, host_port, proto, loopback, source, label) VALUES(?, ?, ?, ?, ?, ?, 'docker inspect', ?) ON CONFLICT(instance_id, container_port, proto) DO UPDATE SET host_port = excluded.host_port, loopback = excluded.loopback, source = excluded.source",
            )
            .bind(&pb_id)
            .bind(&inst_id)
            .bind(cport as i64)
            .bind(hport as i64)
            .bind(&proto)
            .bind(&loopback)
            .bind(label)
            .execute(&state.db)
            .await;
        }
    }
}

pub async fn inspect_container_host_ports(container_ref: &str) -> Vec<(u16, u16, String)> {
    let mut result = Vec::new();
    let Ok(out) = Command::new("docker")
        .args(["inspect", container_ref])
        .output()
        .await
    else {
        return result;
    };
    if !out.status.success() {
        return result;
    }
    let Ok(arr) = serde_json::from_slice::<Vec<Value>>(&out.stdout) else {
        return result;
    };
    let Some(first) = arr.first() else {
        return result;
    };
    let mut seen = std::collections::HashSet::new();
    for map_opt in [
        first["NetworkSettings"]["Ports"].as_object(),
        first["HostConfig"]["PortBindings"].as_object(),
    ] {
        if let Some(map) = map_opt {
            for (k, v) in map {
                let mut split = k.split('/');
                let Ok(cport) = split.next().unwrap_or("").parse::<u16>() else {
                    continue;
                };
                let proto = split.next().unwrap_or("tcp").to_string();
                if let Some(bindings) = v.as_array() {
                    for b in bindings {
                        if let Some(hp_str) = b["HostPort"].as_str() {
                            if let Ok(hport) = hp_str.parse::<u16>() {
                                if hport > 0 && seen.insert((cport, hport)) {
                                    let p = if proto == "tcp" && matches!(cport, 80 | 443 | 3000 | 5000 | 6080 | 8000 | 8080 | 8090 | 8888 | 9000) {
                                        "http".to_string()
                                    } else {
                                        proto.clone()
                                    };
                                    result.push((cport, hport, p));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    result
}

async fn stream<R: tokio::io::AsyncRead + Unpin>(state: AppState, input: R) -> Result<String> {
    let mut lines = BufReader::new(input).lines(); let mut logs = String::new();
    while let Some(line) = lines.next_line().await? {
        state.emit_event("info", "CI/CD", &line).await;
        logs.push_str(&line); logs.push('\n');
    }
    Ok(logs)
}

pub async fn list_ssh_keys(state: &AppState) -> Result<Vec<Value>> {
    let _ = ensure_registered(state).await;
    let raw = ssh(state, &["pubkey", "list"]).await.unwrap_or_default();
    let mut keys = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || !trimmed.starts_with("ssh-") && !trimmed.starts_with("ecdsa-") {
            continue;
        }
        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        if parts.len() >= 2 {
            let key_type = parts[0];
            let key_body = parts[1];
            let comment = if parts.len() > 2 { parts[2..].join(" ") } else { String::new() };
            let preview = if key_body.len() > 24 {
                format!("{}...{}", &key_body[..12], &key_body[key_body.len() - 10..])
            } else {
                key_body.to_string()
            };
            keys.push(json!({
                "key": format!("{key_type} {key_body}"),
                "fullKey": trimmed,
                "type": key_type,
                "preview": preview,
                "comment": comment,
            }));
        }
    }
    Ok(keys)
}

pub async fn add_ssh_key(state: &AppState, raw_key: &str) -> Result<()> {
    let _ = ensure_registered(state).await;
    let parts: Vec<&str> = raw_key.trim().split_whitespace().collect();
    if parts.len() < 2 || (!parts[0].starts_with("ssh-") && !parts[0].starts_with("ecdsa-")) {
        bail!("无效的 SSH 公钥格式 (需以 ssh-ed25519 / ssh-rsa / ecdsa-sha2-* 开头)");
    }
    let clean_key = format!("{} {}", parts[0], parts[1]);
    let quoted = format!("'{}'", clean_key);
    if ssh(state, &["user", "add-pubkey", "admin", &quoted]).await.is_ok() {
        return Ok(());
    }
    // Direct SQLite fallback into soft-serve.db when SSH admin auth is not yet seeded
    let ss_db = state.config.data_dir.join("git").join("soft-serve.db");
    if ss_db.is_file() {
        if let Ok(pool) = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect(&format!("sqlite://{}", ss_db.display()))
            .await
        {
            let _ = sqlx::query("INSERT OR IGNORE INTO users(username, admin, created_at, updated_at) VALUES('admin', 1, datetime('now'), datetime('now'))")
                .execute(&pool)
                .await;
            if let Ok(uid) = sqlx::query_scalar::<_, i64>("SELECT id FROM users WHERE username = 'admin'")
                .fetch_one(&pool)
                .await
            {
                let _ = sqlx::query("INSERT OR IGNORE INTO public_keys(user_id, public_key, created_at, updated_at) VALUES(?, ?, datetime('now'), datetime('now'))")
                    .bind(uid)
                    .bind(&clean_key)
                    .execute(&pool)
                    .await;
                return Ok(());
            }
        }
    }
    bail!("Soft-Serve SSH 添加公钥失败")
}

pub async fn delete_repo(state: &AppState, name: &str) -> Result<()> {
    let _ = ensure_registered(state).await;
    let clean = name.trim().strip_prefix("admin/").unwrap_or(name.trim());
    if clean.is_empty() || !clean.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.')) {
        bail!("无效仓库名称");
    }
    ssh(state, &["repo", "delete", clean]).await?;
    Ok(())
}

pub async fn remove_ssh_key(state: &AppState, raw_key: &str) -> Result<()> {
    let _ = ensure_registered(state).await;
    let parts: Vec<&str> = raw_key.trim().split_whitespace().collect();
    if parts.len() < 2 {
        bail!("无效的 SSH 公钥");
    }
    let quoted = format!("'{} {}'", parts[0], parts[1]);
    ssh(state, &["user", "remove-pubkey", "admin", &quoted]).await?;
    Ok(())
}
