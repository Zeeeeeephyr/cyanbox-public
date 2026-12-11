use std::path::Path;

use anyhow::{Context, Result};
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions},
    SqlitePool,
};

pub async fn init_db(data_dir: &Path) -> Result<SqlitePool> {
    let db_path = data_dir.join("cyanbox.db");
    let opts = SqliteConnectOptions::new()
        .filename(&db_path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal);
    let pool = SqlitePoolOptions::new()
        .max_connections(8)
        .connect_with(opts)
        .await
        .with_context(|| format!("打开 SQLite 数据库失败: {}", db_path.display()))?;

    let schema = [
        r#"CREATE TABLE IF NOT EXISTS instances (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL UNIQUE,
            kind TEXT NOT NULL,
            engine TEXT NOT NULL,
            template_id TEXT NOT NULL,
            image TEXT NOT NULL,
            status TEXT NOT NULL,
            ip TEXT NOT NULL DEFAULT '127.0.0.1',
            primary_port INTEGER NOT NULL DEFAULT 0,
            cpus INTEGER NOT NULL DEFAULT 2,
            memory_mib INTEGER NOT NULL DEFAULT 2048,
            disk_mib INTEGER NOT NULL DEFAULT 8192,
            tenant_id TEXT NOT NULL DEFAULT 'default',
            node_id TEXT NOT NULL,
            runtime_ref TEXT NOT NULL DEFAULT '',
            created_at TEXT NOT NULL
        )"#,
        r#"CREATE TABLE IF NOT EXISTS storefront_leases (
            id TEXT PRIMARY KEY,
            instance_id TEXT NOT NULL,
            prefix TEXT NOT NULL UNIQUE,
            plan_id TEXT NOT NULL,
            plan_name TEXT NOT NULL,
            spec TEXT NOT NULL,
            name TEXT NOT NULL,
            contact TEXT NOT NULL,
            purpose TEXT NOT NULL,
            status TEXT NOT NULL,
            mail_status TEXT NOT NULL DEFAULT 'LOCAL',
            owner_token_hash TEXT NOT NULL,
            approval_nonce_hash TEXT NOT NULL DEFAULT '',
            approval_expires INTEGER NOT NULL DEFAULT 0,
            username TEXT NOT NULL DEFAULT 'cyan',
            password TEXT NOT NULL DEFAULT '',
            wuyuan_url TEXT NOT NULL DEFAULT '',
            sg_rules_json TEXT NOT NULL DEFAULT '[]',
            created_at TEXT NOT NULL
        )"#,
        r#"CREATE TABLE IF NOT EXISTS port_bindings (
            id TEXT PRIMARY KEY,
            instance_id TEXT NOT NULL,
            container_port INTEGER NOT NULL,
            host_port INTEGER NOT NULL,
            proto TEXT NOT NULL,
            loopback TEXT NOT NULL,
            source TEXT NOT NULL,
            label TEXT NOT NULL,
            UNIQUE(instance_id, container_port, proto)
        )"#,
        r#"CREATE TABLE IF NOT EXISTS wuyuan_rules (
            id TEXT PRIMARY KEY,
            instance_id TEXT NOT NULL DEFAULT '',
            port INTEGER NOT NULL,
            name TEXT NOT NULL,
            proto TEXT NOT NULL,
            target TEXT NOT NULL,
            subdomain TEXT NOT NULL,
            policy TEXT NOT NULL,
            cli TEXT NOT NULL,
            enabled INTEGER NOT NULL DEFAULT 1,
            tenant_id TEXT NOT NULL DEFAULT 'default',
            node_id TEXT NOT NULL
        )"#,
        r#"CREATE TABLE IF NOT EXISTS snapshots (
            id TEXT PRIMARY KEY,
            instance_id TEXT NOT NULL,
            name TEXT NOT NULL,
            size_mb INTEGER NOT NULL DEFAULT 0,
            backend TEXT NOT NULL,
            path TEXT NOT NULL DEFAULT '',
            created_at TEXT NOT NULL
        )"#,
        r#"CREATE TABLE IF NOT EXISTS cluster_nodes (
            node_id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            pubkey TEXT NOT NULL,
            endpoint_url TEXT NOT NULL DEFAULT '',
            wuyuan_url TEXT NOT NULL DEFAULT '',
            status TEXT NOT NULL,
            role TEXT NOT NULL,
            last_seen TEXT NOT NULL,
            meta_json TEXT NOT NULL DEFAULT '{}',
            instances_json TEXT NOT NULL DEFAULT '[]',
            rules_json TEXT NOT NULL DEFAULT '[]'
        )"#,
        r#"CREATE TABLE IF NOT EXISTS api_tokens (
            id TEXT PRIMARY KEY,
            label TEXT NOT NULL,
            role TEXT NOT NULL,
            tenant_id TEXT NOT NULL,
            token_hash TEXT NOT NULL UNIQUE,
            created_at TEXT NOT NULL
        )"#,
        r#"CREATE TABLE IF NOT EXISTS managed_databases (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            engine TEXT NOT NULL,
            host TEXT NOT NULL,
            port INTEGER NOT NULL,
            username TEXT NOT NULL,
            password TEXT NOT NULL,
            tool TEXT NOT NULL DEFAULT 'whodb',
            container_id TEXT NOT NULL DEFAULT '',
            status TEXT NOT NULL,
            tenant_id TEXT NOT NULL DEFAULT 'default',
            created_at TEXT NOT NULL
        )"#,
        r#"CREATE TABLE IF NOT EXISTS edge_workers (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL UNIQUE,
            route TEXT NOT NULL,
            kv TEXT NOT NULL DEFAULT '',
            do_bind TEXT NOT NULL DEFAULT '',
            code TEXT NOT NULL,
            status TEXT NOT NULL,
            port INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL
        )"#,
        r#"CREATE TABLE IF NOT EXISTS webhooks (
            id TEXT PRIMARY KEY,
            url TEXT NOT NULL,
            secret TEXT NOT NULL DEFAULT '',
            events_json TEXT NOT NULL DEFAULT '["*"]',
            enabled INTEGER NOT NULL DEFAULT 1,
            created_at TEXT NOT NULL
        )"#,
        r#"CREATE TABLE IF NOT EXISTS backups (
            id TEXT PRIMARY KEY,
            kind TEXT NOT NULL,
            target TEXT NOT NULL,
            path TEXT NOT NULL,
            size_bytes INTEGER NOT NULL DEFAULT 0,
            status TEXT NOT NULL,
            detail TEXT NOT NULL DEFAULT '',
            created_at TEXT NOT NULL
        )"#,
        r#"CREATE TABLE IF NOT EXISTS settings (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        )"#,
        r#"CREATE TABLE IF NOT EXISTS agent_runs (
            id TEXT PRIMARY KEY,
            kind TEXT NOT NULL,
            status TEXT NOT NULL,
            input_json TEXT NOT NULL DEFAULT '{}',
            output_json TEXT NOT NULL DEFAULT '{}',
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        )"#,
        r#"CREATE TABLE IF NOT EXISTS events (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            level TEXT NOT NULL,
            category TEXT NOT NULL,
            message TEXT NOT NULL,
            created_at TEXT NOT NULL
        )"#,
        r#"CREATE TABLE IF NOT EXISTS volumes (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL UNIQUE,
            driver TEXT NOT NULL DEFAULT 'local-cow',
            mount_path TEXT NOT NULL DEFAULT '/data',
            host_path TEXT NOT NULL,
            quota_gb INTEGER NOT NULL DEFAULT 10,
            instance_name TEXT NOT NULL DEFAULT '',
            created_at TEXT NOT NULL
        )"#,
        r#"CREATE TABLE IF NOT EXISTS custom_templates (
            id TEXT PRIMARY KEY,
            family TEXT NOT NULL DEFAULT 'custom',
            image TEXT NOT NULL DEFAULT '',
            source_type TEXT NOT NULL DEFAULT 'dockerfile',
            spec_json TEXT NOT NULL DEFAULT '{}',
            read_only INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL
        )"#,
        r#"CREATE TABLE IF NOT EXISTS secrets (
            name TEXT PRIMARY KEY,
            ciphertext TEXT NOT NULL,
            allowed_domains TEXT NOT NULL DEFAULT '*',
            created_at TEXT NOT NULL
        )"#,
        r#"CREATE TABLE IF NOT EXISTS backup_schedules (
            id TEXT PRIMARY KEY,
            target_type TEXT NOT NULL,
            target_id TEXT NOT NULL,
            cron_expr TEXT NOT NULL,
            retention INTEGER NOT NULL DEFAULT 7,
            destination TEXT NOT NULL DEFAULT 'local',
            include_oci INTEGER NOT NULL DEFAULT 0,
            enabled INTEGER NOT NULL DEFAULT 1,
            last_run_at TEXT NOT NULL DEFAULT '',
            created_at TEXT NOT NULL
        )"#,
        r#"CREATE TABLE IF NOT EXISTS pve_nodes (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            api_url TEXT NOT NULL,
            token_id TEXT NOT NULL,
            token_secret TEXT NOT NULL,
            node_name TEXT NOT NULL DEFAULT 'pve',
            verify_tls INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL
        )"#,
        r#"CREATE TABLE IF NOT EXISTS redeem_codes (
            code TEXT PRIMARY KEY,
            plan_id TEXT NOT NULL DEFAULT 'trial',
            duration_hours INTEGER NOT NULL DEFAULT 24,
            max_uses INTEGER NOT NULL DEFAULT 1,
            used_count INTEGER NOT NULL DEFAULT 0,
            expires_at TEXT NOT NULL DEFAULT '',
            created_at TEXT NOT NULL
        )"#,
        r#"CREATE TABLE IF NOT EXISTS storefront_payments (
            id TEXT PRIMARY KEY,
            lease_id TEXT NOT NULL,
            amount_cents INTEGER NOT NULL,
            channel TEXT NOT NULL DEFAULT 'alipay',
            status TEXT NOT NULL DEFAULT 'PENDING_PAYMENT',
            raw_payload TEXT NOT NULL DEFAULT '{}',
            created_at TEXT NOT NULL
        )"#,
    ];

    for ddl in schema {
        sqlx::query(ddl).execute(&pool).await?;
    }

    // Idempotent schema migrations for existing SQLite files
    for alter in [
        "ALTER TABLE instances ADD COLUMN env_json TEXT NOT NULL DEFAULT '{}'",
        "ALTER TABLE instances ADD COLUMN command_json TEXT NOT NULL DEFAULT '[]'",
        "ALTER TABLE instances ADD COLUMN volumes_json TEXT NOT NULL DEFAULT '[]'",
        "ALTER TABLE instances ADD COLUMN ports_json TEXT NOT NULL DEFAULT '[]'",
        "ALTER TABLE instances ADD COLUMN notes TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE instances ADD COLUMN scale_to_zero INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE instances ADD COLUMN idle_timeout_secs INTEGER NOT NULL DEFAULT 300",
        "ALTER TABLE instances ADD COLUMN last_active_at TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE instances ADD COLUMN ephemeral INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE instances ADD COLUMN expires_at TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE storefront_leases ADD COLUMN amount_cents INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE storefront_leases ADD COLUMN expires_at TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE storefront_leases ADD COLUMN redeem_code TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE cluster_nodes ADD COLUMN remark TEXT NOT NULL DEFAULT ''",
    ] {
        let _ = sqlx::query(alter).execute(&pool).await;
    }

    let _ = sqlx::query("INSERT OR IGNORE INTO settings(key, value) VALUES('pay_gateway_url', ?)")
        .bind(crate::config::PAY_GATEWAY_URL)
        .execute(&pool)
        .await;
    let _ = sqlx::query("INSERT OR IGNORE INTO settings(key, value) VALUES('storefront_pages_url', ?)")
        .bind(crate::config::STOREFRONT_PAGES_URL)
        .execute(&pool)
        .await;

    // Migrate only the former built-in endpoints; preserve operator overrides.
    let _ = sqlx::query("UPDATE settings SET value = ? WHERE key = 'pay_gateway_url' AND value = ?")
        .bind(crate::config::PAY_GATEWAY_URL)
        .bind("https://cyanbox-pay-gateway.willassange.workers.dev")
        .execute(&pool).await;
    let _ = sqlx::query("UPDATE settings SET value = ? WHERE key = 'storefront_pages_url' AND value = ?")
        .bind(crate::config::STOREFRONT_PAGES_URL)
        .bind("https://cyanbox-idc.pages.dev")
        .execute(&pool).await;

    Ok(pool)
}

pub async fn get_setting(pool: &SqlitePool, key: &str) -> Option<String> {
    sqlx::query_scalar::<_, String>("SELECT value FROM settings WHERE key = ?")
        .bind(key)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
}

pub async fn set_setting(pool: &SqlitePool, key: &str, value: &str) -> Result<()> {
    sqlx::query("INSERT INTO settings(key, value) VALUES(?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
        .bind(key)
        .bind(value)
        .execute(pool)
        .await?;
    Ok(())
}
