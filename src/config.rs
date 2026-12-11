use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use clap::Parser;
use ed25519_dalek::SigningKey;
use rand::rngs::OsRng;
use serde::{Deserialize, Serialize};

pub const DEFAULT_HUB_URL: &str = "https://8090-cyanbox-commons.3417087.xyz/?token=sk-75e120f8bf5a5e073ac143af";
pub const DEFAULT_WUYUAN_TOKEN: &str = "sk-75e120f8bf5a5e073ac143af";
pub const PAY_GATEWAY_URL: &str = "https://pay.3417087.xyz";
pub const STOREFRONT_PAGES_URL: &str = "https://ibobo.3417087.xyz";
pub const DEFAULT_GATEWAY_HMAC_SECRET: &str = "cyanbox-gateway-hmac-2026";

const EMBEDDED_SUPER_ADMIN_KEY: &str = match option_env!("CYANBOX_SUPER_ADMIN_KEY") {
    Some(k) if !k.is_empty() => k,
    _ => "cyanbox-test-super-2026",
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeRole {
    SuperAdmin,
    Admin,
}

impl NodeRole {
    pub fn as_str(self) -> &'static str {
        match self {
            NodeRole::SuperAdmin => "SuperAdmin",
            NodeRole::Admin => "Admin",
        }
    }

    pub fn zh_label(self) -> &'static str {
        match self {
            NodeRole::SuperAdmin => "超级管理员",
            NodeRole::Admin => "普通管理员",
        }
    }
}

#[derive(Parser, Debug, Clone)]
#[command(name = "cyanbox", version, about = "锡安匣 · CyanBox 自托管算力与无垣控制平面")]
pub struct CliArgs {
    /// 控制面监听地址
    #[arg(long, env = "CYANBOX_LISTEN", default_value = "0.0.0.0:8090")]
    pub listen: String,

    /// 数据持久化目录
    #[arg(long, env = "CYANBOX_DATA_DIR")]
    pub data_dir: Option<PathBuf>,

    /// 激活全域 SuperAdmin 主控模式所需密钥（须与编译期嵌入密钥匹配）
    #[arg(long = "super-admin", alias = "super-key", env = "CYANBOX_SUPER_ADMIN_KEY")]
    pub super_admin: Option<String>,

    /// 兼容环境变量 CYANBOX_SUPER_KEY
    #[arg(skip)]
    pub _super_key_env: Option<String>,

    /// 主控默认无垣前缀（cyanbox 或 hub-cyanbox）
    #[arg(long, env = "CYANBOX_HUB_PREFIX", default_value = "cyanbox")]
    pub hub_prefix: String,

    /// SuperAdmin 主控汇聚 URL（默认 https://cyanbox-commons.3417087.xyz）
    #[arg(long, env = "CYANBOX_HUB_URL")]
    pub hub_url: Option<String>,

    /// 节点自动加入 SuperAdmin 集群的注册密钥
    #[arg(long, env = "CYANBOX_HUB_KEY")]
    pub hub_key: Option<String>,

    /// 节点名称覆盖
    #[arg(long, env = "CYANBOX_NODE_NAME")]
    pub node_name: Option<String>,

    /// 节点公网/可达 IP 覆盖
    #[arg(long, env = "CYANBOX_PUBLIC_IP")]
    pub public_ip: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub listen: String,
    pub data_dir: PathBuf,
    pub bin_dir: PathBuf,
    pub role: NodeRole,
    pub hub_prefix: String,
    pub hub_url: String,
    pub hub_key: Option<String>,
    pub node_id: String,
    pub node_name: String,
    pub public_ip: Option<String>,
    pub ed25519_signing_key: SigningKey,
    pub ed25519_pubkey_b64: String,
    pub hmac_secret: String,
    pub wuyuan_port: u16,
    pub sftpgo_port: u16,
    pub dufs_port: u16,
    pub whodb_port: u16,
    pub soft_serve_ssh_port: u16,
    pub soft_serve_http_port: u16,
    #[allow(dead_code)]
    pub workerd_port: u16,
}

impl AppConfig {
    pub fn load() -> Result<Self> {
        let args = CliArgs::parse();
        let effective_super = args
            .super_admin
            .clone()
            .or_else(|| std::env::var("CYANBOX_SUPER_KEY").ok().filter(|s| !s.trim().is_empty()));
        let role = if std::env::var("CYANBOX_ROLE").map(|v| v.eq_ignore_ascii_case("superadmin")).unwrap_or(false) && effective_super.is_none() {
            NodeRole::SuperAdmin
        } else {
            resolve_node_role(effective_super.as_deref())?
        };

        let data_dir = match args.data_dir {
            Some(p) => p,
            None => default_data_dir(),
        };
        let bin_dir = data_dir.join("bin");
        std::fs::create_dir_all(&bin_dir).context("创建 data_dir/bin 失败")?;
        std::fs::create_dir_all(data_dir.join("instances")).ok();
        std::fs::create_dir_all(data_dir.join("backups")).ok();
        std::fs::create_dir_all(data_dir.join("workers")).ok();
        std::fs::create_dir_all(data_dir.join("git")).ok();

        let (node_id, ed25519_signing_key, ed25519_pubkey_b64) =
            load_or_init_node_identity(&data_dir)?;
        let hmac_secret = load_or_init_hmac_secret(&data_dir)?;

        let hub_prefix = normalize_hub_prefix(&args.hub_prefix);
        let hub_url = args
            .hub_url
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_HUB_URL.to_string());

        let public_ip = args
            .public_ip
            .clone()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let node_name = if let Some(explicit) = args
            .node_name
            .clone()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            explicit
        } else if role == NodeRole::SuperAdmin {
            "localhost".to_string()
        } else {
            let detected = std::env::var("HOSTNAME")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| std::fs::read_to_string("/etc/hostname").ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()))
                .or_else(|| {
                    std::process::Command::new("hostname")
                        .output()
                        .ok()
                        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                        .filter(|s| !s.is_empty())
                });
            match detected {
                Some(h) if !h.eq_ignore_ascii_case("localhost") => h,
                _ => {
                    if let Some(ref ip) = public_ip {
                        format!("node-{}", ip.replace('.', "-"))
                    } else {
                        format!("cyanbox-{}", &node_id[..6])
                    }
                }
            }
        };

        Ok(Self {
            listen: args.listen,
            data_dir,
            bin_dir,
            role,
            hub_prefix,
            hub_url: hub_url.trim_end_matches('/').to_string(),
            hub_key: args.hub_key,
            node_id,
            node_name,
            public_ip,
            ed25519_signing_key,
            ed25519_pubkey_b64,
            hmac_secret,
            wuyuan_port: 19527 + port_offset(),
            sftpgo_port: 18082 + port_offset(),
            dufs_port: 18083 + port_offset(),
            whodb_port: 18084 + port_offset(),
            soft_serve_ssh_port: 23231 + port_offset(),
            soft_serve_http_port: 23232 + port_offset(),
            workerd_port: 18087 + port_offset(),
        })
    }
}

fn port_offset() -> u16 {
    std::env::var("CYANBOX_PORT_OFFSET")
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0)
}

fn resolve_node_role(supplied: Option<&str>) -> Result<NodeRole> {
    match supplied {
        None => Ok(NodeRole::Admin),
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                bail!("拒绝启动：--super-admin / CYANBOX_SUPER_ADMIN_KEY 不能为空");
            }
            if constant_time_eq(trimmed.as_bytes(), EMBEDDED_SUPER_ADMIN_KEY.as_bytes()) {
                Ok(NodeRole::SuperAdmin)
            } else {
                bail!("拒绝启动：SuperAdmin 主控校验密钥不匹配");
            }
        }
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn normalize_hub_prefix(raw: &str) -> String {
    let cleaned = raw.trim().to_lowercase();
    if cleaned == "hub-cyanbox" || cleaned == "cyanbox" {
        cleaned
    } else if cleaned.is_empty() {
        "cyanbox".to_string()
    } else {
        cleaned
    }
}

fn default_data_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            return PathBuf::from(local).join("cyanbox");
        }
        PathBuf::from("cyanbox-data")
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
            if !xdg.is_empty() {
                return PathBuf::from(xdg).join("cyanbox");
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join(".local/share/cyanbox");
        }
        PathBuf::from("/var/lib/cyanbox")
    }
}

fn load_or_init_node_identity(data_dir: &std::path::Path) -> Result<(String, SigningKey, String)> {
    use base64::Engine;
    let id_path = data_dir.join("node_id");
    let key_path = data_dir.join("node_ed25519.key");

    let node_id = if let Ok(s) = std::fs::read_to_string(&id_path) {
        let t = s.trim().to_string();
        if !t.is_empty() {
            t
        } else {
            let gen_id = format!("node-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
            std::fs::write(&id_path, &gen_id)?;
            gen_id
        }
    } else {
        let gen_id = format!("node-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
        std::fs::write(&id_path, &gen_id)?;
        gen_id
    };

    let signing_key = if let Ok(raw_hex) = std::fs::read_to_string(&key_path) {
        let bytes = hex::decode(raw_hex.trim()).context("解析本地 node_ed25519.key 失败")?;
        let arr: [u8; 32] = bytes
            .try_into()
            .map_err(|_| anyhow::anyhow!("node_ed25519.key 长度无效"))?;
        SigningKey::from_bytes(&arr)
    } else {
        let sk = SigningKey::generate(&mut OsRng);
        std::fs::write(&key_path, hex::encode(sk.to_bytes()))?;
        sk
    };

    let pub_b64 = base64::engine::general_purpose::STANDARD.encode(signing_key.verifying_key().to_bytes());
    Ok((node_id, signing_key, pub_b64))
}

fn load_or_init_hmac_secret(data_dir: &std::path::Path) -> Result<String> {
    let path = data_dir.join("hmac.secret");
    if let Ok(s) = std::fs::read_to_string(&path) {
        let t = s.trim().to_string();
        if t.len() >= 32 {
            return Ok(t);
        }
    }
    let secret = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    std::fs::write(&path, &secret)?;
    Ok(secret)
}
