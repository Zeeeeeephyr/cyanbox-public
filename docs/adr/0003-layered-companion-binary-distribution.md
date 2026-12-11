# 分层携带外部伴生单二进制与协议适配兜底

我们决定仅将轻量且跨平台核心必需的 `commons` / `commons.exe` 直接内嵌进 CyanBox 主 Rust 二进制（按目标操作系统条件嵌入并在启动时释放至 `<data_dir>/bin/`），而将无垣伴生组件（`caddy`、`cloudflared`、`tinyauth`）、编排组件（`komodo-core`、`periphery`、`ferretdb`）以及生态单二进制工具（`SFTPGo`、`dufs`、`WhoDB`、`Soft-Serve`、`workerd`、`ttyd`、`act`）统一放于 `<data_dir>/bin/`（随 `cyanbox-release.zip` 打包或由 `fetch_binaries.sh` 拉取）并由主进程督导；同时在 `/_files/{scope}/` 与 `/_db/{id}/` 代理层实现协议拦截适配与轻量化内置兜底页面。

- **Considered Options**: 将全部十余个外部二进制（合计超过 300MB）全部用 `include_bytes!` 塞进单个可执行文件。这会导致主二进制体积失控、交叉编译极易失败且难以独立升级单个工具。
- **Consequences**: 控制面本身保持轻量快速编译与跨平台结构；同时由于 Axum 层优先拦截 `/_files/inst-{name}/api/upload` 等前端契约并在外部工具未安装或未启动时提供内置可用响应，用户与 AI Agent 不会遭遇 502 白屏报错。
