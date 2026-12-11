# CyanBox（锡安匣 · 波波云）技术实现规约（Spec）

**Status**: `ready-for-agent`  
**Glossary**: [GLOSSARY.md](../GLOSSARY.md)  
**ADRs**: [0001](./adr/0001-embedded-komodo-orchestrator.md), [0002](./adr/0002-unified-instance-and-storefront-lease.md), [0003](./adr/0003-layered-companion-binary-distribution.md), [0004](./adr/0004-compile-time-superadmin-and-hub-aggregation.md)

---

## Problem Statement

目前 `cyanbox/` 仅存在静态前端页面与媒体资源，控制台大部分功能仍依赖前端本地硬编码示例数据与 `localStorage` 模拟，缺乏真正的自托管控制平面后端；同时，自托管算力（MicroVM 与容器）、多节点编排、内网穿透、无登录试用交付、Web 远程桌面/终端、双向文件传输、数据库管理、私有 Git CI/CD 与边缘函数各自为政，部署配置繁琐、缺乏统一的中文目录与 AI Agent 自动化接口，无法以单二进制控制平面的形态开箱即用。

## Solution

基于 Rust、Axum、Tokio、Serde、SQLite 与 `rust-embed` 构建 **锡安匣 · CyanBox**（powered by **波波云 · BoboCloud**）全栈自托管控制平面：
1. 通过预构建脚本采集并本地化生成全中文 OCI 目录、自托管应用商店目录与 300+ Linux/Windows 进程白话字典并内嵌进二进制；
2. 完全接管并实装前端界面所有视图、模态框、iframe 面板与 WebSocket/SSE 通道，清除静态假数据；
3. 主进程内部自动拉起并托管真正的 Komodo Core、Periphery 与 FerretDB(SQLite) 编排栈、WuYuan `commons` 单网关、`a3s-box-sdk` KVM/WHPX MicroVM 与 `Kiri`/Docker 双模引擎、以及 `SFTPGo`/`dufs`、`WhoDB`、`Soft-Serve`、`workerd`、`ttyd`、`act` 等单二进制工具；
4. 统一对外提供带 OpenAPI 规范的 `/api/v1/*` REST/WS/SSE 接口（无代理本地回环直通 AI Agent，公网隧道强制 Bearer 校验）并配套发布 `cyanbox-control` Skill 与跨平台打包交付物 `cyanbox-release.zip`。

---

## Testing Seams（测试接缝设计）

为避免陷入碎片化内部细节测试，系统采用**最少、最高层级接缝**：
1. **主接缝 — 控制面 HTTP / WebSocket / SSE 外部契约接缝**：针对真实启动的 CyanBox Axum 控制面进程（绑定隔离的临时 `<data_dir>` 与随机空闲端口），直接通过 HTTP/WebSocket/SSE 客户端验证所有 `/api/v1/*`、`/api/v1/openapi.json`、`/_files/{scope}/`、`/_db/{id}/`、`WS .../vnc/ws`、`WS .../tty/ws` 与 `/api/v1/events/stream` 的端到端输入输出、鉴权边界与状态机流转。
2. **辅助接缝 — 预构建目录脚本产物接缝**：直接校验 `sync_catalogs.py` 在独立运行后输出的 3 份 `data/*.json` 文件的 JSON Schema、字段完整性与最小条目规模（如进程字典 >= 300 条）。

---

## User Stories

1. As a 波波云访客, I want to 在门户首页无需注册登录即可挑选套餐并提交实例申请, so that 我能快速发起算力试用申请并获得专属查询凭据。
2. As a 波波云访客, I want to 通过邮件中的 HMAC 签名链接或本地直审模式完成审批并激活实例, so that 系统自动交付独立的 **Instance**、SSH 凭据、无垣公网地址和可下载的 `.md` 配置指南。
3. As a 波波云租户（**StorefrontLease** 持有人）, I want to 使用 `ownerToken` 实时查看实例交付状态并增删入站安全组端口白名单, so that 我能自主控制实例的网络暴露边界。
4. As a **SuperAdmin**, I want to 在「概览」面板实时看到真实宿主机 CPU、内存、负载、硬盘、实例计数、穿透吞吐及实时事件流（SSE）, so that 我能掌握整个节点的真实运行健康度。
5. As a **SuperAdmin**, I want to 通过内建托管的 **Komodo Core** 与 **Periphery** 自动纳管本机节点，并能通过 Ed25519 公钥接入更多远端 **ClusterNode**, so that 我无需手动搭建外置编排服务端即可管理多节点集群。
6. As a **Admin**, I want to 在切换至普通管理员或使用租户 Token 时仅看到归属自身租户的 **Instance**、**WuYuanRule** 与数据库，且无法接入新节点或改动全局告警阈值, so that 多租户权限边界得到严格隔离。
7. As a 平台使用者, I want to 一键从六大基础隔离盒（**BoxFamily**：浏览器、Suckless DWM/XFCE 桌面、服务端、含 ReDroid 的开发环境、安全审计、Agent 沙箱）创建算力实例, so that 不同场景都能获得匹配的运行环境。
8. As a 平台使用者, I want to 在宿主机具备 KVM/WHPX 时自动通过 **MicroVM**（`a3s-box-sdk`）运行，而在无硬件虚拟化或容器模式下无缝切换至 **Kiri Container**（Docker Engine HTTP API）, so that 平台在不同硬件与操作系统上都能稳定调度算力。
9. As a 平台使用者, I want to 在创建或启动任何 **Instance** 时自动完成全量端口嗅探（合并 OCI `ExposedPorts`、模板默认端口与运行时监听套接字）并自动避让冲突绑定到本地回环端口（**PortBinding**）, so that 我无需手动查端口即可直接点击「上线」。
10. As a 平台使用者, I want to 为动态新开的自定义端口保留手动「添加端口」能力, so that 启动后才监听的新服务端口也能纳入 **PortBinding** 与网关暴露流程。
11. As a 平台使用者, I want to 在无垣网关面板初始化或切换 `Direct 2053 (50 Mbps)` 与 `CF Tunnel (~35 Mbps)` 模式，并对任意端口一键执行 `commons expose` 与 `public`/`protected`（Tinyauth）策略切换, so that 我能把内部服务安全便捷地发布到独立公网子域名。
12. As a 平台使用者, I want to 在浏览器内直接打开所有 MicroVM、Linux/Windows 桌面与 ReDroid 安卓容器的 noVNC 远程桌面（`WS /vnc/ws`）, so that 我无需本地安装 VNC 客户端即可图形化操作。
13. As a 平台使用者, I want to 在浏览器内使用 `xterm.js` + `ttyd` 网页终端（`WS /tty/ws`）并支持 ZMODEM 双向文件传输与拖拽上传, so that 我能像本地终端一样直接收发文件。
14. As a 平台使用者, I want to 在「双向文件」和宿主机「文件管理」标签页通过 `/_files/{scope}/` 直接浏览、断点上传与打包下载文件（由 `SFTPGo`/`dufs` 驱动并在缺失时有内置界面兜底）, so that 文件管理操作零障碍。
15. As a 平台使用者, I want to 在「数据库」面板创建并管理 PostgreSQL、MySQL、Redis，并直接内嵌打开 `WhoDB`（`/_db/{id}/`）可视化界面, so that 无需额外客户端即可完成库表操作。
16. As a 平台使用者, I want to 在「镜像市场」和「应用商店」搜索中文翻译后的 OCI Hub（PandaStack、Pullrun、E2B、Cua、LinuxServer、ReDroid）与全栈自托管应用（Docker/Compose、单二进制、1Panel `localApps.zip`）并一键部署, so that 非英文用户也能直观检索和部署开源应用。
17. As a 开发者, I want to 在「代码与构建」模块管理内建 `Soft-Serve` 私有 Git 仓库，在线编辑 TOML 并通过 Komodo Resource Sync 同步编排，以及触发 Komodo Build/Procedure/Action 与 `nektos/act` 本地工作流, so that 代码托管与 CI/CD 全部自托管闭环。
18. As a 开发者, I want to 在「边缘函数」模块管理托管的 `workerd` Worker 与静态 Pages，配置 KV/DO 绑定并热重载代码, so that 我能在本地/私有节点运行轻量边缘逻辑。
19. As a 运维人员, I want to 在「进程管理」中看到经 300+ 中英字典翻译后的白话进程解释与安全级别标签，并在受保护护栏下安全终止可疑/失控进程, so that 我能避免误杀系统核心进程的同时快速排查异常。
20. As a 运维人员, I want to 触发 ClamAV 病毒查杀扫描并查看结果，以及将全量面板、数据库和实例快照导出至本地归档、S3 对象存储或 Telegram Bot（`CloudFlare-ImgBed`）, so that 系统安全与容灾备份有据可依。
21. As a 运维人员, I want to 配置签名 HTTP Webhook、`ntfy` 移动推送和浏览器 `window.Notification` 弹窗，由 SSE 实时事件总线统一驱动, so that 实例异常、构建完成或安全告警能第一时间送达。
22. As an AI Agent, I want to 通过本地回环地址免鉴权读取 `/api/v1/openapi.json`、`/api/v1/system` 与 `skills/cyanbox-control/SKILL.md`, so that 我能全自动编排实例生命周期、端口上线、策略切换、进程治理与备份。

---

## Implementation Decisions

### 1. 目录与数据采集层（Pre-Build Catalogs）
- **仓库与静态嵌入布局**：前端生产资源（`index.html`、媒体与 Logo）统一置于 `cyanbox/` 子目录，三份静态中文数据目录置于 `data/`，DWM/XFCE 与 24 个标准模板 Guest 配方置于 `guest/`（整合用户精选 Suckless `dwm`/`st`/`slock`、仅按引用关系提取的 `.local/bin` 辅助脚本与高仿 WinXP XFCE 主题配方）。控制面通过 `rust-embed` 编译期嵌入 `cyanbox/` 与 `data/`。
- **预构建采集脚本**：提供可独立运行的 Python 脚本拉取上游仓库元数据，生成三份结构化简体中文 JSON：
  - `oci-hub-zh.json`：整合 PandaStack、Pullrun、E2B、Cua、LinuxServer、ReDroid 索引（含中文标题、分类、默认端口、镜像、简介）；
  - `appstore-zh.json`：整合 `awesome-selfhosted`、`awesome-selfhosted-ai` 与 `okxlin/appstore`（`localApps.zip`），过滤闭源商业 SaaS 与专用硬件设备，保留 Docker/Compose、Go/Rust/C++ 单二进制、Python/Node/PHP、Static/Workers 及 1Panel 应用并完成中文摘要；API 默认支持关键字搜索与分页；
  - `process-dict.json`：覆盖 300+ Linux 守护进程/systemd 单元与 Windows 系统/服务进程，包含白话中文说明与安全级别（`critical` / `service` / `normal` / `suspicious`）。

### 2. 核心工作区架构与外部伴生督导（Supervisor）
- **Cargo Workspace 结构**：根包提供 Axum 主控制面与 CLI；独立子 crate `komodo-adapter` 固定 `komodo_client = "2.3.2"` 版本封装所有 Komodo Core 契约调用。
- **分层二进制携带与督导**：
  - `commons` / `commons.exe` 按目标平台直接编译期嵌入主二进制，启动时释放到 `<data_dir>/bin/` 并托管拉起 `127.0.0.1:19527` 守护进程；随发布包分发配套 `caddy`、`cloudflared`、`tinyauth`。
  - **Komodo 原生内建闭环**：无 `KOMODO_URL` 外部配置、无假模拟。主进程内置生命周期督导器，在启动时生成或加载持久化 Ed25519 密钥与管理员 API 凭据，依次拉起并健康检查 `<data_dir>/bin/` 下的 `ferretdb`（优先 v1.24 `--handler=sqlite` 绑定本地目录 `127.0.0.1:27017`；若遇 Mongo 索引/聚合语法不兼容则自动切换为托管型 `Postgres + FerretDB v2` 闭环）→ `komodo-core`（端口 `127.0.0.1:9120`）→ `periphery`（端口 `127.0.0.1:8120`），并在 Komodo 初始化后自动将本机 Periphery 注册为默认在线 **ClusterNode**。
- **编译期 SuperAdmin 密钥与零配置集群汇聚**：
  - 编译期通过 `option_env!("CYANBOX_SUPER_ADMIN_KEY")` 嵌入主控校验密钥（测试期默认 `cyanbox-test-super-2026`）。
  - 同源单二进制默认无参数启动锁定为本机隔离的 `Admin` 节点（本地全功能含内建 Komodo 均可用，但不可见集群其他节点）；仅传入匹配 `--super-admin <KEY>` 或 `CYANBOX_SUPER_ADMIN_KEY` 时才激活全域 `SuperAdmin` 主控模式（密钥错误或空值直接拒绝启动）。
  - `SuperAdmin` 主控启动后自动通过无垣网关绑定前缀 `cyanbox`（暴露默认汇聚入口 `https://cyanbox-commons.3417087.xyz`；加 `hub` 则放左侧为 `hub-cyanbox` → `https://hub-cyanbox-commons.3417087.xyz`，均支持 `--hub-url` 覆盖）。所有默认 `Admin` 节点启动后在后台自动生成持久化 `node_id` 与 Ed25519 密钥，获得无垣公网地址（或指定 `--hub-url`）后自动以 Ed25519 签名向主控 `POST /api/v1/cluster/heartbeat` 汇报节点地址、实例与穿透规则，主控端零配置汇聚纳管。
  - **生态伴生单二进制督导**：主进程统一扫描 `<data_dir>/bin/` 与系统 `PATH`，按需拉起与守护 `SFTPGo`、`dufs`、`WhoDB`、`Soft-Serve`、`workerd`、`ttyd`、`act`；另提供一键下载准备脚本供未打包环境快速补齐二进制。

### 3. 双模算力引擎与六大隔离盒
- **MicroVM 优先 + Kiri 容器兜底**：Linux KVM / Windows WHPX 就绪且模板适合 MicroVM 时调用 `a3s-box-sdk`（`3.3.0`，按 OS 条件隔离平台细节）创建与克隆 CoW 快照；当 `/dev/kvm` 不可用、跨平台不支持硬件虚拟化或指定容器/ReDroid 镜像时，自动通过 Docker Engine HTTP API（兼容 `libracoder/kiri` 与标准 Docker daemon）调度容器。
- **24 个标准隔离盒模板配方与双桌面并存**：直接采纳已验证的 24 个 Debian 13 模板配方并修复包名（`dev-android` 替换为 `adb/fastboot/apksigner/zipalign/default-jdk/gradle`；`monitor` 使用 `mitmproxy/tcpdump/suricata/nmap/tshark`）；`/usr/local/bin/cyan-webstack` 统一引导 `go`/`node`/`python`/`php` 空实例默认占位服务；拆分 `dwm`（`cyanbox/desktop-dwm:13`，内置源码编译的 `dwm`/`st`/`slock` 与精选脚本）与 `xfce`（`cyanbox/desktop-xfce:13`，优先安装 `rozniak/xfce-winxp-tc` + `ashdxt/xfce-winxp-tc-Installer`，遇依赖冲突平滑回退至 `B00merang-Project/windows-xp` Luna 主题）；ReDroid 按宿主是否具备嵌套 KVM 分别支持原生容器与 `docker-android` 模式。

### 4. 主动端口发现、回环绑定与 WuYuan 网关
- **主动端口发现与回环转发**：每次创建或启动 **Instance**（及调用 `discover-ports`）时，合并解析镜像 `ExposedPorts`、模板 `ports` 与运行时监听端口；对未映射到宿主机或与现有端口冲突（含 `<1024` 特权端口）的内部端口，在后台自动分配空闲本地端口并启动 Tokio TCP Loopback 转发器（`127.0.0.1:<host_port> -> <instance_ip>:<container_port>`），持久化为 **PortBinding**。手动「添加端口」作为启动后动态端口的补充入口。
- **无垣网关调度**：调用本机 `127.0.0.1:19527` HTTP 控制接口执行上下线、模式切换（`direct2053` 上报 `50 Mbps` / `tunnel` 上报 `~35 Mbps`）、`expose`（HTTP/TCP/Unix）与 `policy`（`public` / `protected`），生成 `<prefix>-commons.3417087.xyz` 与 `<port>-<prefix>-commons.3417087.xyz` 访问地址。未初始化 `prefix` 时在无垣面板引导一键激活而不阻塞本地核心功能。

### 5. BoboCloud Zero-Login Storefront 状态机与双轨鉴权
```
[POST /storefront/apply] ──▶ PENDING ──▶ REVIEW (生成 ownerToken + HMAC approvalPath)
                                             │
                 ┌───────────────────────────┴───────────────────────────┐
         (RESEND_API_KEY 已配置)                              (未配置 RESEND_API_KEY)
                 ▼                                                       ▼
       Resend 发信至 admin@3417087.xyz                            本地签名直审模式
                 └───────────────────────────┬───────────────────────────┘
                                             ▼
                         [GET/POST /storefront/approve] ──▶ ACTIVE
                    (异步拉起真实 Instance + 端口发现 + 交付凭据/SG规则/.md文档)
```
- **复用 `edge-gateway` 申请与隧道签发链路**：100% 复用 `commons-domains/packages/edge-gateway` 的 `PREFIX`（`^[a-z0-9-]{2,32}$`）、`RESERVED` 保留词校验、状态流转、HMAC 审批与隧道签发契约；支持邮箱 / 微信 / 手机号联系信息输入，审批通过后立即创建独立 **Instance** 并自动绑定申请域名前缀打通无垣公网访问，输出统一步骤的 `.md` 配置指南。当配置 `EDGE_GATEWAY_URL` 且公网可达时联动线上网关，未配置时运行完全同构的本地闭环状态机。
- **鉴权安全边界**：
  - 仅当连接对端 IP 为 `127.0.0.1` 或 `::1` **且**请求头不包含任何公网代理转发头（`X-Forwarded-For`、`X-Real-IP`、`CF-Connecting-IP`、`Forwarded`、`X-Forwarded-Host`）时，免除 Bearer Token 校验（赋予当前节点自身角色对应的本机操作权限，供本地 AI Agent 使用；普通 `Admin` 节点本地免密亦严格隔离在本机，不可见其他集群节点）。
  - 公网或代理请求必须携带管理员 Bearer Token（按 `SuperAdmin` / `Admin` 角色与 `tenant_id` 隔离），或携带有效的 `StorefrontLease` `ownerToken` 访问专属交付接口。HMAC 签名秘钥持久化存储于 `<data_dir>`，重启不失效。

### 6. WebSocket 代理、协议适配与统一事件总线
- **VNC & TTY WebSocket**：`/api/v1/instances/{name}/vnc/ws` 由 Tokio 直接完成 WebSocket 与实例 VNC TCP 端口的 RFB 二进制双向桥接；`/api/v1/instances/{name}/tty/ws` 优先代理至受控 `ttyd`，未就绪时由 Rust 原生 PTY / Docker Exec / SSH 通道直接桥接，完整兼容 `xterm.js` 与 `zmodem.js` 二进制帧。
- **`/_files/{scope}/` 与 `/_db/{id}/` 反代与契约适配**：Axum 路由优先拦截前端约定的 `/_files/inst-{name}/api/upload?name=...` 并完成实盘写入返回 `{ ok: true }`；其余文件管理路径反代至 `SFTPGo`/`dufs`，数据库管理反代至 `WhoDB`；若对应外部工具未就绪，则回退渲染内置轻量化兼容管理界面，确保零 502。
- **进程护栏、ClamAV、备份与 SSE 总线**：`DELETE /api/v1/processes/{pid}` 默认拒绝终止 `critical` 核心进程及控制面自身/受管核心子进程（仅 `SuperAdmin` 加 `?force=true` 可覆盖系统进程限制，且严禁自杀）；ClamAV 调用 `clamscan`/`clamd` 真实扫描；备份支持本地 `.tar.gz`/`.zip` 打包下载及 S3 / Telegram(`CloudFlare-ImgBed`) 上传（无凭据时明确提示未配置）；所有关键事件通过 `/api/v1/events/stream`（SSE）实时推送至前端弹窗并按配置触发签名 Webhook 与 `ntfy` 推送。

### 7. 前端全量接线与 OpenAPI / Skill 交付
- **前端全量实时化**：严格保留 `cyanbox/index.html` 原有视觉样式、动画与布局结构，移除内部预设假实例、假节点、假规则、假仓库与假数据库数据，全部改接真实 `/api/v1/*` 接口与 SSE `/api/v1/events/stream`（兼容保留前端已有 `/api/v1/storefront/status` 等精确字段契约）。
- **API 文档与 Agent Skill**：内置生成 `/api/v1/openapi.json` 覆盖全量端点；交付 `skills/cyanbox-control/SKILL.md`（含 `name: cyanbox-control` frontmatter）与 `references/api-reference.md`；最终打包 `cyanbox-release.zip`。

---

## Testing Decisions

- **测试原则**：仅测试控制面外部可观察行为（HTTP 状态码、JSON 响应体、SSE 事件流、WebSocket 帧转发、SQLite 持久化跨重启一致性、文件落盘与压缩包完整性），不针对内部私有函数编写脆弱的模拟单元测试。
- **核心覆盖范围**：
  1. **目录数据验证**：运行 `sync_catalogs.py` 验证 3 份 `data/*.json` 可解析、字段规范且进程字典条目数 >= 300；
  2. **鉴权与角色隔离验证**：分别模拟直连回环（无代理头）、带 `X-Forwarded-For` 的无 Token 请求、`Admin` 租户 Token 与 `SuperAdmin` Token，验证权限与隔离响应；
  3. **核心业务闭环验证**：OpenAPI 文档可达性；Storefront `apply -> approve -> status -> sg -> markdown` 完整状态机；算力实例创建/端口自动发现/手动端口/回环代理；WuYuan 网关上下线与策略切换；Komodo 节点/Stack/Build/Procedure/Action/TOML Sync 集成；`/_files/` 上传与 `/_db/` 路由；VNC/TTY WebSocket 握手；进程字典过滤与 `critical` 保护拦截；本地备份归档生成与 Webhook/SSE 事件推送；
  4. **构建与打包验证**：`cargo check`、`cargo build --release` 零错误通过，验证 `cyanbox-release.zip` 解压与内容完整性。

---

## Out of Scope

- 保留或连接任何外部单独部署的 `KOMODO_URL` 服务（已明确排除）。
- 未配置外部云厂商秘钥（如 Resend、S3、Telegram、Cloudflare Edge DNS）情况下的真实外网公网投递验证（将验证本地签名模式、本地归档生成与未配置报错返回逻辑，并在秘钥注入后支持直接真投递）。
- 前端重新设计 UI 风格或新增超出当前控制面视图范围的独立 Web App。

---

## Further Notes

- 已同步更新领域词汇表 [GLOSSARY.md](../GLOSSARY.md) 与 3 份架构决策记录（`docs/adr/0001` ~ `0003`）。
- 需要注意的关键编译/运行观察点将在编码启动前第一优先验证：
  1. `komodo-core` 从 `moghtech/komodo` 编译并配合 `FerretDB v1.24 (--handler=sqlite)` 的实际启动兼容性；
  2. `a3s-box-sdk 3.3.0` 在本机 Linux x86_64 下的 `libkrun` 链接要求与 Windows 交叉编译条件隔离。
