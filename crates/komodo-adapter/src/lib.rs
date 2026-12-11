use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
pub use komodo_client;
use komodo_client::{
    api::{
        execute::{DeployStack, RunAction, RunBuild, RunProcedure, RunSync},
        read::{
            GetServer, GetStack, GetUpdate, GetVersion, ListActions, ListBuilds,
            ListFullServers, ListProcedures, ListResourceSyncs, ListServers, ListStacks,
        },
        write::{
            CreateAction, CreateBuild, CreateProcedure, CreateResourceSync, CreateServer,
            CreateStack, DeleteServer, UpdateResourceSync, WriteStackFileContents,
        },
    },
    entities::{
        action::{Action, ActionListItem, _PartialActionConfig},
        build::{Build, BuildListItem, _PartialBuildConfig},
        procedure::{Procedure, ProcedureListItem, _PartialProcedureConfig},
        server::{Server, ServerListItem, _PartialServerConfig},
        stack::{Stack, StackListItem, _PartialStackConfig},
        sync::{ResourceSync, ResourceSyncListItem, _PartialResourceSyncConfig},
        update::Update,
    },
    KomodoClient,
};
use mogh_pki::{EncodedKeyPair, PkiKind};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KomodoKeyPairInfo {
    pub private_key_path: String,
    pub public_key_path: String,
    pub public_key_b64: String,
}

pub fn ensure_pki_keypair(private_key_path: &Path) -> Result<KomodoKeyPairInfo> {
    if let Some(parent) = private_key_path.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    let pair = EncodedKeyPair::load_maybe_generate(PkiKind::Mutual, private_key_path)
        .context("生成或加载 Komodo PKI 密钥对失败")?;
    Ok(KomodoKeyPairInfo {
        private_key_path: private_key_path.to_string_lossy().to_string(),
        public_key_path: private_key_path
            .with_extension("pub")
            .to_string_lossy()
            .to_string(),
        public_key_b64: pair.public.as_str().to_string(),
    })
}

#[derive(Clone)]
pub struct KomodoAdapter {
    base_url: String,
    client: Arc<tokio::sync::RwLock<Option<KomodoClient>>>,
    http: reqwest::Client,
}

impl KomodoAdapter {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into(),
            client: Arc::new(tokio::sync::RwLock::new(None)),
            http: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(15))
                .build()
                .unwrap_or_default(),
        }
    }

    pub async fn set_credentials(&self, key: &str, secret: &str) {
        let kc = KomodoClient::new(&self.base_url, key, secret);
        *self.client.write().await = Some(kc);
    }

    pub async fn is_connected(&self) -> bool {
        if let Some(kc) = self.client.read().await.as_ref() {
            return kc.read(GetVersion {}).await.is_ok();
        }
        false
    }

    async fn kc(&self) -> Result<KomodoClient> {
        self.client
            .read()
            .await
            .clone()
            .context("内建 Komodo Core 尚未就绪")
    }

    /// Login via local auth on Komodo Core and mint an internal API key pair.
    pub async fn bootstrap_api_key(
        &self,
        username: &str,
        password: &str,
    ) -> Result<(String, String)> {
        let login_res = self
            .http
            .post(format!("{}/auth/login", self.base_url))
            .json(&json!({
                "type": "LoginLocalUser",
                "params": {
                    "username": username,
                    "password": password,
                }
            }))
            .send()
            .await
            .context("请求内建 Komodo Core /auth/login 失败")?;

        let status = login_res.status();
        let body: serde_json::Value = login_res.json().await.context("解析 Komodo 登录响应失败")?;
        if !status.is_success() {
            anyhow::bail!("Komodo 登录失败 ({status}): {body}");
        }
        let jwt = body["data"]["jwt"]
            .as_str()
            .or_else(|| body["jwt"].as_str())
            .context("Komodo 登录响应缺少 jwt")?
            .to_string();

        let key_res = self
            .http
            .post(format!("{}/auth/manage", self.base_url))
            .bearer_auth(&jwt)
            .json(&json!({
                "type": "CreateApiKey",
                "params": {
                    "name": "cyanbox-internal",
                    "expires": 0
                }
            }))
            .send()
            .await
            .context("创建 Komodo API Key 失败")?;
        let kstatus = key_res.status();
        let kbody: serde_json::Value = key_res.json().await.context("解析 CreateApiKey 响应失败")?;
        if !kstatus.is_success() {
            anyhow::bail!("创建 Komodo API Key 失败 ({kstatus}): {kbody}");
        }
        let key = kbody["key"].as_str().context("缺少 key")?.to_string();
        let secret = kbody["secret"].as_str().context("缺少 secret")?.to_string();
        self.set_credentials(&key, &secret).await;
        Ok((key, secret))
    }

    pub async fn core_version(&self) -> Result<String> {
        let kc = self.kc().await?;
        kc.core_version().await
    }

    pub async fn list_servers(&self) -> Result<Vec<ServerListItem>> {
        let kc = self.kc().await?;
        kc.read(ListServers::default()).await
    }

    pub async fn list_full_servers(&self) -> Result<Vec<Server>> {
        let kc = self.kc().await?;
        kc.read(ListFullServers::default()).await
    }

    pub async fn get_server(&self, id_or_name: &str) -> Result<Server> {
        let kc = self.kc().await?;
        kc.read(GetServer {
            server: id_or_name.to_string(),
        })
        .await
    }

    pub async fn create_server(
        &self,
        name: &str,
        address: Option<String>,
        public_key: Option<String>,
    ) -> Result<Server> {
        let kc = self.kc().await?;
        let mut config = _PartialServerConfig::default();
        config.address = address;
        config.enabled = Some(true);
        kc.write(CreateServer {
            name: name.to_string(),
            config,
            public_key,
        })
        .await
    }

    pub async fn delete_server(&self, id_or_name: &str) -> Result<Server> {
        let kc = self.kc().await?;
        kc.write(DeleteServer {
            id: id_or_name.to_string(),
        })
        .await
    }

    pub async fn list_stacks(&self) -> Result<Vec<StackListItem>> {
        let kc = self.kc().await?;
        kc.read(ListStacks::default()).await
    }

    pub async fn get_stack(&self, stack: &str) -> Result<Stack> {
        let kc = self.kc().await?;
        kc.read(GetStack {
            stack: stack.to_string(),
        })
        .await
    }

    pub async fn create_stack(
        &self,
        name: &str,
        server_id: Option<String>,
        file_contents: Option<String>,
    ) -> Result<Stack> {
        let kc = self.kc().await?;
        let mut config = _PartialStackConfig::default();
        config.server_id = server_id;
        config.file_contents = file_contents;
        kc.write(CreateStack {
            name: name.to_string(),
            config,
        })
        .await
    }

    pub async fn write_stack_file(
        &self,
        stack: &str,
        file_path: &str,
        contents: &str,
    ) -> Result<Update> {
        let kc = self.kc().await?;
        kc.write(WriteStackFileContents {
            stack: stack.to_string(),
            file_path: file_path.to_string(),
            contents: contents.to_string(),
        })
        .await
    }

    pub async fn deploy_stack(&self, stack: &str) -> Result<Update> {
        let kc = self.kc().await?;
        kc.execute(DeployStack {
            stack: stack.to_string(),
            services: vec![],
            stop_time: None,
        })
        .await
    }

    pub async fn list_builds(&self) -> Result<Vec<BuildListItem>> {
        let kc = self.kc().await?;
        kc.read(ListBuilds::default()).await
    }

    pub async fn create_build(
        &self,
        name: &str,
        image_name: Option<String>,
        repo: Option<String>,
        branch: Option<String>,
    ) -> Result<Build> {
        let kc = self.kc().await?;
        let mut config = _PartialBuildConfig::default();
        config.image_name = image_name;
        config.repo = repo;
        config.branch = branch;
        kc.write(CreateBuild {
            name: name.to_string(),
            config,
        })
        .await
    }

    pub async fn run_build(&self, build: &str) -> Result<Update> {
        let kc = self.kc().await?;
        kc.execute(RunBuild {
            build: build.to_string(),
        })
        .await
    }

    pub async fn list_procedures(&self) -> Result<Vec<ProcedureListItem>> {
        let kc = self.kc().await?;
        kc.read(ListProcedures::default()).await
    }

    pub async fn create_procedure(&self, name: &str) -> Result<Procedure> {
        let kc = self.kc().await?;
        kc.write(CreateProcedure {
            name: name.to_string(),
            config: _PartialProcedureConfig::default(),
        })
        .await
    }

    pub async fn run_procedure(&self, procedure: &str) -> Result<Update> {
        let kc = self.kc().await?;
        kc.execute(RunProcedure {
            procedure: procedure.to_string(),
        })
        .await
    }

    pub async fn list_actions(&self) -> Result<Vec<ActionListItem>> {
        let kc = self.kc().await?;
        kc.read(ListActions::default()).await
    }

    pub async fn create_action(&self, name: &str, file_contents: Option<String>) -> Result<Action> {
        let kc = self.kc().await?;
        let mut config = _PartialActionConfig::default();
        config.file_contents = file_contents;
        kc.write(CreateAction {
            name: name.to_string(),
            config,
        })
        .await
    }

    pub async fn run_action(&self, action: &str) -> Result<Update> {
        let kc = self.kc().await?;
        kc.execute(RunAction {
            action: action.to_string(),
            args: None,
        })
        .await
    }

    pub async fn list_syncs(&self) -> Result<Vec<ResourceSyncListItem>> {
        let kc = self.kc().await?;
        kc.read(ListResourceSyncs::default()).await
    }

    pub async fn upsert_and_run_sync(&self, name: &str, file_contents: &str) -> Result<Update> {
        let kc = self.kc().await?;
        let existing = kc.read(ListResourceSyncs::default()).await?;
        let sync_id = if let Some(found) = existing.into_iter().find(|s| s.name == name) {
            let mut config = _PartialResourceSyncConfig::default();
            config.file_contents = Some(file_contents.to_string());
            config.managed = Some(false);
            let updated: ResourceSync = kc
                .write(UpdateResourceSync {
                    id: found.id,
                    config,
                })
                .await?;
            updated.id
        } else {
            let mut config = _PartialResourceSyncConfig::default();
            config.file_contents = Some(file_contents.to_string());
            config.managed = Some(false);
            let created: ResourceSync = kc
                .write(CreateResourceSync {
                    name: name.to_string(),
                    config,
                })
                .await?;
            created.id
        };
        kc.execute(RunSync {
            sync: sync_id,
            resource_type: None,
            resources: None,
        })
        .await
    }

    pub async fn get_update(&self, id: &str) -> Result<Update> {
        let kc = self.kc().await?;
        kc.read(GetUpdate { id: id.to_string() }).await
    }
}
