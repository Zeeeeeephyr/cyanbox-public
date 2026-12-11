---
name: cyanbox-control
description: Control and automate a local or remote CyanBox (锡安匣 · 波波云) self-hosted control plane. Use when an AI Agent needs to inspect system health, manage MicroVM or Kiri instances, run active port discovery, expose services or toggle public/protected policy via WuYuan, orchestrate Komodo stacks/builds/sync, inspect/terminate processes safely, configure webhooks, or trigger S3/Telegram/local backups.
---

# CyanBox Control

Operate CyanBox over its REST and WebSocket APIs. Direct loopback requests to `http://127.0.0.1:8090` without proxy forwarding headers execute directly with the node's own privileges; requests arriving through a proxy or public domain require `Authorization: Bearer <token>`.

## Workflow

1. **Inspect Control Plane & Role**:
   Query `GET http://127.0.0.1:8090/api/v1/system` first to verify `role` (`SuperAdmin` vs `Admin`), `wuyuan.mode`, `komodo.connected`, and active instance/rule counts.
2. **Fetch OpenAPI Schema When Needed**:
   Read `GET http://127.0.0.1:8090/api/v1/openapi.json` or consult [`references/api-reference.md`](references/api-reference.md) for exact request schemas and routes.
3. **Instance Lifecycle & Active Port Discovery**:
   - Create an instance via `POST /api/v1/instances` with `name`, `templateId` (from the 24 recipes in `GET /api/v1/templates`), and `kind` (`microvm` or `container`).
   - Run or re-run `POST /api/v1/instances/discover-ports` (or `POST /api/v1/instances/{name}/ports` for post-boot custom ports) so all internal ports bind to conflict-free `127.0.0.1:<host_port>` loopbacks.
4. **WuYuan Exposure & Policy Switching**:
   - Expose any discovered loopback port via `POST /api/v1/wuyuan/expose` (`proto`: `http` or `tcp`, `policy`: `public` or `protected`).
   - Switch between `public` and Tinyauth `protected` via `POST /api/v1/wuyuan/policy`, or switch bandwidth mode (`direct2053` 50 Mbps vs `cfTunnel` ~35 Mbps) via `POST /api/v1/gateway/mode`.
5. **Komodo Orchestration & CI/CD**:
   Drive native Komodo Core & Periphery via `/api/v1/komodo/stacks`, `/api/v1/komodo/builds`, `/api/v1/komodo/procedures`, `/api/v1/komodo/actions/{id}/run`, and `/api/v1/komodo/sync`.
6. **Process Governance, Webhooks & Backups**:
   - Inspect processes with plain-Chinese safety labels via `GET /api/v1/processes`; terminate non-critical processes via `DELETE /api/v1/processes/{pid}`.
   - Register signed HTTP Webhooks (`POST /api/v1/webhooks`), update `ntfy`/S3/Telegram settings (`PUT /api/v1/notifications`), and export backups (`POST /api/v1/backups`).

## Completion Check

Confirm every mutated resource by querying its read endpoint (`/api/v1/instances/{name}`, `/api/v1/gateway/rules`, `/api/v1/backups`) or tracking `/api/v1/tasks/{id}` until settled.
