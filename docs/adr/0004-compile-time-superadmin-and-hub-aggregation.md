# 编译期 SuperAdmin 主控密钥校验与零配置心跳汇聚

我们决定通过 `option_env!("CYANBOX_SUPER_ADMIN_KEY")` 在编译期向同源单二进制嵌入主控校验密钥（测试期内置默认值 `cyanbox-test-super-2026`），并规定默认无参数启动锁定为本机隔离的 `Admin` 节点；仅传入匹配 `--super-admin <KEY>` 或 `CYANBOX_SUPER_ADMIN_KEY` 时激活全域 `SuperAdmin` 主控（绑定默认前缀 `cyanbox` → `https://cyanbox-commons.3417087.xyz`，或 `hub-cyanbox` → `https://hub-cyanbox-commons.3417087.xyz`，支持 `--hub-url` 覆盖），密钥不匹配直接拒绝启动；普通 `Admin` 节点使用持久化 Ed25519 密钥对心跳签名并自动向主控注册。

- **Considered Options**: 编译两份独立二进制（`cyanbox-server` 与 `cyanbox-agent`），或在运行时允许任意节点通过未校验 API 参数自行提升为 `SuperAdmin`。前者破坏单二进制分发体验，后者存在集群越权风险。
- **Consequences**: 发行同一份可执行文件即可同时承担节点与主控；主控公网前缀严格对齐线上 `edge-gateway` 的 `*-commons.3417087.xyz` 路由校验规范，且普通节点无法窥探同集群其他节点资源。
