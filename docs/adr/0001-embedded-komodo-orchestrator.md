# 内建托管真实 Komodo Core + Periphery + FerretDB(SQLite) 闭环

我们决定不在 CyanBox 中保留 `KOMODO_URL` 外部配置，也不用 SQLite 伪造模拟编排行为；而是由 CyanBox 主进程内部自动拉起并托管真正的 **Komodo Core**、`Periphery` 与 `FerretDB`（启用 `--handler=sqlite` 将 MongoDB 协议数据直接落盘至本地 SQLite 目录），并通过 `crates/komodo-adapter` 锁定 `komodo_client = "2.3.2"` 直连本机托管的 Komodo Core。

- **Considered Options**: (1) 保留 `KOMODO_URL` 连接外部独立部署的 Komodo Core；(2) 用本地 SQLite 状态表模拟 Komodo API。前者破坏单二进制开箱即用体验，后者无法提供真正的 Komodo 集群、Ed25519 Periphery 通信与完整 TOML Resource Sync 原生能力。
- **Consequences**: 首次构建/准备阶段需产出并携带 `komodo-core`、`periphery` 与 `ferretdb` 二进制至 `<data_dir>/bin/`；若实测发现 `komodo-core` 的个别 MongoDB 索引或聚合语句与 FerretDB v1.24 SQLite handler 存在协议不兼容，需触发决策切换托管后端（如托管型 FerretDB v2+Postgres 或 Mongo 容器），但依然保持对用户的零外部配置体验。
