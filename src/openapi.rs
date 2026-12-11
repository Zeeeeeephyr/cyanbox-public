use serde_json::{json, Value};

pub fn build_openapi_doc() -> Value {
    let paths = json!({
        "/api/v1/system": { "get": { "summary": "获取宿主机实时算力、无垣状态与编排引擎摘要", "tags": ["System"] } },
        "/api/v1/cluster/nodes": {
            "get": { "summary": "列出集群节点（SuperAdmin 可见汇聚全部节点，Admin 仅见本机）", "tags": ["Cluster"] },
            "post": { "summary": "SuperAdmin 接入远端集群节点", "tags": ["Cluster"] }
        },
        "/api/v1/cluster/heartbeat": { "post": { "summary": "普通 Admin 节点使用 Ed25519 签名向主控发送心跳并汇聚实例/规则", "tags": ["Cluster"] } },
        "/api/v1/tokens": {
            "get": { "summary": "列出 API Token", "tags": ["Auth"] },
            "post": { "summary": "签发 Bearer 访问令牌（SuperAdmin / Admin）", "tags": ["Auth"] },
            "delete": { "summary": "吊销指定 Token", "tags": ["Auth"] }
        },
        "/api/v1/events/stream": { "get": { "summary": "SSE 实时事件流，驱动前端桌面通知与状态刷新", "tags": ["Events"] } },
        "/api/v1/storefront/apply": { "post": { "summary": "波波云零登录申请实例（复用 edge-gateway 前缀校验）", "tags": ["Storefront"] } },
        "/api/v1/storefront/retry": { "post": { "summary": "重发申请审批通知", "tags": ["Storefront"] } },
        "/api/v1/storefront/status": { "get": { "summary": "凭 ownerToken 查询交付状态", "tags": ["Storefront"] } },
        "/api/v1/storefront/approve": {
            "get": { "summary": "HMAC 签名审批确认页或 JSON 直审", "tags": ["Storefront"] },
            "post": { "summary": "执行审批并异步创建独立算力实例", "tags": ["Storefront"] }
        },
        "/api/v1/storefront/instances/{id}/sg": { "post": { "summary": "更新交付实例入站安全组白名单", "tags": ["Storefront"] } },
        "/api/v1/storefront/instances/{id}/markdown": { "get": { "summary": "下载统一交付步骤的 .md 配置指南", "tags": ["Storefront"] } },
        "/api/v1/instances": {
            "get": { "summary": "列出算力实例（MicroVM / Kiri）", "tags": ["Instances"] },
            "post": { "summary": "创建并启动算力实例并自动触发端口发现", "tags": ["Instances"] }
        },
        "/api/v1/instances/{name}": {
            "get": { "summary": "查询实例详情与端口映射", "tags": ["Instances"] },
            "patch": { "summary": "更新实例标签或资源配置", "tags": ["Instances"] },
            "delete": { "summary": "销毁实例并释放所有回环与穿透端口", "tags": ["Instances"] }
        },
        "/api/v1/instances/{name}/{action}": { "post": { "summary": "实例生命周期控制 (start/stop/restart/pause/unpause)", "tags": ["Instances"] } },
        "/api/v1/instances/discover-ports": { "post": { "summary": "主动嗅探并自动后台绑定本地回环端口", "tags": ["Ports"] } },
        "/api/v1/instances/{name}/ports": {
            "get": { "summary": "查看实例回环端口列表", "tags": ["Ports"] },
            "post": { "summary": "手动补充自定义端口回环绑定", "tags": ["Ports"] },
            "delete": { "summary": "移除指定端口绑定", "tags": ["Ports"] }
        },
        "/api/v1/instances/{name}/vnc/ws": { "get": { "summary": "WebSocket noVNC RFB 代理", "tags": ["WebSocket"] } },
        "/api/v1/instances/{name}/tty/ws": { "get": { "summary": "WebSocket xterm.js + ZMODEM PTY/SSH/Exec 终端", "tags": ["WebSocket"] } },
        "/api/v1/gateway/rules": {
            "get": { "summary": "列出无垣穿透规则", "tags": ["WuYuan"] },
            "post": { "summary": "新增穿透规则", "tags": ["WuYuan"] },
            "delete": { "summary": "删除穿透规则", "tags": ["WuYuan"] }
        },
        "/api/v1/wuyuan/expose": { "post": { "summary": "一键上线暴露 HTTP/TCP/Unix 端口至无垣子域名", "tags": ["WuYuan"] } },
        "/api/v1/wuyuan/policy": { "post": { "summary": "切换无垣端口策略 public / protected (Tinyauth)", "tags": ["WuYuan"] } },
        "/api/v1/gateway/mode": { "post": { "summary": "初始化前缀并切换直连 2053 (50 Mbps) / CF Tunnel (~35 Mbps)", "tags": ["WuYuan"] } },
        "/api/v1/templates": {
            "get": { "summary": "获取 24 个内置六大隔离盒标准模板", "tags": ["Catalogs"] },
            "put": { "summary": "更新或构建模板", "tags": ["Catalogs"] }
        },
        "/api/v1/hub": {
            "get": { "summary": "查询简体中文社区 OCI Hub 目录", "tags": ["Catalogs"] },
            "post": { "summary": "从社区 OCI Hub 一键部署实例", "tags": ["Catalogs"] }
        },
        "/api/v1/appstore": {
            "get": { "summary": "分页检索全栈中文自托管应用商店（含 1Panel localApps）", "tags": ["Catalogs"] },
            "post": { "summary": "一键部署应用商店项目", "tags": ["Catalogs"] }
        },
        "/api/v1/images": {
            "get": { "summary": "列出本地 OCI 镜像", "tags": ["Images"] },
            "post": { "summary": "拉取或构建 Debian 13 / DWM / WinXP XFCE 镜像", "tags": ["Images"] }
        },
        "/api/v1/snapshots": {
            "get": { "summary": "列出实例快照", "tags": ["Snapshots"] },
            "post": { "summary": "创建 CoW / 容器提交快照", "tags": ["Snapshots"] },
            "delete": { "summary": "删除快照", "tags": ["Snapshots"] }
        },
        "/api/v1/snapshots/{id}/clones": { "post": { "summary": "从快照快速克隆新实例", "tags": ["Snapshots"] } },
        "/api/v1/instances/{name}/snapshots/{snap_id}/rollback": { "post": { "summary": "将实例回滚至指定快照", "tags": ["Snapshots"] } },
        "/api/v1/volumes": { "get": { "summary": "列出存储卷" }, "post": { "summary": "创建存储卷" }, "delete": { "summary": "删除存储卷记录" } },
        "/api/v1/git/repos": { "get": { "summary": "列出私有仓库" }, "post": { "summary": "创建并提交私有仓库" } },
        "/api/v1/git/repos/{name}/actions": { "post": { "summary": "执行私有仓库 Action" } },
        "/api/v1/stacks": { "get": { "summary": "列出原生 Compose Stacks" }, "post": { "summary": "创建或部署原生 Compose Stack" } },
        "/api/v1/stacks/{name}": { "get": { "summary": "读取 Compose Stack YAML 与 .env" }, "put": { "summary": "更新并重新部署 Stack" }, "delete": { "summary": "下线并删除 Stack" } },
        "/api/v1/git/railpack": { "post": { "summary": "Railpack Git 源码一键构建并部署" } },
        "/api/v1/workers": { "get": { "summary": "列出 workerd 边缘函数" }, "post": { "summary": "部署 workerd Worker" }, "delete": { "summary": "删除 Worker" } },
        "/api/v1/databases": { "get": { "summary": "列出受管数据库" }, "post": { "summary": "创建 Postgres/MySQL/Redis" }, "delete": { "summary": "删除数据库" } },
        "/_db/{id}/": { "get": { "summary": "WhoDB 可视化数据库管理代理" } },
        "/_files/{scope}/": { "get": { "summary": "SFTPGo / dufs 双向文件管理代理" } },
        "/api/v1/files/list": { "get": { "summary": "列出指定目录" } },
        "/api/v1/files/read": { "get": { "summary": "读取 UTF-8 文本文件" } },
        "/api/v1/files/write": { "put": { "summary": "写入文本或二进制文件" } },
        "/api/v1/processes": { "get": { "summary": "获取含 390+ 中文白话字典解释与安全级别的实时进程列表" } },
        "/api/v1/processes/{pid}": { "delete": { "summary": "安全护栏下终止进程（默认拦截 critical 核心进程与控制面自身）" } },
        "/api/v1/security/clamav": { "get": { "summary": "查看最近 ClamAV 查杀结果" }, "post": { "summary": "触发 ClamAV 病毒扫描" } },
        "/api/v1/backups": { "get": { "summary": "列出备份记录" }, "post": { "summary": "导出本地归档或推送 S3 / Telegram(ImgBed)" } },
        "/api/v1/webhooks": { "get": { "summary": "列出 Webhook 规则" }, "post": { "summary": "新增签名 Webhook" }, "delete": { "summary": "删除 Webhook" } },
        "/api/v1/notifications": { "get": { "summary": "读取通知与渠道设置" }, "put": { "summary": "保存 ntfy / S3 / Telegram / Resend 等渠道配置" } },
        "/api/v1/agents/runs": { "get": { "summary": "列出 AI Agent 自动化任务记录" }, "post": { "summary": "提交异步 Agent 运行任务" } },
        "/api/v1/tasks/{id}": { "get": { "summary": "查询异步任务执行状态" } }
    });

    json!({
        "openapi": "3.1.0",
        "info": {
            "title": "锡安匣 · CyanBox Control Plane API",
            "version": "0.2.0",
            "description": "自托管双模算力、原生 Compose 编排、无垣单网关与波波云交付控制平面 API。本地无代理回环请求免鉴权直通，公网请求须带 Bearer Token。"
        },
        "servers": [{ "url": "http://127.0.0.1:8090" }],
        "paths": paths
    })
}
