#!/usr/bin/env python3
"""End-to-end verification across CyanBox's 2 testing seams."""

import base64
import hashlib
import json
import os
import pathlib
import shutil
import socket
import struct
import subprocess
import tempfile
import time
import urllib.error
import urllib.request
import uuid

ROOT = pathlib.Path(__file__).resolve().parent.parent
BIN = ROOT / "target" / "release" / "cyanbox"


def free_port() -> int:
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def http_req(url: str, method: str = "GET", body=None, headers=None):
    hdrs = headers or {}
    data = None
    if body is not None:
        if isinstance(body, (dict, list)):
            data = json.dumps(body).encode()
            hdrs.setdefault("Content-Type", "application/json")
        elif isinstance(body, bytes):
            data = body
        else:
            data = str(body).encode()
    req = urllib.request.Request(url, data=data, method=method, headers=hdrs)
    try:
        with urllib.request.urlopen(req, timeout=15) as r:
            return r.status, dict(r.headers), r.read()
    except urllib.error.HTTPError as e:
        return e.code, dict(e.headers), e.read()


def assert_true(cond: bool, msg: str):
    if not cond:
        raise AssertionError(msg)


def verify_catalog_seam():
    print("[Seam 2] 验证 data/*.json 静态目录产物...")
    hub = json.loads((ROOT / "data" / "oci-hub-zh.json").read_text())
    appstore = json.loads((ROOT / "data" / "appstore-zh.json").read_text())
    pdict = json.loads((ROOT / "data" / "process-dict.json").read_text())
    assert_true(len(hub) >= 15, f"oci-hub-zh.json 条目过少: {len(hub)}")
    assert_true(len(appstore) >= 1000, f"appstore-zh.json 条目过少: {len(appstore)}")
    assert_true(len(pdict) >= 300, f"process-dict.json 必须 >= 300 条，当前 {len(pdict)}")
    print(f"  OK: oci-hub={len(hub)}, appstore={len(appstore)}, process-dict={len(pdict)}")


def verify_control_plane_seam():
    print("[Seam 1] 验证控制面编译期密钥校验与双节点运行时契约...")
    assert_true(BIN.is_file(), f"未找到 release 二进制: {BIN}")

    # 1. Wrong SuperAdmin key MUST fail startup
    bad = subprocess.run(
        [str(BIN), "--super-admin", "wrong-key-999"],
        capture_output=True,
        text=True,
        timeout=10,
    )
    assert_true(bad.returncode != 0, "错误 SuperAdmin 密钥必须拒绝启动")
    print("  OK: 错误 --super-admin 密钥已拒绝启动")

    with tempfile.TemporaryDirectory() as tmp:
        suffix = uuid.uuid4().hex[:8]
        instance_name = f"e2e-{suffix}"
        storefront_prefix = f"test{suffix}"
        hub_dir = pathlib.Path(tmp) / "hub"
        node_dir = pathlib.Path(tmp) / "node"
        hub_dir.mkdir()
        node_dir.mkdir()

        # Copy/symlink companion binaries if present on host
        host_bin = pathlib.Path.home() / ".local" / "share" / "cyanbox" / "bin"
        if host_bin.is_dir():
            for d in (hub_dir, node_dir):
                (d / "bin").mkdir(exist_ok=True)
                for exe in host_bin.iterdir():
                    if exe.is_file():
                        dst = d / "bin" / exe.name
                        if not dst.exists():
                            if exe.name == "commons":
                                shutil.copy2(exe, dst)
                            else:
                                os.symlink(exe, dst)

        hub_port = free_port()
        node_port = free_port()

        hub_env = os.environ.copy()
        hub_env["CYANBOX_PORT_OFFSET"] = "400"
        hub_proc = subprocess.Popen(
            [
                str(BIN),
                "--listen", f"127.0.0.1:{hub_port}",
                "--data-dir", str(hub_dir),
                "--super-admin", "cyanbox-test-super-2026",
                "--hub-url", f"http://127.0.0.1:{hub_port}",
                "--hub-prefix", f"verify-{suffix}",
            ],
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            env=hub_env,
        )
        node_env = os.environ.copy()
        node_env["CYANBOX_PORT_OFFSET"] = "600"
        node_proc = subprocess.Popen(
            [
                str(BIN),
                "--listen", f"127.0.0.1:{node_port}",
                "--data-dir", str(node_dir),
                "--hub-url", f"http://127.0.0.1:{hub_port}",
            ],
            env=node_env,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
        )

        try:
            hub_base = f"http://127.0.0.1:{hub_port}"
            node_base = f"http://127.0.0.1:{node_port}"

            # Wait ready
            for _ in range(40):
                try:
                    c, _, _ = http_req(f"{hub_base}/api/v1/system")
                    c2, _, _ = http_req(f"{node_base}/api/v1/system")
                    if c == 200 and c2 == 200:
                        break
                except Exception:
                    pass
                time.sleep(0.3)

            # Verify embedded frontend & media
            c, _, html = http_req(f"{hub_base}/")
            assert_true(c == 200 and b"CyanBox" in html, "首页 index.html 嵌入加载失败")
            c, _, _ = http_req(f"{hub_base}/logo.png")
            assert_true(c == 200, "logo.png 嵌入加载失败")

            # Verify roles & OpenAPI
            _, _, sys_hub = http_req(f"{hub_base}/api/v1/system")
            _, _, sys_node = http_req(f"{node_base}/api/v1/system")
            assert_true(json.loads(sys_hub)["role"] == "SuperAdmin", "主控应为 SuperAdmin")
            assert_true(json.loads(sys_node)["role"] == "Admin", "默认节点应为 Admin")
            c, _, oapi = http_req(f"{hub_base}/api/v1/openapi.json")
            assert_true(c == 200 and "/api/v1/system" in oapi.decode(), "OpenAPI 校验失败")
            print("  OK: 双节点角色隔离与 OpenAPI / 静态资源嵌入就绪")

            # Verify auth boundary (proxied requires Bearer)
            c, _, _ = http_req(f"{hub_base}/api/v1/system", headers={"X-Forwarded-For": "8.8.8.8"})
            assert_true(c == 401, f"带 X-Forwarded-For 无 Token 应返回 401，实际 {c}")

            c, _, tok_raw = http_req(f"{hub_base}/api/v1/tokens", method="POST", body={"label": "ci-admin", "role": "Admin", "tenant_id": "t1"})
            assert_true(c == 200, "签发 Admin Token 失败")
            admin_tok = json.loads(tok_raw)["token"]
            c, _, _ = http_req(f"{hub_base}/api/v1/system", headers={"X-Forwarded-For": "8.8.8.8", "Authorization": f"Bearer {admin_tok}"})
            assert_true(c == 200, "有效 Bearer Token 应放行")
            c, _, _ = http_req(
                f"{hub_base}/api/v1/cluster/nodes",
                method="POST",
                body={"name": "unauth", "address": "http://127.0.0.1:8120"},
                headers={"X-Forwarded-For": "8.8.8.8", "Authorization": f"Bearer {admin_tok}"},
            )
            assert_true(c == 403, f"Admin Token 接入节点应被拦截 (403)，实际 {c}")
            print("  OK: 回环直通 vs 公网代理 Bearer 鉴权及 RBAC 拦截通过")

            # Wait briefly for Admin node background Ed25519 heartbeat -> Hub aggregation
            found_node = False
            for _ in range(25):
                _, _, cn_raw = http_req(f"{hub_base}/api/v1/cluster/nodes")
                cn = json.loads(cn_raw)
                if any(n.get("role") == "Admin" for n in cn.get("nodes", [])):
                    found_node = True
                    break
                time.sleep(1.0)
            assert_true(found_node, "SuperAdmin 主控未收到默认 Admin 节点的 Ed25519 心跳汇聚")
            _, _, node_cn_raw = http_req(f"{node_base}/api/v1/cluster/nodes")
            assert_true(json.loads(node_cn_raw).get("scope") == "local", "普通节点不可见全局集群")
            print("  OK: 默认 Admin 节点自动 Ed25519 心跳汇聚至 SuperAdmin 主控通过")

            # Storefront edge-gateway flow (apply -> approve -> status -> sg -> markdown)
            c, _, bad_sf = http_req(f"{hub_base}/api/v1/storefront/apply", method="POST", body={"planId": "p-lite", "prefix": "admin", "name": "test", "contact": "a@b.c", "purpose": "test"})
            assert_true(c == 400, "保留词 prefix=admin 应被拒绝")
            c, _, sf_raw = http_req(
                f"{hub_base}/api/v1/storefront/apply",
                method="POST",
                body={"planId": "p-lite", "prefix": storefront_prefix, "name": "研发测试", "contact": "wx:test", "purpose": "API 联调", "disclaimerAccepted": True},
            )
            sf = json.loads(sf_raw)
            assert_true(c == 200 and sf.get("ok"), f"Storefront apply 失败: {sf}")
            c, _, ap_raw = http_req(f"{hub_base}{sf['approvalPath']}&format=json")
            ap = json.loads(ap_raw)
            assert_true(c == 200 and ap["instance"]["status"] == "ACTIVE", f"Storefront approve 失败: {ap}")
            c, _, md_raw = http_req(f"{hub_base}/api/v1/storefront/instances/{sf['id']}/markdown?token={sf['ownerToken']}")
            assert_true(c == 200 and b"https://" in md_raw, "Storefront .md 指南生成失败")
            print("  OK: 波波云 Storefront 零登录申请 -> HMAC 审批 -> 交付与 .md 下载通过")

            # Templates, AppStore, Active Port Discovery, WuYuan expose & policy
            _, _, tpl_raw = http_req(f"{hub_base}/api/v1/templates")
            assert_true(len(json.loads(tpl_raw)["templates"]) == 24, "模板数量必须为 24")
            _, _, app_raw = http_req(f"{hub_base}/api/v1/appstore?q=wiki&limit=10")
            assert_true(json.loads(app_raw)["total"] >= 1, "应用商店搜索失败")

            c, _, inst_raw = http_req(f"{hub_base}/api/v1/instances", method="POST", body={"name": instance_name, "templateId": "custom", "image": "caddy:alpine", "ports": [80], "kind": "container"})
            assert_true(c == 200 and json.loads(inst_raw)["ok"], "创建实例失败")
            c, _, dp_raw = http_req(f"{hub_base}/api/v1/instances/discover-ports", method="POST", body={"name": instance_name, "templatePorts": [80, 9091]})
            dp = json.loads(dp_raw)
            assert_true(c == 200 and len(dp["ports"]) >= 2, f"主动端口发现失败: {dp}")
            c, _, mp_raw = http_req(f"{hub_base}/api/v1/instances/{instance_name}/ports", method="POST", body={"port": 9900, "proto": "http", "label": "自定义"})
            assert_true(c == 200 and json.loads(mp_raw)["ok"], "手动添加端口失败")

            active_port = next(p["host_port"] for p in dp["ports"] if p["container_port"] == 80)
            c, _, wy_raw = http_req(f"{hub_base}/api/v1/wuyuan/expose", method="POST", body={"instanceId": json.loads(inst_raw)["instance"]["id"], "port": active_port, "target": f"127.0.0.1:{active_port}", "proto": "http", "label": "E2E", "policy": "public"})
            wy = json.loads(wy_raw)
            assert_true(c == 200 and wy.get("ok"), f"无垣上线失败 (HTTP {c}): {wy}")
            c, _, pol_raw = http_req(f"{hub_base}/api/v1/wuyuan/policy", method="POST", body={"id": wy["rule"]["id"], "port": 9900, "policy": "protected"})
            assert_true(c == 200 and "commons policy" in json.loads(pol_raw)["cli"], "无垣策略切换失败")
            print("  OK: 24 模板、主动端口发现、手动端口及 WuYuan 上线/策略切换通过")

            # File upload, /_db proxy, process guardrail, backup archive
            c, _, up_raw = http_req(f"{hub_base}/_files/inst-{instance_name}/api/upload?name=hello.txt", method="POST", body=b"hello-cyanbox")
            assert_true(c == 200 and json.loads(up_raw)["ok"], "/_files/ upload 失败")
            c, _, db_html = http_req(f"{hub_base}/_db/db1/")
            assert_true(c == 200, "/_db/ 代理失败")

            c, _, proc_raw = http_req(f"{hub_base}/api/v1/processes")
            assert_true(c == 200 and json.loads(proc_raw)["dictCount"] >= 300, "进程字典校验失败")
            c, _, _ = http_req(f"{hub_base}/api/v1/processes/1", method="DELETE")
            assert_true(c == 403, "PID 1 critical 进程强杀必须被拦截")

            c, _, bak_raw = http_req(f"{hub_base}/api/v1/backups", method="POST", body={"kind": "full", "target": "local"})
            bak = json.loads(bak_raw)
            assert_true(c == 200 and bak["ok"], "本地备份创建失败")
            c, _, gz = http_req(f"{hub_base}/api/v1/backups/{bak['id']}/download")
            assert_true(c == 200 and len(gz) > 50, "备份下载失败")
            print("  OK: /_files 上传、/_db 代理、进程安全护栏与本地备份归档通过")

            # Verify SSE /api/v1/events/stream
            req_sse = urllib.request.Request(f"{hub_base}/api/v1/events/stream")
            with urllib.request.urlopen(req_sse, timeout=10) as sse_resp:
                assert_true(sse_resp.status == 200, "SSE /api/v1/events/stream 状态码非 200")
                sse_lines = []
                for _ in range(10):
                    line = sse_resp.readline().decode("utf-8", errors="ignore")
                    if not line:
                        break
                    sse_lines.append(line)
                    if line.startswith("data:"):
                        break
                sse_text = "".join(sse_lines)
                assert_true("data:" in sse_text, f"SSE 未收到事件帧: {sse_text!r}")
            print("  OK: SSE /api/v1/events/stream 实时事件流通过")

            # Verify WebSocket WS /api/v1/instances/e2e-web/tty/ws handshake & PTY echo
            ws_key = base64.b64encode(os.urandom(16)).decode()
            ws_sock = socket.create_connection(("127.0.0.1", hub_port), timeout=10)
            try:
                handshake = (
                    f"GET /api/v1/instances/{instance_name}/tty/ws HTTP/1.1\r\n"
                    f"Host: 127.0.0.1:{hub_port}\r\n"
                    f"Upgrade: websocket\r\n"
                    f"Connection: Upgrade\r\n"
                    f"Sec-WebSocket-Key: {ws_key}\r\n"
                    f"Sec-WebSocket-Version: 13\r\n\r\n"
                ).encode()
                ws_sock.sendall(handshake)
                resp_hdr = b""
                while b"\r\n\r\n" not in resp_hdr:
                    chunk = ws_sock.recv(4096)
                    if not chunk:
                        break
                    resp_hdr += chunk
                assert_true(b"101 Switching Protocols" in resp_hdr, f"WebSocket 握手失败: {resp_hdr!r}")
                expected_accept = base64.b64encode(
                    hashlib.sha1((ws_key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode()).digest()
                ).decode()
                assert_true(expected_accept.encode() in resp_hdr, "Sec-WebSocket-Accept 不匹配")

                # Send masked binary frame: echo WS_TTY_OK\n
                payload = b"echo WS_TTY_OK\n"
                mask = os.urandom(4)
                masked = bytes(b ^ mask[i % 4] for i, b in enumerate(payload))
                frame = bytes([0x82, 0x80 | len(payload)]) + mask + masked
                ws_sock.sendall(frame)

                ws_buf = b""
                deadline = time.time() + 5.0
                while time.time() < deadline and b"WS_TTY_OK" not in ws_buf:
                    try:
                        chunk = ws_sock.recv(4096)
                        if not chunk:
                            break
                        ws_buf += chunk
                    except socket.timeout:
                        break
                assert_true(b"WS_TTY_OK" in ws_buf, f"WebSocket TTY 未回显命令结果: {ws_buf!r}")
            finally:
                ws_sock.close()
            print("  OK: WebSocket /api/v1/instances/e2e-web/tty/ws PTY 握手与交互通过")

            # Verify embedded Komodo Core integration readiness & API routes
            ko_connected = False
            for _ in range(30):
                c, _, h_raw = http_req(f"{hub_base}/api/v1/system")
                if c == 200:
                    h = json.loads(h_raw)
                    if h.get("komodo", {}).get("connected"):
                        ko_connected = True
                        break
                time.sleep(1.0)
            _, _, h_raw = http_req(f"{hub_base}/api/v1/system")
            health_obj = json.loads(h_raw)
            print(f"  INFO: /api/v1/system komodo={health_obj.get('komodo')}, supervisor={health_obj.get('supervisor')}")
            assert_true(ko_connected, f"内建真 Komodo Core 未连接就绪: {health_obj}")

            c, _, stacks_raw = http_req(f"{hub_base}/api/v1/komodo/stacks")
            assert_true(c == 200 and json.loads(stacks_raw).get("ok"), f"Komodo stacks 查询失败: {stacks_raw}")
            c, _, builds_raw = http_req(f"{hub_base}/api/v1/komodo/builds")
            assert_true(c == 200 and json.loads(builds_raw).get("ok"), f"Komodo builds 查询失败: {builds_raw}")
            c, _, procs_raw = http_req(f"{hub_base}/api/v1/komodo/procedures")
            assert_true(c == 200 and json.loads(procs_raw).get("ok"), f"Komodo procedures 查询失败: {procs_raw}")
            print("  OK: 内建真 Komodo Core + Periphery + FerretDB 联调接口通过")

            # Cleanup test instance
            http_req(f"{hub_base}/api/v1/instances/{instance_name}", method="DELETE")
        finally:
            for name in (instance_name, f"sf-{storefront_prefix}"):
                subprocess.run(["docker", "rm", "-f", f"cyanbox-{name}"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=False)
            hub_proc.terminate()
            node_proc.terminate()
            hub_proc.wait(timeout=5)
            node_proc.wait(timeout=5)


if __name__ == "__main__":
    verify_catalog_seam()
    verify_control_plane_seam()
    print("\n[ALL E2E VERIFICATIONS PASSED]")
