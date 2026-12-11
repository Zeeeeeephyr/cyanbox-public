# CyanBox Control Plane API Reference

Base URL (local loopback): `http://127.0.0.1:8090`  
Public / proxied auth: `Authorization: Bearer <token>` (direct `127.0.0.1` / `::1` without `X-Forwarded-*` or `CF-Connecting-IP` headers bypasses Bearer auth).

## System, Cluster & Events
- `GET /api/v1/openapi.json` — OpenAPI 3.1 schema
- `GET /api/v1/system` — Host metrics, `role`, WuYuan mode/bandwidth, Komodo status, supervisor PIDs
- `GET /api/v1/cluster/nodes` — Cluster nodes (`SuperAdmin` sees all aggregated nodes; `Admin` sees local node only)
- `POST /api/v1/cluster/nodes` — Register remote Periphery node (`SuperAdmin` only)
- `POST /api/v1/cluster/heartbeat` — Admin node Ed25519-signed heartbeat (`X-CyanBox-Signature`)
- `GET / POST / DELETE /api/v1/tokens` — Manage Bearer tokens (`SuperAdmin` / `Admin` tenant scoped)
- `GET /api/v1/events/stream` — Server-Sent Events stream (`event: cyanbox`)

## BoboCloud Zero-Login Storefront
- `POST /api/v1/storefront/apply` — `{ planId, prefix, name, contact, purpose, disclaimerAccepted }`
- `POST /api/v1/storefront/retry` — `{ id, ownerToken }`
- `GET /api/v1/storefront/status?id=<id>&token=<ownerToken>` — Lease & credentials status
- `GET / POST /api/v1/storefront/approve?token=<hmac_token>[&format=json]` — Approve & provision instance
- `POST /api/v1/storefront/instances/{id}/sg` — Update inbound security group rules
- `GET /api/v1/storefront/instances/{id}/markdown?token=<ownerToken>` — Download `.md` setup guide

## Instances, Ports & WebSockets
- `GET / POST /api/v1/instances` — List or create (`{ name, templateId, kind, image, ports }`)
- `GET / PATCH / DELETE /api/v1/instances/{name}` — Inspect, resize, or destroy
- `POST /api/v1/instances/{name}/{action}` — `start` | `stop` | `restart` | `pause` | `unpause`
- `POST /api/v1/instances/discover-ports` — Active port discovery & automatic loopback proxy binding
- `GET / POST / DELETE /api/v1/instances/{name}/ports` — Inspect or manually add/remove custom ports
- `WS /api/v1/instances/{name}/vnc/ws` — RFB binary WebSocket proxy for `noVNC`
- `WS /api/v1/instances/{name}/tty/ws` — Interactive PTY/SSH/Docker Exec WebSocket (`xterm.js` + ZMODEM)

## WuYuan Gateway (`127.0.0.1:19527`)
- `GET / POST / DELETE /api/v1/gateway/rules` — Manage gateway exposure rules
- `POST /api/v1/wuyuan/expose` — `{ instanceId, port, proto, target, label, policy }`
- `POST /api/v1/wuyuan/policy` — `{ id, port, policy: "public" | "protected" }`
- `POST /api/v1/gateway/mode` — `{ mode: "direct2053" | "cfTunnel", prefix }`

## Catalogs, Images & Snapshots
- `GET / PUT /api/v1/templates` — 24 Debian 13 Box templates (`dwm`, `xfce`, `dev-android`, `monitor`, etc.)
- `GET / POST /api/v1/hub` — Plain-Chinese OCI Hub (`oci-hub-zh.json`)
- `GET / POST /api/v1/appstore` — Paginated App Store (`?q=&cat=&limit=60&offset=0`)
- `GET / POST /api/v1/images` — Local OCI images list/pull
- `GET / POST / DELETE /api/v1/snapshots` & `POST /api/v1/snapshots/{id}/clones` — Snapshot & clone

## Komodo Native Orchestration & CI/CD
- `GET / POST /api/v1/komodo/stacks` — List, create, or deploy Compose stacks
- `GET / POST /api/v1/komodo/builds` — List, create, or trigger image builds
- `GET / POST /api/v1/komodo/procedures` — Multi-stage procedures
- `POST /api/v1/komodo/actions/{id}/run` — Run Komodo TypeScript Action or `nektos/act` (`id = "act"`)
- `POST /api/v1/komodo/sync` — `{ name, toml }` declarative Resource Sync

## Workers, Databases & Reverse Proxies
- `GET / POST / DELETE /api/v1/workers` — `workerd` workers
- `GET / POST / DELETE /api/v1/databases` — PostgreSQL / MySQL / Redis instances
- `ANY /_db/{id}/` — WhoDB visual admin proxy
- `ANY /_files/{scope}/` & `POST /_files/{scope}/api/upload?name=...` — SFTPGo / `dufs` proxy & upload

## Processes, Security, Backups & Automation
- `GET /api/v1/processes` & `DELETE /api/v1/processes/{pid}` — Process dict & guarded kill (`?force=true` for SuperAdmin)
- `GET / POST /api/v1/security/clamav` — ClamAV malware scan
- `GET / POST /api/v1/backups` & `GET /api/v1/backups/{id}/download` — Local `.tar.gz`, S3, Telegram (`CloudFlare-ImgBed`)
- `GET / POST / DELETE /api/v1/webhooks` — HMAC-SHA256 signed event webhooks
- `GET / PUT /api/v1/notifications` — `ntfy`, S3, Telegram, Resend, and alert thresholds
- `GET / POST /api/v1/agents/runs` & `GET /api/v1/tasks/{id}` — Async Agent run tracking
