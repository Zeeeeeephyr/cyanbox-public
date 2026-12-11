#![recursion_limit = "512"]

mod auth;
mod compute;
mod config;
mod db;
mod gitci;
mod logging;
mod mcp_proxy;
mod openapi;
mod ops;
mod ops_ext;
mod proxies;
mod routes;
mod state;
mod storefront;
mod supervisor;
mod wuyuan;

use std::net::SocketAddr;

use axum::{
    extract::Path,
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::{any, delete, get, post},
    Router,
};
use tracing::info;
use tracing_subscriber::EnvFilter;

use crate::config::AppConfig;
use crate::db::init_db;
use crate::state::{AppState, FrontendAssets};
use crate::supervisor::start_all_companions;
use crate::wuyuan::spawn_cluster_hub_and_heartbeat;

async fn log_non_200_middleware(
    req: axum::http::Request<axum::body::Body>,
    next: axum::middleware::Next,
) -> Response {
    let method = req.method().to_string();
    let uri = req.uri().to_string();
    let start = std::time::Instant::now();
    let resp = next.run(req).await;
    let status = resp.status().as_u16();
    if status != 200 && status != 101 {
        logging::log_event(
            "http",
            if status >= 500 { "error" } else { "warn" },
            serde_json::json!({
                "method": method,
                "uri": uri,
                "status": status,
                "latency_ms": start.elapsed().as_millis() as u64
            }),
        );
    }
    resp
}

async fn serve_static(Path(path): Path<String>) -> Response {
    let clean = path.trim_start_matches('/').trim_end_matches('/');
    match clean {
        "" | "index.html" | "console" => routes::serve_index_html().await,
        "mobile" | "mobile.html" => routes::serve_mobile_html().await,
        _ => serve_embedded(clean),
    }
}

fn serve_embedded(rel_path: &str) -> Response {
    if let Ok(web_dir) = std::env::var("CYANBOX_WEB_DIR") {
        let clean = rel_path.trim_start_matches('/');
        let disk_path = std::path::Path::new(&web_dir).join(clean);
        if disk_path.is_file() {
            if let Ok(bytes) = std::fs::read(&disk_path) {
                let mime = mime_guess::from_path(clean).first_or_octet_stream();
                return (
                    StatusCode::OK,
                    [(header::CONTENT_TYPE, mime.as_ref())],
                    bytes,
                )
                    .into_response();
            }
        }
    }
    match FrontendAssets::get(rel_path) {
        Some(file) => {
            let mime = mime_guess::from_path(rel_path).first_or_octet_stream();
            (
                StatusCode::OK,
                [(header::CONTENT_TYPE, mime.as_ref())],
                file.data.into_owned(),
            )
                .into_response()
        }
        None => (StatusCode::NOT_FOUND, "Not Found").into_response(),
    }
}

fn load_dotenv_if_present() {
    for path in [".env", "../.env"] {
        if let Ok(content) = std::fs::read_to_string(path) {
            for line in content.lines() {
                let trimmed = line.trim();
                if trimmed.is_empty() || trimmed.starts_with('#') {
                    continue;
                }
                if let Some((k, v)) = trimmed.split_once('=') {
                    let key = k.trim();
                    let val = v.trim().trim_matches('"').trim_matches('\'');
                    if !key.is_empty() && std::env::var_os(key).is_none() {
                        unsafe {
                            std::env::set_var(key, val);
                        }
                    }
                }
            }
            break;
        }
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    load_dotenv_if_present();
    logging::init_structured_logging();
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let cfg = AppConfig::load()?;
    info!(
        "锡安匣 CyanBox 启动中 | 角色: {} | 节点ID: {} | 监听: {}",
        cfg.role.as_str(),
        cfg.node_id,
        cfg.listen
    );

    let db = init_db(&cfg.data_dir).await?;
    let state = AppState::new(cfg.clone(), db);
    if let Err(e) = compute::restore_loopback_forwarders(&state).await {
        tracing::warn!("恢复实例回环转发失败: {e}");
    }

    // Start embedded WuYuan commons and web companions (dufs, sftpgo, whodb, soft-serve)
    start_all_companions(state.clone()).await;
    spawn_cluster_hub_and_heartbeat(state.clone());
    ops_ext::spawn_background_reapers(state.clone());

    let app = Router::new()
        .route("/", get(routes::serve_index_html))
        .route("/index.html", get(routes::serve_index_html))
        .route("/mobile", get(routes::serve_mobile_html))
        .route("/mobile/", get(routes::serve_mobile_html))
        .route("/console", get(routes::serve_index_html))
        .route("/console/", get(routes::serve_index_html))
        // OpenAPI, Auth Session & System
        .route("/api/v1/openapi.json", get(routes::get_openapi))
        .route("/api/v1/auth/session", get(routes::auth_session))
        .route("/api/v1/system", get(routes::get_system))
        .route("/api/v1/events/stream", get(routes::events_stream))
        // Cluster & Tokens
        .route("/api/v1/cluster/nodes", get(routes::list_cluster_nodes).post(routes::add_cluster_node))
        .route("/api/v1/cluster/nodes/{node_id}", delete(routes::delete_cluster_node).patch(routes::patch_cluster_node))
        .route("/api/v1/cluster/heartbeat", post(routes::cluster_heartbeat))
        .route("/api/v1/nodes/{node_id}/tty/ws", get(proxies::ws_node_tty_handler))
        .route("/api/v1/tokens", get(routes::list_tokens).post(routes::create_token).delete(routes::delete_token))
        // BoboCloud Zero-Login Storefront
        .route("/api/v1/storefront/prepay", post(routes::storefront_prepay))
        .route("/api/v1/storefront/payment-status", get(routes::storefront_payment_status))
        .route("/api/v1/storefront/redeem", post(routes::storefront_redeem))
        .route("/api/v1/storefront/apply", post(routes::storefront_apply))
        .route("/api/v1/storefront/webhook", post(routes::storefront_gateway_webhook))
        .route("/api/v1/storefront/retry", post(routes::storefront_retry))
        .route("/api/v1/storefront/status", get(routes::storefront_status))
        .route("/api/v1/storefront/approve", get(routes::storefront_approve_get).post(routes::storefront_approve_post))
        .route("/api/v1/storefront/instances/{id}/sg", post(routes::storefront_sg_post))
        .route("/api/v1/storefront/instances/{id}/markdown", get(routes::storefront_markdown))
        // Instances, Active Port Discovery & WebSockets
        .route("/api/v1/instances", get(routes::list_instances).post(routes::create_instance))
        .route("/api/v1/instances/batch", post(routes::batch_instances))
        .route("/api/v1/instances/import", post(routes::import_instance).layer(axum::extract::DefaultBodyLimit::disable()))
        .route("/api/v1/instances/deploy-spec", post(routes::deploy_instance_spec))
        .route("/api/v1/instances/{name}/data-volume", post(routes::upload_instance_data_volume).layer(axum::extract::DefaultBodyLimit::disable()))
        .route("/api/v1/instances/discover-ports", post(routes::discover_ports_handler))
        .route("/api/v1/instances/{name}", get(routes::get_instance).patch(routes::patch_instance).delete(routes::delete_instance))
        .route("/api/v1/instances/{name}/resources", axum::routing::patch(routes::update_instance_resources))
        .route("/api/v1/instances/{name}/logs", get(routes::instance_logs))
        .route("/api/v1/instances/{name}/stats", get(routes::instance_stats))
        .route("/api/v1/instances/{name}/export", get(routes::export_instance))
        .route("/api/v1/instances/{name}/ports", get(routes::get_instance_ports).post(routes::add_instance_port).delete(routes::delete_instance_port))
        .route("/api/v1/instances/{name}/snapshots/{snap_id}/rollback", post(routes::rollback_snapshot))
        .route("/api/v1/instances/{name}/snapshot", post(routes::snapshot_instance_by_id))
        .route("/api/v1/instances/{name}/clone-to-nodes", post(routes::clone_instance_to_nodes))
        .route("/api/v1/instances/{name}/vnc/ws", get(proxies::ws_vnc_handler))
        .route("/api/v1/instances/{name}/tty/ws", get(proxies::ws_tty_handler))
        .route("/api/v1/instances/{name}/files", get(routes::instance_files_list).delete(routes::instance_files_delete))
        .route("/api/v1/instances/{name}/files/read", get(routes::instance_files_read))
        .route("/api/v1/instances/{name}/files/save", post(routes::instance_files_save))
        .route("/api/v1/instances/{name}/files/upload", post(routes::instance_files_upload).layer(axum::extract::DefaultBodyLimit::disable()))
        .route("/api/v1/instances/{name}/files/download", get(routes::instance_files_download))
        .route("/api/v1/instances/{name}/files/mkdir", post(routes::instance_files_mkdir))
        .route("/api/v1/instances/{name}/exec", post(mcp_proxy::instance_exec_api))
        .route("/api/v1/instances/{name}/mcp", get(mcp_proxy::instance_mcp_sse).post(mcp_proxy::instance_mcp_post))
        .route("/api/v1/secrets", get(mcp_proxy::list_secrets_api).post(mcp_proxy::upsert_secret_api))
        .route("/api/v1/secrets/{name}", delete(mcp_proxy::delete_secret_api))
        .route("/api/v1/proxy/outbound", any(mcp_proxy::outbound_secret_proxy))
        .route("/api/v1/instances/{name}/{action}", post(routes::instance_action))
        // WuYuan Gateway
        .route("/api/v1/gateway/rules", get(routes::list_gateway_rules).post(routes::wuyuan_expose).delete(routes::delete_gateway_rule))
        .route("/api/v1/gateway/mode", post(routes::set_gateway_mode))
        .route("/api/v1/wuyuan/expose", post(routes::wuyuan_expose))
        .route("/api/v1/wuyuan/policy", post(routes::wuyuan_policy))
        .route("/api/v1/wuyuan/status", get(routes::wuyuan_status))
        .route("/api/v1/wuyuan/action", post(routes::wuyuan_action))
        // Catalogs, Images & Snapshots
        .route("/api/v1/templates", get(routes::get_templates).post(routes::create_custom_template).put(routes::put_templates))
        .route("/api/v1/templates/{id}", delete(routes::delete_template))
        .route("/api/v1/templates/clone", post(routes::cow_clone_template))
        .route("/api/v1/hub", get(routes::get_hub).post(routes::deploy_from_hub))
        .route("/api/v1/appstore", get(routes::get_appstore).post(routes::deploy_from_appstore))
        .route("/api/v1/images", get(routes::list_images).post(routes::pull_or_build_image).delete(routes::delete_image))
        .route("/api/v1/images/a3s-has", get(routes::a3s_image_has))
        .route("/api/v1/images/a3s-load", post(routes::a3s_image_load).layer(axum::extract::DefaultBodyLimit::disable()))
        .route("/api/v1/images/prune", post(routes::prune_images))
        .route("/api/v1/snapshots", get(routes::list_snapshots).post(routes::create_snapshot).delete(routes::delete_snapshot))
        .route("/api/v1/snapshots/{id}/clones", post(routes::clone_snapshot))
        .route("/api/v1/snapshots/{id}/to-template", post(routes::snapshot_to_template))
        .route("/api/v1/volumes", get(routes::list_volumes_handler).post(routes::create_volume_handler).delete(routes::delete_volume_handler))
        .route("/api/v1/git/repos", get(routes::list_git_repos).post(routes::create_or_commit_git_repo))
        .route("/api/v1/git/repos/{name}", delete(routes::delete_git_repo))
        .route("/api/v1/git/repos/{name}/actions", post(routes::run_git_repo_action))
        // Native Compose Stacks & Railpack Git Deploy
        .route("/api/v1/stacks", get(routes::list_compose_stacks).post(routes::deploy_compose_stack))
        .route("/api/v1/stacks/{name}", get(routes::get_compose_stack).put(routes::deploy_compose_stack_named).delete(routes::delete_compose_stack))
        .route("/api/v1/git/railpack", post(routes::railpack_git_deploy))
        .route("/api/v1/git/ssh-keys", get(routes::list_git_ssh_keys).post(routes::add_git_ssh_key).delete(routes::delete_git_ssh_key))
        // Pages & Runtimes, Workers & Databases
        .route("/api/v1/pages", get(routes::list_pages).post(routes::create_page))
        .route("/api/v1/pages/{name}", axum::routing::put(routes::update_page).delete(routes::delete_page))
        .route("/_pages/{name}", get(routes::serve_page))
        .route("/_pages/{name}/", get(routes::serve_page))
        .route("/api/v1/runtimes", get(routes::list_runtimes).post(routes::create_runtime))
        .route("/api/v1/runtimes/clean-cache", post(routes::clean_runtime_cache))
        .route("/api/v1/workers", get(routes::list_workers).post(routes::create_worker).delete(routes::delete_worker))
        .route("/api/v1/workers/{name}", delete(routes::delete_worker_by_path))
        .route("/api/v1/workers/{name}/invoke", any(routes::invoke_worker))
        .route("/api/v1/databases", get(routes::list_databases).post(routes::create_database).delete(routes::delete_database))
        .route("/api/v1/databases/{id}", delete(routes::delete_database_by_path))
        .route("/api/v1/databases/{id}/whodb-login", get(routes::whodb_auto_login))
        .route("/api/v1/networks", get(routes::list_networks).post(routes::create_network))
        .route("/api/v1/networks/{name}", delete(routes::delete_network))
        .route("/api/v1/docker/daemon-config", get(ops_ext::get_docker_daemon_config).post(ops_ext::set_docker_daemon_config))
        .route("/api/v1/docker/mirror-speedtest", post(ops_ext::docker_mirror_speedtest))
        .route("/api/v1/system/docker-prune", post(ops_ext::docker_prune_unused))
        // Processes & Security
        .route("/api/v1/processes", get(routes::get_processes))
        .route("/api/v1/processes/{pid}", delete(routes::delete_process))
        .route("/api/v1/security/clamav", get(routes::get_clamav).post(routes::post_clamav))
        .route("/api/v1/files/list", get(proxies::files_list_api))
        .route("/api/v1/files/read", get(proxies::files_read_api))
        .route("/api/v1/files/write", axum::routing::put(proxies::files_write_api))
        // Backups, Recovery, PVE, WOL, Scale-to-Zero, Safehouse, Redeem & Alipay
        .route("/api/v1/backup/mounts", get(routes::list_backup_mounts))
        .route("/api/v1/backups", get(routes::list_backups).post(routes::post_backup))
        .route("/api/v1/backups/{id}/download", get(routes::download_backup))
        .route("/api/v1/backups/schedules", get(ops_ext::list_backup_schedules).post(ops_ext::create_backup_schedule))
        .route("/api/v1/backups/schedules/{id}", delete(ops_ext::delete_backup_schedule))
        .route("/api/v1/backups/run", post(ops_ext::run_backup_now))
        .route("/api/v1/recovery/export", get(ops_ext::export_recovery_bundle))
        .route("/api/v1/recovery/restore", post(ops_ext::restore_recovery_bundle).layer(axum::extract::DefaultBodyLimit::disable()))
        .route("/api/v1/pve/nodes", get(ops_ext::list_pve_nodes).post(ops_ext::add_pve_node))
        .route("/api/v1/pve/nodes/{id}", axum::routing::put(ops_ext::update_pve_node).delete(ops_ext::delete_pve_node))
        .route("/api/v1/pve/{id}/resources", get(ops_ext::pve_list_resources))
        .route("/api/v1/pve/{id}/action", post(ops_ext::pve_vm_action))
        .route("/api/v1/pve/{id}/install-node", post(ops_ext::pve_install_cyanbox_node))
        .route("/api/v1/pve/cluster-instances", get(ops_ext::pve_cluster_instances))
        .route("/api/v1/nodes/wol", post(ops_ext::send_wol_packet))
        .route("/api/v1/nodes/power-cost", get(ops_ext::get_power_cost_stats))
        .route("/api/v1/instances/{name}/scale-to-zero", post(ops_ext::set_scale_to_zero))
        .route("/_wake/{name}", any(ops_ext::wake_or_proxy_instance))
        .route("/_wake/{name}/{*path}", any(ops_ext::wake_or_proxy_instance))
        .route("/api/v1/safehouse/launch", post(ops_ext::launch_safehouse))
        .route("/api/v1/storefront/alipay-webhook", post(ops_ext::alipay_notify_webhook))
        .route("/api/v1/redeem-codes", get(ops_ext::list_redeem_codes).post(ops_ext::create_redeem_code))
        .route("/api/v1/webhooks", get(routes::list_webhooks).post(routes::create_webhook).delete(routes::delete_webhook))
        .route("/api/v1/notifications", get(routes::get_notifications).put(routes::put_notifications))
        .route("/api/v1/settings/resend", get(routes::get_resend_setting).put(routes::put_resend_setting))
        .route("/api/v1/ports/free", get(routes::get_free_port))
        .route("/api/v1/agents/runs", get(routes::list_agent_runs).post(routes::post_agent_run))
        .route("/api/v1/tasks", get(routes::list_tasks))
        .route("/api/v1/tasks/{id}", get(routes::get_task_by_id))
        .route("/api/v1/logs/system", get(routes::get_system_logs))
        // Reverse Proxies & File Upload Contracts
        .route("/vnc.html", get(proxies::serve_native_vnc_html))
        .route("/_scrcpy/{name}/", any(proxies::scrcpy_proxy_root))
        .route("/_scrcpy/{name}/{*path}", any(proxies::scrcpy_proxy_sub))
        .route("/_wuyuan/", any(proxies::wuyuan_proxy_root))
        .route("/_wuyuan/{*path}", any(proxies::wuyuan_proxy_sub))
        .route("/_whodb", any(proxies::whodb_proxy_root))
        .route("/_whodb/", any(proxies::whodb_proxy_root))
        .route("/_whodb/{*path}", any(proxies::whodb_proxy_sub))
        .route("/_files/{scope}/api/upload", post(proxies::files_upload_handler).layer(axum::extract::DefaultBodyLimit::disable()))
        .route("/_files/{scope}/", any(proxies::files_proxy_root).layer(axum::extract::DefaultBodyLimit::disable()))
        .route("/_files/{scope}/{*path}", any(proxies::files_proxy_sub).layer(axum::extract::DefaultBodyLimit::disable()))
        .route("/_db/{id}/", any(proxies::db_proxy_root))
        .route("/_db/{id}/{*path}", any(proxies::db_proxy_sub))
        // Embedded Frontend Static Fallback
        .route("/{*path}", get(serve_static))
        .layer(axum::middleware::from_fn(log_non_200_middleware))
        .with_state(state.clone());

    let listener = tokio::net::TcpListener::bind(&cfg.listen).await?;
    info!("锡安匣控制面已在 http://{} 就绪", cfg.listen);

    let shutdown_state = state.clone();
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        #[cfg(unix)]
        {
            use tokio::signal::unix::{signal, SignalKind};
            let mut sigterm = signal(SignalKind::terminate()).expect("SIGTERM handler");
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {},
                _ = sigterm.recv() => {},
            }
        }
        #[cfg(not(unix))]
        {
            let _ = tokio::signal::ctrl_c().await;
        }
        info!("收到退出信号，正在清理托管子进程...");
        let pids = shutdown_state.child_pids.read().await.clone();
        for (_name, pid) in pids {
            #[cfg(unix)]
            let _ = tokio::process::Command::new("kill")
                .arg("-TERM")
                .arg(pid.to_string())
                .status()
                .await;
        }
    })
    .await?;

    Ok(())
}
