# 锡安匣 · CyanBox 25 项真实 QA 修复规格与实施工单 (v0.6)

## Problem Statement

1. **多节点集群与 PVE 联动缺陷**：集群页残留无用的 RBAC 角色切换器；远端节点 Web SSH 黑屏/绿屏无提示符；SSE 断连报错；FileBrowser 切换节点仍回退本地文件；进程列表混入大量线程（`tokio-rt-worker`、`sqlx-sqlite-wor`）且无法按节点查看；新建实例弹窗缺少目标节点选择；PVE 虚拟机/LXC 未深度整合进实例列表与 Guest Agent 运维。
2. **实例管理与桌面镜像缺陷**：实例列表缺少按节点折叠分组；宿主机未托管 Docker 容器未纳管且数据库容器混入实例列表、删除数据库未彻底删容器；端口映射未同时显示宿主机与容器内端口及一键打开；VNC 顶部自定义工具栏异常；4 个 GUI/桌面镜像缺少中文字体或无法启动（`dwm`/`xfce`）；快照转模板回退为 `nginx:alpine`；备注不支持 Markdown；OCI 导出卡 65%；Scale-to-Zero 状态不可见且缺少创建后编辑 CPU/内存/磁盘。
3. **应用商店、编排、单二进制、WhoDB 与 Railpack 缺陷**：应用商店残留冲突的旧分类条且部分图标/简介缺失；Compose 环境变量缺少可视化编辑与数据库字段分项复制（导致 DSN 被误填到 Host）；编排中心默认模板引用不存在的 `cyanbox/nginx:13` 且编辑重部署未 `--force-recreate`；单二进制实例卡片仍显示 VNC/OCI 且无法查看 `.log` 或控制进程启停/暂停；WhoDB 免登未同步容器重启后动态端口漂移；Railpack 报 `os error 2`。
4. **Soft-Serve 公钥、Workers/Pages 与备份向导缺陷**：Soft-Serve 缺少官方 SSH 公钥管理面板与一键本机注册脚本；缺少独立的 Pages 管理与彻底删除 Worker（进程+DB+配置目录）；定时备份仍用自由文本 `all` 与原始 Cron，且 `inst-*-data.tar.gz` 仅 111 字节空包。

## Ordered Tickets

### Ticket 1: Cluster, Remote Node SSH/Files/Processes, PVE Deep Integration & Remove RBAC
- 移除集群页「管理员权限矩阵 (RBAC) / 切换角色视角」无用模块。
- 修复 `/api/v1/nodes/{node_id}/tty/ws` 双向 WebSocket PTY 透传（认证头、resize、立即触发终端提示符），前端 `/api/v1/events/stream` 增加静默指数退避重连。
- 修复 FileBrowser 切换目标节点时同时将 `nodeId` 透传给 `/api/v1/files/*` 与 `/_files/*` 代理，彻底隔离远端与本地文件系统。
- 进程列表过滤仅保留主进程（`TGID == PID`），支持按选定节点代理获取远端进程列表。
- 新建实例弹窗增加「目标节点」选择器并透传创建请求至选定节点。
- PVE 深度整合进实例列表：通过 `/api2/json/cluster/resources`、`status/*`、`vncproxy`、`termproxy` 及 QEMU Guest Agent，将 PVE VM/LXC 按 PVE 节点折叠分组展示，支持启停/挂起/快照/原生终端与 VNC 打开，以及一键安装 CyanBox 节点。

### Ticket 2: Instances UX, Native noVNC, Rebuild 4 GUI/Desktop Images, Snapshot-to-Template, Export & Hardware Edit
- 实例列表按节点（本机、远端节点、PVE 节点）折叠分组。
- 纳管宿主机 `docker ps` 未托管容器，彻底排除 `cyanbox-db-*` 数据库容器；修复 `DELETE /api/v1/databases/{id}` 强制 `docker rm -f`、清理卷与 SQLite。
- 端口行同时展示宿主机与容器内端口（如 `127.0.0.1:42773 -> 80/tcp`）并附带 `target="_blank"` 一键打开按钮。
- 移除自定义 VNC 顶部栏，直接嵌入原生 `/vnc.html`。
- 修复并实机重建 `cyanbox/browser:13`、`cyanbox/kiosk:13`、`cyanbox/desktop-dwm:13`、`cyanbox/desktop-xfce:13`（含 `fonts-wqy-microhei` + `fc-cache -fv`、修复 `dwm` 启动、修复 `xfce` WinXP Luna/LinXP/Bliss）并导入 `a3s-box`。
- 修复快照转模板持久化真实镜像、端口、环境变量与启动命令，不再回退 `nginx:alpine`。
- 实例备注升级为 Markdown 编辑与渲染预览。
- 修复 OCI 导出卡 65%，改为真实异步流式导出与错误透出。
- Scale-to-Zero 按钮展示明确开启/关闭状态；新增「编辑配置 (CPU/内存/磁盘)」弹窗（`docker update` / MicroVM 重配重启）。

### Ticket 3: App Store UX, Compose Visual Env Editor, Single-Binary Lifecycle, WhoDB Dynamic Port & Railpack
- 清理应用商店冲突的旧顶部分类条，统一为「全场景大类 -> 子类」二级筛选（隐藏空类、合并单项孤儿类）；完善图标 `onerror` 首字母徽标兜底与通俗中文简介。
- 安装弹窗自动解析 Compose YAML `environment:` 为可视化键值表单，严禁将 `*_URL`/`*_URI`/`*_HOST`/`*_DOMAIN` 填成随机密码；新增数据库速查复制卡（Host:Port、用户名、密码、库名、完整 DSN 分项复制）。
- 编排中心默认模板改用 `nginx:alpine` / `traefik/whoami:latest`；「编辑编排」保存后执行 `docker-compose up -d --force-recreate --remove-orphans`。
- 单二进制实例卡片隐藏 VNC/编排/OCI/快照，实时读取 `~/.cyanbox/apps/<name>/app.log`，修复原生进程启动/暂停(SIGSTOP/SIGCONT)/重启/停止控制。
- `whodb_auto_login` 连接前实时探测 Docker 容器最新宿主机端口并同步 SQLite，彻底修复重启后端口漂移导致免登失效。
- 修复 `railpack` 路径解析与 `railpack prepare <repo_dir> --plan-out <repo_dir>/railpack-plan.json` 调用。

### Ticket 4: Soft-Serve SSH Key Management, Full Workers & Pages Management, Beginner-Friendly Backup Wizard
- 新增 Soft-Serve 官方 SSH 公钥管理面板与 API（列表/添加/删除，即时生效无需手工改配置），附带一键复制本机 Bash 自动注册命令。
- 新增完整 **Pages** 独立管理前后端（`GET/POST/PUT/DELETE /api/v1/pages` + 部署与预览 URL）；彻底修复 Worker 删除（强杀 `workerd` 进程 + 删除 SQLite + 清理配置与工作目录）。
- 升级定时备份向导：目标改为实际数据库/实例多选勾选框（含全选），Cron 改为新手友好预设选择器（每天凌晨3点/每6小时/每周日/自定义），修复 `inst-<name>-data.tar.gz` 真实打包容器/实例挂载卷及数据库非空热备校验。
