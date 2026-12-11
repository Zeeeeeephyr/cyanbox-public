use anyhow::{Context, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::auth::{hmac_sign_hex, hmac_verify_hex, sha256_hex};
use crate::compute::create_and_start_instance;
use crate::db::get_setting;
use crate::state::AppState;
use crate::wuyuan::expose_port_rule;

const RESERVED_PREFIXES: &[&str] = &[
    "admin", "administrator", "api", "www", "mail", "smtp", "imap", "pop",
    "ftp", "ssh", "root", "support", "abuse", "commons", "cyanbox", "hub-cyanbox",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(dead_code)]
pub struct SgRule {
    pub id: String,
    pub port: String,
    pub cidr: String,
    pub action: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorefrontApplyReq {
    pub plan_id: Option<String>,
    pub prefix: String,
    pub name: String,
    pub contact: String,
    pub purpose: String,
    pub disclaimer_accepted: Option<bool>,
    pub pay_mode: Option<String>,
    pub redeem_code: Option<String>,
    pub payment_id: Option<String>,
}

fn read_home_env_var(key: &str) -> Option<String> {
    let home = std::env::var("HOME").ok()?;
    let content = std::fs::read_to_string(std::path::PathBuf::from(home).join(".cyanbox/.env")).ok()?;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            if k.trim() == key {
                let val = v.trim().trim_matches('"').trim_matches('\'').to_string();
                if !val.is_empty() {
                    return Some(val);
                }
            }
        }
    }
    None
}

pub async fn prepay_storefront(state: &AppState, v: &Value) -> Result<Value> {
    let cpu = v["cpus"].as_f64().unwrap_or(2.0);
    let ram_gib = v["memoryMib"].as_f64().map(|m| m / 1024.0).or_else(|| v["ram"].as_f64()).unwrap_or(2.0);
    let disk_gib = v["diskMib"].as_f64().map(|d| d / 1024.0).or_else(|| v["disk"].as_f64()).unwrap_or(20.0);
    let bw = v["bandwidthMbps"].as_f64().or_else(|| v["bw"].as_f64()).unwrap_or(3.0);
    let base_yuan = v["amountYuan"]
        .as_i64()
        .filter(|&x| x > 0)
        .unwrap_or_else(|| {
            let bw_cost = if bw <= 5.0 { bw * 11.5 } else { 5.0 * 11.5 + (bw - 5.0) * 40.0 };
            (cpu * 12.0 + ram_gib * 7.5 + disk_gib * 0.18 + bw_cost).round().max(1.0) as i64
        });

    let active_cents: Vec<i64> = sqlx::query_scalar(
        "SELECT amount_cents FROM storefront_payments WHERE status = 'PENDING_PAYMENT'",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    let active_set: std::collections::HashSet<i64> = active_cents.into_iter().collect();

    let mut final_yuan = base_yuan;
    while active_set.contains(&(final_yuan * 100)) {
        final_yuan += 1;
    }
    let amount_cents = final_yuan * 100;
    let payment_id = format!("pay-{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
    let now = Utc::now().to_rfc3339();
    sqlx::query(
        "INSERT INTO storefront_payments(id, lease_id, amount_cents, channel, status, created_at) VALUES(?, '', ?, 'alipay', 'PENDING_PAYMENT', ?)",
    )
    .bind(&payment_id)
    .bind(amount_cents)
    .bind(&now)
    .execute(&state.db)
    .await?;

    Ok(json!({
        "ok": true,
        "paymentId": payment_id,
        "amountYuan": final_yuan,
        "amountCents": amount_cents,
        "qrUrl": "/assets/alipay-qr.jpg",
    }))
}

pub async fn payment_status_storefront(state: &AppState, payment_id: &str) -> Result<Value> {
    let row: Option<(String, i64, String)> = sqlx::query_as(
        "SELECT id, amount_cents, status FROM storefront_payments WHERE id = ?",
    )
    .bind(payment_id)
    .fetch_optional(&state.db)
    .await?;
    let Some((pid, cents, status)) = row else {
        anyhow::bail!("支付订单不存在");
    };
    Ok(json!({
        "ok": true,
        "paymentId": pid,
        "amountYuan": cents / 100,
        "amountCents": cents,
        "status": status,
    }))
}

pub async fn validate_redeem_code(state: &AppState, code: &str) -> Result<Value> {
    let clean = code.trim();
    if clean.is_empty() {
        anyhow::bail!("请输入兑换码");
    }
    let rc: Option<(String, i64, i64, i64)> = sqlx::query_as(
        "SELECT plan_id, duration_hours, max_uses, used_count FROM redeem_codes WHERE code = ?",
    )
    .bind(clean)
    .fetch_optional(&state.db)
    .await?;
    let Some((plan_id, duration_hours, max_uses, used_count)) = rc else {
        anyhow::bail!("兑换码无效或不存在");
    };
    if used_count >= max_uses {
        anyhow::bail!("该兑换码已达到最大使用次数");
    }
    Ok(json!({
        "ok": true,
        "valid": true,
        "code": clean,
        "planId": plan_id,
        "durationHours": duration_hours,
    }))
}

pub fn valid_prefix(raw: &str) -> bool {
    let p = raw.trim().to_lowercase();
    if p.len() < 2 || p.len() > 32 {
        return false;
    }
    if RESERVED_PREFIXES.contains(&p.as_str()) {
        return false;
    }
    p.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn plan_meta(plan_id: &str) -> (&'static str, &'static str, &'static str, u16) {
    match plan_id {
        "p-std" => ("标准微虚机", "2核 / 2G / 8G", "caddy", 8080),
        "p-perf" => ("高性能算力", "4核 / 8G / 16G", "caddy", 8080),
        "p-linux-desk" => ("Linux 云电脑", "2核 / 4G / 16G (DWM / XFCE)", "dwm", 6080),
        "p-win-ltsc" => ("Windows 云桌面", "4核 / 8G / 32G (XFCE WinXP)", "xfce", 6080),
        "p-redroid" => ("ReDroid 云手机", "4核 / 4G / 16G (Android 14)", "dev-android", 6080),
        _ => ("轻量容器", "1核 / 1G / 4G", "node", 8080),
    }
}

pub async fn apply_storefront(state: &AppState, req: StorefrontApplyReq) -> Result<Value> {
    let prefix = req.prefix.trim().to_lowercase();
    if !valid_prefix(&prefix) {
        anyhow::bail!("域名前缀格式无效或属于系统保留词（仅限 2-32 位小写字母、数字和连字符）");
    }
    if req.name.trim().is_empty() || req.contact.trim().is_empty() || req.purpose.trim().is_empty() {
        anyhow::bail!("名称/组织、联系方式与用途不能为空");
    }
    if req.disclaimer_accepted == Some(false) {
        anyhow::bail!("请先勾选确认服务免责声明");
    }

    let exists: Option<String> =
        sqlx::query_scalar("SELECT id FROM storefront_leases WHERE prefix = ?")
            .bind(&prefix)
            .fetch_optional(&state.db)
            .await?;
    if exists.is_some() {
        anyhow::bail!("该域名前缀 {prefix}-commons.3417087.xyz 已被占用");
    }

    let plan_id = req.plan_id.unwrap_or_else(|| "p-lite".to_string());
    let (plan_name, spec, _tpl_id, _port) = plan_meta(&plan_id);
    let id = format!("sf-{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
    let inst_id = format!("inst-{prefix}");
    let owner_token = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
    let owner_hash = sha256_hex(owner_token.as_bytes());
    let nonce = hex::encode(uuid::Uuid::new_v4().as_bytes());
    let nonce_hash = sha256_hex(nonce.as_bytes());
    let expires = Utc::now().timestamp_millis() + 86_400_000;
    let payload = format!("{prefix}.{expires}.{nonce}");
    let sig = hmac_sign_hex(&state.config.hmac_secret, &payload);
    let approval_token = format!("{payload}.{sig}");
    let approval_path = format!("/api/v1/storefront/approve?token={}", urlencoding::encode(&approval_token));
    let subdomain = format!("{prefix}-commons.3417087.xyz");
    let password = format!("Cb@{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
    let default_sg = json!([
        {"id": "sg1", "port": "22/TCP", "cidr": "0.0.0.0/0", "action": "ALLOW"},
        {"id": "sg2", "port": "80/TCP", "cidr": "0.0.0.0/0", "action": "ALLOW"},
        {"id": "sg3", "port": "443/TCP", "cidr": "0.0.0.0/0", "action": "ALLOW"},
        {"id": "sg4", "port": "6080/TCP", "cidr": "0.0.0.0/0", "action": "ALLOW"}
    ]);
    let now = Utc::now().to_rfc3339();

    // Reuse edge-gateway /api/records + /api/apply when EDGE_GATEWAY_URL is configured
    let mut mail_status = "LOCAL_SIGN".to_string();
    if let Some(edge_url) = get_setting(&state.db, "edge_gateway_url")
        .await
        .or_else(|| std::env::var("EDGE_GATEWAY_URL").ok())
        .filter(|s| !s.trim().is_empty())
    {
        let edge_base = edge_url.trim_end_matches('/');
        if let Ok(rec_resp) = state
            .http
            .post(format!("{edge_base}/api/records"))
            .json(&json!({ "prefix": prefix, "type": "A", "value": "0.0.0.0", "ttl": 300 }))
            .send()
            .await
        {
            if let Ok(rec_json) = rec_resp.json::<Value>().await {
                if let Some(edge_tok) = rec_json["token"].as_str() {
                    let _ = state
                        .http
                        .post(format!("{edge_base}/api/records/{prefix}/apply"))
                        .bearer_auth(edge_tok)
                        .json(&json!({
                            "name": req.name.trim(),
                            "contact": req.contact.trim(),
                            "purpose": req.purpose.trim(),
                        }))
                        .send()
                        .await;
                }
            }
        }
    }

    // Strictly require RESEND_API_KEY (from settings, process env, or ~/.cyanbox/.env)
    let resend_key = get_setting(&state.db, "resend_api_key")
        .await
        .or_else(|| std::env::var("RESEND_API_KEY").ok())
        .or_else(|| read_home_env_var("RESEND_API_KEY"))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let Some(key) = resend_key else {
        anyhow::bail!("未配置 RESEND_API_KEY，请在 ~/.cyanbox/.env 或系统设置中配置后再提交申请");
    };

    let hub_base = state.config.hub_url.split('?').next().unwrap_or(&state.config.hub_url).trim_end_matches('/');
    let full_approve = format!("{hub_base}{approval_path}");
    let mail_from = std::env::var("MAIL_FROM").unwrap_or_else(|_| "noreply@3417087.xyz".to_string());
    let mail_to = std::env::var("ADMIN_EMAIL").unwrap_or_else(|_| "admin@3417087.xyz".to_string());
    let sent = state
        .http
        .post("https://api.resend.com/emails")
        .bearer_auth(key)
        .json(&json!({
            "from": mail_from,
            "to": [mail_to],
            "subject": format!("波波云实例激活审批: {subdomain}"),
            "text": format!(
                "域名: {subdomain}\n套餐: {plan_name} ({spec})\n申请者: {}\n联系方式: {}\n用途: {}\n\n一键审批地址: {full_approve}",
                req.name.trim(), req.contact.trim(), req.purpose.trim()
            )
        }))
        .send()
        .await;
    match sent {
        Ok(r) if r.status().is_success() => {
            mail_status = "SENT".to_string();
        }
        Ok(r) => {
            let status_code = r.status();
            let err_body = r.text().await.unwrap_or_default();
            anyhow::bail!("Resend 审批邮件发送失败 ({status_code}): {err_body}");
        }
        Err(e) => {
            anyhow::bail!("Resend 审批邮件请求失败: {e}");
        }
    }

    let mut initial_status = "REVIEW".to_string();
    let mut amount_cents: i64 = 0;
    let mut expires_at = String::new();
    let redeem_code = req.redeem_code.clone().unwrap_or_default().trim().to_string();
    let payment_id = req.payment_id.clone().unwrap_or_default().trim().to_string();
    if !payment_id.is_empty() {
        let pay_row: Option<(i64, String)> = sqlx::query_as(
            "SELECT amount_cents, status FROM storefront_payments WHERE id = ?",
        )
        .bind(&payment_id)
        .fetch_optional(&state.db)
        .await?;
        let Some((p_cents, p_status)) = pay_row else {
            anyhow::bail!("支付订单不存在: {payment_id}");
        };
        if p_status != "PAID" {
            anyhow::bail!("支付订单尚未完成到账确认 (当前状态: {p_status})");
        }
        amount_cents = p_cents;
        let _ = sqlx::query("UPDATE storefront_payments SET status = 'CONSUMED', lease_id = ? WHERE id = ?")
            .bind(&id)
            .bind(&payment_id)
            .execute(&state.db)
            .await;
    } else if !redeem_code.is_empty() {
        let rc: Option<(String, i64, i64, i64)> = sqlx::query_as(
            "SELECT plan_id, duration_hours, max_uses, used_count FROM redeem_codes WHERE code = ?",
        )
        .bind(&redeem_code)
        .fetch_optional(&state.db)
        .await?;
        let Some((_rc_plan, dur_h, max_u, used_c)) = rc else {
            anyhow::bail!("兑换码无效或不存在");
        };
        if used_c >= max_u {
            anyhow::bail!("该兑换码已达到最大使用次数");
        }
        let _ = sqlx::query("UPDATE redeem_codes SET used_count = used_count + 1 WHERE code = ?")
            .bind(&redeem_code)
            .execute(&state.db)
            .await;
        expires_at = (Utc::now() + chrono::Duration::hours(dur_h)).to_rfc3339();
        initial_status = "REVIEW".to_string();
    } else if plan_id == "trial" || plan_id == "p-lite" {
        expires_at = (Utc::now() + chrono::Duration::hours(24)).to_rfc3339();
    }

    sqlx::query(
        r#"INSERT INTO storefront_leases
           (id, instance_id, prefix, plan_id, plan_name, spec, name, contact, purpose, status, mail_status, owner_token_hash, approval_nonce_hash, approval_expires, username, password, wuyuan_url, sg_rules_json, amount_cents, expires_at, redeem_code, created_at)
           VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'cyan', ?, ?, ?, ?, ?, ?, ?)"#,
    )
    .bind(&id)
    .bind(&inst_id)
    .bind(&prefix)
    .bind(&plan_id)
    .bind(plan_name)
    .bind(spec)
    .bind(req.name.trim())
    .bind(req.contact.trim())
    .bind(req.purpose.trim())
    .bind(&initial_status)
    .bind(&mail_status)
    .bind(&owner_hash)
    .bind(&nonce_hash)
    .bind(expires)
    .bind(&password)
    .bind(format!("https://{subdomain}"))
    .bind(default_sg.to_string())
    .bind(amount_cents)
    .bind(&expires_at)
    .bind(&redeem_code)
    .bind(&now)
    .execute(&state.db)
    .await?;

    if initial_status == "PENDING_PAYMENT" {
        let pid = format!("pay-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
        let _ = sqlx::query(
            "INSERT INTO storefront_payments(id, lease_id, amount_cents, channel, status, created_at) VALUES(?, ?, ?, 'alipay', 'PENDING_PAYMENT', ?)",
        )
        .bind(&pid)
        .bind(&id)
        .bind(amount_cents)
        .bind(&now)
        .execute(&state.db)
        .await;
    }

    state
        .emit_event("ok", "波波云", format!("收到免登录实例申请 {subdomain} -> {initial_status} ({mail_status})"))
        .await;

    Ok(json!({
        "ok": true,
        "id": id,
        "leaseId": id,
        "ownerToken": owner_token,
        "status": initial_status,
        "amountCents": amount_cents,
        "expiresAt": expires_at,
        "mailStatus": mail_status,
        "subdomain": subdomain,
        "approvalPath": approval_path
    }))
}

pub async fn approve_storefront(state: &AppState, token: &str) -> Result<Value> {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 4 {
        anyhow::bail!("审批签名参数格式无效");
    }
    let (prefix, expiry_s, nonce, sig) = (parts[0], parts[1], parts[2], parts[3]);
    let expiry: i64 = expiry_s.parse().context("过期时间戳无效")?;
    if Utc::now().timestamp_millis() >= expiry {
        anyhow::bail!("审批链接已过期");
    }
    let payload = format!("{prefix}.{expiry}.{nonce}");
    if !hmac_verify_hex(&state.config.hmac_secret, &payload, sig) {
        anyhow::bail!("审批 HMAC 签名校验失败");
    }

    let row = sqlx::query_as::<_, (String, String, String, String, String, String, String, String, String, String)>(
        "SELECT id, instance_id, plan_id, plan_name, spec, status, approval_nonce_hash, username, password, sg_rules_json FROM storefront_leases WHERE prefix = ?",
    )
    .bind(prefix)
    .fetch_optional(&state.db)
    .await?
    .context("未找到对应的波波云申请记录")?;

    let (id, _inst_id, plan_id, plan_name, spec, status, nonce_hash, username, password, sg_json) = row;
    if status == "REVIEW" && sha256_hex(nonce.as_bytes()) != nonce_hash {
        anyhow::bail!("审批一次性 nonce 不匹配");
    }

    if status != "ACTIVE" {
        provision_storefront_lease(state, &id, prefix, &plan_id).await?;
    }

    build_status_payload(state, &id, None).await
        .map(|mut v| {
            if v.get("instance").is_none() {
                v["instance"] = json!({
                    "id": id, "status": "ACTIVE", "planName": plan_name, "spec": spec,
                    "username": username, "password": password,
                    "sgRules": serde_json::from_str::<Value>(&sg_json).unwrap_or(json!([]))
                });
            }
            v
        })
}

async fn provision_storefront_lease(
    state: &AppState,
    id: &str,
    prefix: &str,
    plan_id: &str,
) -> Result<()> {
    let (_, _, tpl_id, port) = plan_meta(plan_id);
    let inst_name = format!("sf-{prefix}");
    let tenant = format!("storefront:{prefix}");
    let kind = if plan_id == "p-redroid" {
        Some("container")
    } else {
        // Default trial instances and cloud desktops to MicroVM
        Some("microvm")
    };
    let inst = create_and_start_instance(state, &inst_name, tpl_id, kind, None, &tenant, vec![port, 22])
        .await?;
    let target = format!("127.0.0.1:{}", inst.primary_port);
    let wy_rule = expose_port_rule(
        state,
        &inst.id,
        inst.primary_port,
        "http",
        &target,
        &format!("波波云 · {prefix}"),
        "public",
        &tenant,
        Some(prefix),
    )
    .await?;
    let wuyuan_url = format!("https://{}", wy_rule.subdomain);
    sqlx::query(
        "UPDATE storefront_leases SET status = 'ACTIVE', instance_id = ?, wuyuan_url = ?, approval_nonce_hash = '' WHERE id = ?",
    )
    .bind(&inst.id)
    .bind(&wuyuan_url)
    .bind(id)
    .execute(&state.db)
    .await?;
    Ok(())
}

pub async fn admin_decide_storefront_lease(
    state: &AppState,
    id: &str,
    approve: bool,
) -> Result<Value> {
    let row: Option<(String, String, String)> = sqlx::query_as(
        "SELECT prefix, plan_id, status FROM storefront_leases WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?;
    let (prefix, plan_id, status) = row.context("未找到申请工单")?;
    if !approve {
        sqlx::query("UPDATE storefront_leases SET status = 'REJECTED', approval_nonce_hash = '' WHERE id = ?")
            .bind(id)
            .execute(&state.db)
            .await?;
        state
            .emit_event("warn", "波波云", format!("已驳回波波云域名工单 {prefix}-commons.3417087.xyz"))
            .await;
        return Ok(json!({ "ok": true, "id": id, "status": "REJECTED" }));
    }
    if status != "ACTIVE" {
        provision_storefront_lease(state, id, &prefix, &plan_id).await?;
    }
    state
        .emit_event("ok", "波波云", format!("已批准签发 {prefix}-commons.3417087.xyz"))
        .await;
    Ok(json!({ "ok": true, "id": id, "status": "ACTIVE", "prefix": prefix }))
}

pub async fn build_status_payload(
    state: &AppState,
    id: &str,
    owner_token: Option<&str>,
) -> Result<Value> {
    let row = sqlx::query_as::<_, (String, String, String, String, String, String, String, String, String, String, String, String)>(
        "SELECT id, instance_id, prefix, plan_id, plan_name, spec, status, owner_token_hash, username, password, wuyuan_url, sg_rules_json FROM storefront_leases WHERE id = ? OR prefix = ?",
    )
    .bind(id)
    .bind(id)
    .fetch_optional(&state.db)
    .await?
    .context("未找到交付实例")?;

    let (lease_id, _inst_id, prefix, _plan_id, plan_name, spec, status, token_hash, username, password, wuyuan_url, sg_json) = row;
    if let Some(tok) = owner_token {
        if sha256_hex(tok.as_bytes()) != token_hash {
            anyhow::bail!("ownerToken 校验失败");
        }
    }
    let subdomain = format!("{prefix}-commons.3417087.xyz");
    let ssh_cmd = format!("ssh {username}@22-{subdomain}");
    let sg_rules: Value = serde_json::from_str(&sg_json).unwrap_or_else(|_| json!([]));

    Ok(json!({
        "ok": true,
        "instance": {
            "id": lease_id,
            "name": format!("sf-{prefix}"),
            "status": status,
            "subdomain": subdomain,
            "planName": plan_name,
            "spec": spec,
            "sshCmd": ssh_cmd,
            "username": username,
            "password": password,
            "wuyuanUrl": wuyuan_url,
            "sgRules": sg_rules
        }
    }))
}

pub async fn render_markdown_guide(state: &AppState, id: &str, owner_token: Option<&str>) -> Result<String> {
    let payload = build_status_payload(state, id, owner_token).await?;
    let i = &payload["instance"];
    let sg_lines = i["sgRules"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .map(|r| format!("| {} | {} | {} |", r["port"].as_str().unwrap_or(""), r["cidr"].as_str().unwrap_or(""), r["action"].as_str().unwrap_or("")))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();

    Ok(format!(
        "# 波波云 · 锡安匣交付配置文档\n\n\
        - **实例 ID**: `{}`\n\
        - **实例名称**: `{}`\n\
        - **规格**: {} ({})\n\
        - **状态**: `{}`\n\
        - **无垣 HTTPS 公网地址**: {}\n\n\
        ## SSH 连接凭据\n\n\
        ```bash\n{}\n```\n\n\
        - 用户名: `{}`\n\
        - 初始密码: `{}`\n\n\
        ## 入站安全组白名单\n\n\
        | 端口/协议 | 来源 CIDR | 策略 |\n\
        |---|---|---|\n\
        {}\n\n\
        ## 后续操作\n\n\
        1. 通过 `cloudflared access tcp --hostname 22-{} --url 127.0.0.1:2222` 接入 TCP 隧道（如启用隧道模式）。\n\
        2. 建议登录后立即使用 `passwd` 修改初始密码并配置 SSH 公钥。\n",
        i["id"].as_str().unwrap_or(""),
        i["name"].as_str().unwrap_or(""),
        i["planName"].as_str().unwrap_or(""),
        i["spec"].as_str().unwrap_or(""),
        i["status"].as_str().unwrap_or(""),
        i["wuyuanUrl"].as_str().unwrap_or(""),
        i["sshCmd"].as_str().unwrap_or(""),
        i["username"].as_str().unwrap_or(""),
        i["password"].as_str().unwrap_or(""),
        sg_lines,
        i["subdomain"].as_str().unwrap_or("")
    ))
}

pub async fn webhook_storefront_gateway(
    state: &AppState,
    signature: &str,
    body: &[u8],
) -> Result<Value> {
    let secret = get_setting(&state.db, "gateway_hmac_secret")
        .await
        .or_else(|| std::env::var("PAY_GATEWAY_HMAC_SECRET").ok())
        .or_else(|| read_home_env_var("PAY_GATEWAY_HMAC_SECRET"))
        .unwrap_or_else(|| crate::config::DEFAULT_GATEWAY_HMAC_SECRET.to_string());
    let body_str = std::str::from_utf8(body).unwrap_or("");
    if !hmac_verify_hex(&secret, body_str, signature) {
        anyhow::bail!("Gateway HMAC signature verification failed");
    }

    let v: Value = serde_json::from_slice(body).context("Invalid JSON payload")?;
    let order_id = v["orderId"].as_str().unwrap_or("ord-gw").to_string();
    let app = &v["applicant"];
    let raw_prefix = app["prefix"].as_str().unwrap_or("").trim().to_lowercase();
    let mut prefix: String = raw_prefix
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '-')
        .take(20)
        .collect();
    if prefix.len() < 2 || RESERVED_PREFIXES.contains(&prefix.as_str()) {
        prefix = format!("sf-{}", &order_id.chars().filter(|c| c.is_ascii_alphanumeric()).take(8).collect::<String>());
    }
    let exists: Option<String> = sqlx::query_scalar("SELECT id FROM storefront_leases WHERE prefix = ?")
        .bind(&prefix)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten();
    if exists.is_some() {
        prefix = format!("{}-{}", prefix, &uuid::Uuid::new_v4().to_string()[..4]);
    }

    let plan_id = app["planId"].as_str().unwrap_or("p-std").to_string();
    let name = app["name"].as_str().unwrap_or("Gateway User").to_string();
    let contact = app["contact"].as_str().unwrap_or("admin@3417087.xyz").to_string();
    let purpose = app["purpose"].as_str().unwrap_or("Cloud Instance").to_string();
    let lease_id = format!("sf-{}", &uuid::Uuid::new_v4().to_string()[..8]);
    let now = Utc::now().to_rfc3339();
    let sg_json = json!([
        { "id": "sg-ssh", "port": "22/TCP", "cidr": "0.0.0.0/0", "action": "ALLOW" },
        { "id": "sg-web", "port": "80,443/TCP", "cidr": "0.0.0.0/0", "action": "ALLOW" }
    ])
    .to_string();

    sqlx::query(
        r#"INSERT INTO storefront_leases
           (id, instance_id, prefix, plan_id, plan_name, spec, name, contact, purpose, status, mail_status, owner_token_hash, sg_rules_json, created_at)
           VALUES(?, '', ?, ?, ?, ?, ?, ?, ?, 'REVIEW', 'GATEWAY', '', ?, ?)"#,
    )
    .bind(&lease_id)
    .bind(&prefix)
    .bind(&plan_id)
    .bind(app["planName"].as_str().unwrap_or("CyanBox 云实例"))
    .bind(app["spec"].as_str().unwrap_or("2 vCPU · 2 GiB · 20 GiB"))
    .bind(&name)
    .bind(&contact)
    .bind(&purpose)
    .bind(&sg_json)
    .bind(&now)
    .execute(&state.db)
    .await?;

    provision_storefront_lease(state, &lease_id, &prefix, &plan_id).await?;
    let mut payload = build_status_payload(state, &lease_id, None).await?;
    if let Ok(md) = render_markdown_guide(state, &lease_id, None).await {
        payload["instance"]["markdown"] = Value::String(md);
    }
    Ok(payload["instance"].clone())
}
