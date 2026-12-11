# 无垣（WuYuan）

## 一、技术框架

无垣在自己的电脑上运行 Go 守护进程，提供 `127.0.0.1:19527` 控制台。Caddy 接收网页请求并转发到本地服务；Tinyauth 管理统一登录；Cloudflare Tunnel 提供不需要公网入站端口的连接。Cloudflare Worker 负责节点登记、域名路由和证书，Durable Object 保存注册信息与证书。公网直连模式使用本机的 2053 端口。

## 二、功能清单

- 把本机网页服务变成可访问的 HTTPS 地址；需要登录的服务通过统一登录保护。
- 需要免登录时，可以用带 API Key 的直通链接，也可以把端口设为公开。直通链接相当于密码，不要公开分享。
- 默认使用 Cloudflare Tunnel。也可以切换 IPv4 或 IPv6 直连，并手动填写公网地址；公网地址仍需要允许外部访问 2053 端口。
- 可以添加 HTTP 网页、SSH/RDP 等 TCP 端口，或 Docker Unix 套接字的隧道规则。 Docker 套接字会得到 `sock-*` 域名：先运行控制台给出的 `cloudflared access tcp` 命令，再设置 `DOCKER_HOST=tcp://127.0.0.1:2375` 并运行 `docker ps`。只应将该地址交给可信的人。
- 本机控制台显示运行状态和日志；内置随机端口体检页面可检查网页、模块、JSON、Cookie、大包、流式数据和 WebSocket。
- Windows 双击启动控制台和托盘，托盘可打开控制台或重新启动；Linux 使用命令行和网页控制台。
- 配置和已暴露规则保存在 Linux `~/.config/commons-domains/state.json` 或 Windows `%APPDATA%\commons-domains\state.json`。文件包含凭据，请妥善保管。

## 三、部署、编译与测试命令

在仓库根目录执行：

```bash
# 安装 Worker 依赖并运行测试
pnpm install
pnpm test

# 将 Cloudflare 和邮件配置放在 ~/Workspace/.secrets/commons-domains.env 后部署
./deploy-edge.sh

# Go 单元测试、构建和跨平台编译
cd packages/commons-go
go test ./...
CGO_ENABLED=0 GOOS=linux GOARCH=amd64 go build -o commons ./cmd/commons
CGO_ENABLED=0 GOOS=windows GOARCH=amd64 go build -ldflags=-H=windowsgui -o commons.exe ./cmd/commons
cd ../..

# 生成 Linux 和 Windows 发布包（Windows 图标使用 go-winres；没有安装时脚本会运行 go run）
./scripts/package-release.sh
unzip -t dist/commons-gateway-linux-amd64.zip
unzip -t dist/commons-gateway-windows-amd64.zip
```

运行与自检：

```bash
# 解压发布包后，在该目录执行
./commons ui
./commons up demo --mode tunnel
./commons expose 3000
./commons policy 3000 public
./commons info
./commons down

# 控制台状态和内置协议服务自动测试
curl http://127.0.0.1:19527/healthz
cd packages/commons-go && go test ./internal/selftest
```

Windows 可双击 `commons.exe`，或在命令行将上面的 `./commons` 换成 `commons.exe`。打开控制台后，在“内置体检服务”旁点击暴露，再打开对应 HTTPS 地址并点击“开始体检”。首次使用需要设置尚未被占用的节点前缀。
