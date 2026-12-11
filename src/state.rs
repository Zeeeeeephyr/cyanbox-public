use std::{collections::HashMap, sync::Arc};

use chrono::Utc;
use rust_embed::Embed;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::SqlitePool;
use tokio::sync::{broadcast, RwLock};
use tokio::task::JoinHandle;

use crate::config::AppConfig;
use crate::db::get_setting;

#[derive(Embed)]
#[folder = "cyanbox/"]
pub struct FrontendAssets;

#[derive(Embed)]
#[folder = "data/"]
pub struct DataAssets;

#[derive(Embed)]
#[folder = "guest/"]
pub struct GuestAssets;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SseEvent {
    pub id: i64,
    pub level: String,
    pub category: String,
    pub message: String,
    pub created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemplateSpec {
    pub id: String,
    pub family: String,
    pub image: String,
    pub packages: Vec<String>,
    pub command: Vec<String>,
    pub ports: Vec<u16>,
    pub env: HashMap<String, String>,
    pub cpus: u32,
    pub memory_mib: u64,
    pub disk_mib: u64,
    pub network: String,
}

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<AppConfig>,
    pub db: SqlitePool,
    pub http: reqwest::Client,
    pub events_tx: broadcast::Sender<SseEvent>,
    pub loopbacks: Arc<RwLock<HashMap<String, JoinHandle<()>>>>,
    pub child_pids: Arc<RwLock<HashMap<String, u32>>>,
    pub supervisor_status: Arc<RwLock<HashMap<String, String>>>,
    pub templates: Arc<Vec<TemplateSpec>>,
    pub self_pid: u32,
}

impl AppState {
    pub fn new(config: AppConfig, db: SqlitePool) -> Self {
        let (events_tx, _) = broadcast::channel(512);
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(20))
            .build()
            .unwrap_or_default();

        let templates_raw = GuestAssets::get("templates.json")
            .map(|f| String::from_utf8_lossy(f.data.as_ref()).to_string())
            .unwrap_or_else(|| "[]".to_string());
        let mut templates: Vec<TemplateSpec> = serde_json::from_str(&templates_raw).unwrap_or_default();
        // Register lightweight complementary external OCI templates (on-demand pull, non-bloated)
        let extra_templates = [
            TemplateSpec {
                id: "lightpanda-browser".to_string(),
                family: "browser".to_string(),
                image: "lightpanda/browser:latest".to_string(),
                packages: vec!["lightpanda".to_string(), "cdp".to_string()],
                command: vec![],
                ports: vec![9222],
                env: HashMap::new(),
                cpus: 1,
                memory_mib: 512,
                disk_mib: 2048,
                network: "isolated".to_string(),
            },
            TemplateSpec {
                id: "kasmweb-desktop".to_string(),
                family: "desktop".to_string(),
                image: "kasmweb/desktop:1.18.0".to_string(),
                packages: vec!["kasmvnc".to_string(), "ubuntu-desktop".to_string()],
                command: vec![],
                ports: vec![6901],
                env: HashMap::from([("VNC_PW".to_string(), "cyanbox".to_string())]),
                cpus: 2,
                memory_mib: 2048,
                disk_mib: 8192,
                network: "isolated".to_string(),
            },
        ];
        for ext in extra_templates {
            if !templates.iter().any(|t| t.id == ext.id) {
                templates.push(ext);
            }
        }

        Self {
            config: Arc::new(config),
            db,
            http,
            events_tx,
            loopbacks: Arc::new(RwLock::new(HashMap::new())),
            child_pids: Arc::new(RwLock::new(HashMap::new())),
            supervisor_status: Arc::new(RwLock::new(HashMap::new())),
            templates: Arc::new(templates),
            self_pid: std::process::id(),
        }
    }

    pub async fn emit_event(&self, level: &str, category: &str, message: impl Into<String>) {
        let msg = message.into();
        let now = Utc::now().to_rfc3339();
        let row_id = sqlx::query_scalar::<_, i64>(
            "INSERT INTO events(level, category, message, created_at) VALUES(?, ?, ?, ?) RETURNING id",
        )
        .bind(level)
        .bind(category)
        .bind(&msg)
        .bind(&now)
        .fetch_one(&self.db)
        .await
        .unwrap_or(0);

        let ev = SseEvent {
            id: row_id,
            level: level.to_string(),
            category: category.to_string(),
            message: msg.clone(),
            created_at: now.clone(),
            progress: None,
            stage: None,
        };
        let _ = self.events_tx.send(ev.clone());

        // Dispatch async webhooks and ntfy push if configured
        let st = self.clone();
        tokio::spawn(async move {
            dispatch_notifications(&st, &ev).await;
        });
    }

    pub fn emit_progress(&self, target: &str, pct: u8, stage: &str) {
        let ev = SseEvent {
            id: 0,
            level: "progress".to_string(),
            category: "进度".to_string(),
            message: format!("{target}: {stage} ({pct}%)"),
            created_at: Utc::now().to_rfc3339(),
            progress: Some(pct.min(100)),
            stage: Some(stage.to_string()),
        };
        let _ = self.events_tx.send(ev);
    }
}

async fn dispatch_notifications(state: &AppState, ev: &SseEvent) {
    // 1. ntfy push
    if let (Some(ntfy_url), Some(ntfy_topic)) = (
        get_setting(&state.db, "ntfy_url").await,
        get_setting(&state.db, "ntfy_topic").await,
    ) {
        let u = ntfy_url.trim().trim_end_matches('/');
        let t = ntfy_topic.trim();
        if !u.is_empty() && !t.is_empty() {
            let target = format!("{u}/{t}");
            let _ = state
                .http
                .post(target)
                .header("Title", format!("CyanBox · {}", ev.category))
                .body(ev.message.clone())
                .send()
                .await;
        }
    }

    // 2. Signed HTTP webhooks
    let hooks: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT url, secret, events_json FROM webhooks WHERE enabled = 1",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    for (url, secret, events_json) in hooks {
        let allowed: Vec<String> = serde_json::from_str(&events_json).unwrap_or_default();
        if !allowed.is_empty()
            && !allowed.iter().any(|x| x == "*" || x == &ev.category || x == &ev.level)
        {
            continue;
        }
        let body = json!({
            "event": ev.category,
            "level": ev.level,
            "message": ev.message,
            "timestamp": ev.created_at,
            "node_id": state.config.node_id,
        });
        let raw = serde_json::to_string(&body).unwrap_or_default();
        let mut req = state
            .http
            .post(&url)
            .header("Content-Type", "application/json")
            .header("X-CyanBox-Event", &ev.category);
        if !secret.is_empty() {
            let sig = crate::auth::hmac_sign_hex(&secret, &raw);
            req = req.header("X-CyanBox-Signature", format!("sha256={sig}"));
        }
        let _ = req.body(raw).send().await;
    }
}

pub fn load_catalog_json(filename: &str) -> Value {
    let disk_path = std::path::Path::new("data").join(filename);
    if disk_path.is_file() {
        if let Ok(bytes) = std::fs::read(&disk_path) {
            let text = String::from_utf8_lossy(&bytes);
            if let Ok(val) = serde_json::from_str::<Value>(&text) {
                return val;
            }
        }
    }
    DataAssets::get(filename)
        .and_then(|f| {
            let text = String::from_utf8_lossy(f.data.as_ref());
            serde_json::from_str::<Value>(&text).ok()
        })
        .unwrap_or(Value::Null)
}

pub async fn create_task_run(state: &AppState, kind: &str, input: Value) -> String {
    let id = format!("task-{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
    let now = Utc::now().to_rfc3339();
    let out = json!({ "logs": [], "summary": "任务已启动" });
    let _ = sqlx::query(
        "INSERT INTO agent_runs(id, kind, status, input_json, output_json, created_at, updated_at) VALUES(?, ?, 'running', ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(kind)
    .bind(input.to_string())
    .bind(out.to_string())
    .bind(&now)
    .bind(&now)
    .execute(&state.db)
    .await;
    id
}

pub async fn append_task_log(state: &AppState, task_id: &str, line: &str) {
    let now = Utc::now().to_rfc3339();
    let existing: Option<(String,)> = sqlx::query_as("SELECT output_json FROM agent_runs WHERE id = ?")
        .bind(task_id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten();
    let mut out = existing
        .and_then(|(s,)| serde_json::from_str::<Value>(&s).ok())
        .unwrap_or_else(|| json!({ "logs": [] }));
    if !out.get("logs").map(|v| v.is_array()).unwrap_or(false) {
        out["logs"] = json!([]);
    }
    if let Some(arr) = out["logs"].as_array_mut() {
        arr.push(json!(line));
        if arr.len() > 500 {
            let drain = arr.len() - 500;
            arr.drain(0..drain);
        }
    }
    let _ = sqlx::query("UPDATE agent_runs SET output_json = ?, updated_at = ? WHERE id = ?")
        .bind(out.to_string())
        .bind(&now)
        .bind(task_id)
        .execute(&state.db)
        .await;
}

pub async fn finish_task_run(state: &AppState, task_id: &str, status: &str, summary: &str, extra: Option<Value>) {
    let now = Utc::now().to_rfc3339();
    let existing: Option<(String,)> = sqlx::query_as("SELECT output_json FROM agent_runs WHERE id = ?")
        .bind(task_id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten();
    let mut out = existing
        .and_then(|(s,)| serde_json::from_str::<Value>(&s).ok())
        .unwrap_or_else(|| json!({ "logs": [] }));
    out["summary"] = json!(summary);
    if let Some(Value::Object(map)) = extra {
        for (k, v) in map {
            out[k] = v;
        }
    }
    let _ = sqlx::query("UPDATE agent_runs SET status = ?, output_json = ?, updated_at = ? WHERE id = ?")
        .bind(status)
        .bind(out.to_string())
        .bind(&now)
        .bind(task_id)
        .execute(&state.db)
        .await;
}
