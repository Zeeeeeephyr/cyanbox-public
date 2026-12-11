#!/usr/bin/env python3
"""
Strict Anti-Cheating E2E Acceptance Gate (Suites 1-5) for CyanBox.
Fails immediately on host-shell fallback, Empty Folder placeholders,
X11 lock crashes, duplicate auth errors, or WhoDB/WuYuan mock pages.
"""
import base64
import json
import os
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request

BASE = os.environ.get("CYANBOX_URL", "http://127.0.0.1:8090")
HOST_NODENAME = os.uname().nodename


def req(method, path, body=None, headers=None, raw=False):
    url = BASE + path
    hdrs = dict(headers or {})
    data = None
    if body is not None:
        if isinstance(body, (dict, list)):
            data = json.dumps(body).encode()
            hdrs.setdefault("Content-Type", "application/json")
        elif isinstance(body, str):
            data = body.encode()
        else:
            data = body
    r = urllib.request.Request(url, data=data, headers=hdrs, method=method)
    try:
        with urllib.request.urlopen(r, timeout=60) as resp:
            b = resp.read()
            return resp.status, (b if raw else json.loads(b.decode()))
    except urllib.error.HTTPError as e:
        b = e.read()
        try:
            return e.code, json.loads(b.decode())
        except Exception:
            return e.code, b.decode(errors="replace")


def ws_connect(host, port, path):
    s = socket.create_connection((host, port), timeout=10)
    key = base64.b64encode(os.urandom(16)).decode()
    r = (
        f"GET {path} HTTP/1.1\r\n"
        f"Host: {host}:{port}\r\n"
        f"Upgrade: websocket\r\n"
        f"Connection: Upgrade\r\n"
        f"Sec-WebSocket-Key: {key}\r\n"
        f"Sec-WebSocket-Version: 13\r\n\r\n"
    )
    s.sendall(r.encode())
    resp = s.recv(4096)
    assert b"101 Switching Protocols" in resp, f"WS handshake failed: {resp}"
    return s


def ws_recv_frame(s):
    hdr = s.recv(2)
    if len(hdr) < 2:
        return b""
    length = hdr[1] & 0x7F
    if length == 126:
        length = struct.unpack(">H", s.recv(2))[0]
    elif length == 127:
        length = struct.unpack(">Q", s.recv(8))[0]
    data = b""
    while len(data) < length:
        data += s.recv(length - len(data))
    return data


def ws_send_text(s, text):
    payload = text.encode()
    mask = os.urandom(4)
    masked = bytes(b ^ mask[i % 4] for i, b in enumerate(payload))
    if len(payload) < 126:
        hdr = bytes([0x81, 0x80 | len(payload)])
    else:
        hdr = bytes([0x81, 0x80 | 126]) + struct.pack(">H", len(payload))
    s.sendall(hdr + mask + masked)


def suite1_protocol_git_wuyuan_and_resend():
    print("\n=== [Suite 1] Protocol, Git CI/CD, WuYuan Embed & Resend Check ===")
    st, body = req("GET", "/api/v1/system", headers={"X-Forwarded-For": "8.8.8.8"})
    assert st == 200 and body.get("ok"), f"Duplicate auth still blocking proxied requests: {st} {body}"

    has_nvidia = shutil.which("nvidia-smi") is not None and subprocess.run(["nvidia-smi"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0
    if not has_nvidia:
        assert not body["gpu"]["available"] or "A10" not in body["gpu"]["name"], f"Fake GPU detected: {body['gpu']}"

    st, rs = req("GET", "/api/v1/settings/resend")
    assert st == 200 and rs.get("ok"), f"resend setting endpoint failed: {st} {rs}"
    env_resend = os.environ.get("RESEND_API_KEY", "").strip()
    if not env_resend and os.path.isfile(".env"):
        for line in open(".env", encoding="utf-8"):
            if line.strip().startswith("RESEND_API_KEY="):
                env_resend = line.strip().split("=", 1)[1].strip().strip('"').strip("'")
                break
    if env_resend:
        assert rs.get("configured") is True, f"RESEND_API_KEY exists in env/.env but not loaded by server: {rs}"

    st, wy_html = req("GET", "/_wuyuan/", raw=True)
    assert st == 200 and b"Authorization: Bearer" not in wy_html, f"/_wuyuan/ failed or auth blocked: {st}"

    for route in ("/", "/idc", "/mobile", "/vnc.html"):
        st_r, body_r = req("GET", route, raw=True)
        assert st_r == 200 and b"<!doctype html" in body_r[:200].lower(), f"Route {route} failed: {st_r}"

    st, wy_st = req("GET", "/api/v1/wuyuan/status")
    assert st == 200 and wy_st.get("ok"), f"/api/v1/wuyuan/status failed: {st} {wy_st}"

    st, fp = req("GET", "/api/v1/ports/free")
    assert st == 200 and fp.get("ok") and isinstance(fp.get("port"), int), f"/api/v1/ports/free failed: {st} {fp}"

    st, apps_data = req("GET", "/api/v1/appstore?limit=200")
    assert st == 200 and apps_data.get("ok"), f"/api/v1/appstore failed: {st}"
    assert apps_data.get("total", 0) >= 2900, f"Expected total >=2900 appstore items from runtime disk JSON, got {apps_data.get('total')}"
    items = apps_data.get("items") or []
    verified_cnt = sum(1 for a in items if a.get("verified") or a.get("compose") or a.get("composeYaml") or a.get("compose_yaml") or a.get("recipe"))
    assert verified_cnt >= 100, f"Expected verified appstore recipes on page 1, got {verified_cnt}"

    repo_name = f"e2e-proto-{int(time.time())}"
    st, d = req("POST", "/api/v1/git/repos", {
        "name": repo_name,
        "files": [
            {"path": "README.md", "content": f"# {repo_name}\n"},
            {"path": ".github/workflows/ci.yml", "content": "name: ci\non: [push]\njobs:\n  build:\n    runs-on: ubuntu-latest\n    steps:\n      - run: echo CI_BUILD_OK\n"},
        ],
    })
    assert st == 200 and d.get("ok"), f"git create failed: {st} {d}"
    st, act = req("POST", f"/api/v1/git/repos/{repo_name}/actions", {})
    assert st == 200 and act.get("ok"), f"git action failed: {st} {act}"

    st, wy = req("POST", "/api/v1/wuyuan/expose", {
        "instanceId": "e2e", "instanceName": repo_name, "port": 8090, "proto": "http",
        "target": "127.0.0.1:8090", "label": "E2E Proto App", "policy": "public",
    })
    assert st == 200 and wy.get("ok"), f"wuyuan expose failed: {st} {wy}"

    large = "A" * (128 * 1024)
    st, wr = req("PUT", "/api/v1/files/write", {"scope": "host", "path": "/tmp/e2e-large.txt", "content": large})
    assert st == 200 and wr.get("ok"), f"Large upload failed: {st} {wr}"
    st, rd = req("GET", "/api/v1/files/read?scope=host&path=/tmp/e2e-large.txt")
    assert st == 200 and len(rd.get("content", "")) == len(large), "Large download mismatch"

    with urllib.request.urlopen(BASE + "/api/v1/events/stream", timeout=5) as sse:
        line = sse.readline().decode(errors="replace")
        assert len(line) > 0, "SSE stream empty"

    req("DELETE", f"/api/v1/gateway/rules?id={wy['rule']['id']}")
    print("  [PASS] Suite 1")


def suite2_workers_and_pages():
    print("\n=== [Suite 2] Real workerd Workers & Pages Test ===")
    wk_name = f"e2e-wk-{int(time.time())}"
    code = 'export default { async fetch(req, env) { await env.KV_DEFAULT.put("e2e", "kv-pass"); const v = await env.KV_DEFAULT.get("e2e"); return new Response("worker:" + v); } };'
    st, d = req("POST", "/api/v1/workers", {
        "name": wk_name, "route": f"{wk_name}.local/*", "kv": "KV_DEFAULT", "doBind": "DO", "code": code,
    })
    assert st == 200 and d.get("ok") and d["worker"]["status"] == "running", f"worker deploy failed: {st} {d}"
    time.sleep(1)
    r = urllib.request.urlopen(BASE + f"/api/v1/workers/{wk_name}/invoke", timeout=10).read().decode()
    assert r == "worker:kv-pass", f"unexpected worker response: {r}"

    pg_name = f"e2e-pg-{int(time.time())}"
    pg_code = 'export default { fetch() { return new Response("<html><body>CyanBox Static Page OK</body></html>", { headers: { "content-type": "text/html" } }); } };'
    st, d2 = req("POST", "/api/v1/workers", {
        "name": pg_name, "route": f"{pg_name}.local/*", "kv": "KV_PAGES", "doBind": "DO", "code": pg_code,
    })
    assert st == 200 and d2.get("ok") and d2["worker"]["status"] == "running", f"pages deploy failed: {st} {d2}"
    time.sleep(1)
    r2 = urllib.request.urlopen(BASE + f"/api/v1/workers/{pg_name}/invoke", timeout=10).read().decode()
    assert "CyanBox Static Page OK" in r2, f"unexpected page response: {r2}"
    req("DELETE", f"/api/v1/workers?id={d['worker']['id']}")
    req("DELETE", f"/api/v1/workers?id={d2['worker']['id']}")
    print("  [PASS] Suite 2")


def suite3_strict_ssh_files_vnc_snapshot_oci():
    print("\n=== [Suite 3] Strict Guest SSH, Bidirectional Files, VNC Lock, Rollback/Clone & OCI ===")
    templates = ["browser", "dwm", "node", "dev-node", "dev-python", "dev-go"]
    created = []
    ts = int(time.time())
    for tpl in templates:
        name = f"e2e-{tpl}-{ts}"
        st, d = req("POST", "/api/v1/instances", {"name": name, "templateId": tpl, "kind": "container"})
        assert st == 200 and d.get("ok"), f"create {tpl} failed: {st} {d}"
        created.append(name)

    time.sleep(2)
    dwm_name = created[1]
    node_name = created[2]

    s_tty = ws_connect("127.0.0.1", 8090, f"/api/v1/instances/{node_name}/tty/ws")
    ws_send_text(s_tty, "echo GUEST_HOST=$(hostname)\r")
    buf = b""
    s_tty.settimeout(3)
    for _ in range(12):
        try:
            buf += ws_recv_frame(s_tty)
            if b"GUEST_HOST=" in buf and b"\n" in buf.split(b"GUEST_HOST=", 1)[1]:
                break
        except Exception:
            break
    s_tty.close()
    decoded = buf.decode(errors="replace")
    assert "GUEST_HOST=" in decoded, f"TTY did not execute hostname: {decoded}"
    guest_host = decoded.split("GUEST_HOST=", 1)[1].splitlines()[0].strip()
    assert guest_host and guest_host != HOST_NODENAME, f"CHEAT DETECTED: TTY fell back to host shell ({guest_host} == {HOST_NODENAME})"

    marker = f"MARKER_{ts}_{os.getpid()}"
    cname = f"cyanbox-{node_name}"
    subprocess.run(["docker", "exec", cname, "sh", "-c", f"echo {marker} > /tmp/e2e_marker.txt"], check=True)
    st, dir_html = req("GET", f"/_files/inst-{node_name}/tmp/", raw=True)
    assert st == 200 and b"Empty Folder" not in dir_html and b"e2e_marker.txt" in dir_html, f"/_files/inst-{node_name}/tmp/ missing real guest file"
    st, file_bytes = req("GET", f"/_files/inst-{node_name}/tmp/e2e_marker.txt", raw=True)
    assert st == 200 and marker.encode() in file_bytes, f"/_files/inst-{node_name}/tmp/e2e_marker.txt content mismatch: {file_bytes}"

    s_vnc = ws_connect("127.0.0.1", 8090, f"/api/v1/instances/{dwm_name}/vnc/ws")
    rfb = ws_recv_frame(s_vnc)
    assert rfb.startswith(b"RFB "), f"Initial VNC RFB failed: {rfb}"
    s_vnc.close()

    st, dwm_logs = req("GET", f"/api/v1/instances/{dwm_name}/logs")
    assert st == 200 and "Server is already active for display" not in dwm_logs.get("logs", ""), "X11 lock crash detected in logs!"

    dcname = f"cyanbox-{dwm_name}"
    subprocess.run(["docker", "exec", dcname, "sh", "-c", "echo SNAP_OK > /tmp/snap_proof.txt"], check=True)
    st, sn = req("POST", "/api/v1/snapshots", {"instance": dwm_name})
    assert st == 200 and sn.get("ok"), f"snapshot create failed: {st} {sn}"
    snap_id = sn["snapshot"]["id"]
    subprocess.run(["docker", "exec", dcname, "rm", "-f", "/tmp/snap_proof.txt"], check=True)

    st, rb = req("POST", f"/api/v1/instances/{dwm_name}/snapshots/{snap_id}/rollback", {})
    assert st == 200 and rb.get("ok"), f"rollback failed: {st} {rb}"
    out = subprocess.check_output(["docker", "exec", dcname, "cat", "/tmp/snap_proof.txt"]).decode().strip()
    assert out == "SNAP_OK", f"rollback verify failed: {out}"
    time.sleep(2)
    s_vnc_rb = ws_connect("127.0.0.1", 8090, f"/api/v1/instances/{dwm_name}/vnc/ws")
    assert ws_recv_frame(s_vnc_rb).startswith(b"RFB "), "VNC RFB failed after snapshot rollback!"
    s_vnc_rb.close()

    clone_name = f"e2e-clone-{ts}"
    st, cl = req("POST", f"/api/v1/snapshots/{snap_id}/clones", {"name": clone_name})
    assert st == 200 and cl.get("ok"), f"clone failed: {st} {cl}"
    created.append(clone_name)
    time.sleep(2)
    s_vnc_cl = ws_connect("127.0.0.1", 8090, f"/api/v1/instances/{clone_name}/vnc/ws")
    assert ws_recv_frame(s_vnc_cl).startswith(b"RFB "), "VNC RFB failed after snapshot clone!"
    s_vnc_cl.close()

    st, tar_bytes = req("GET", f"/api/v1/instances/{node_name}/export", raw=True)
    assert st == 200 and len(tar_bytes) > 1000, f"OCI export failed: {st}"
    with tempfile.NamedTemporaryFile(suffix=".tar.gz", delete=False) as tf:
        tf.write(tar_bytes)
        tf_path = tf.name
    imp_name = f"e2e-imp-{ts}"
    st, imp = req("POST", "/api/v1/instances/import", {"name": imp_name, "tarPath": tf_path})
    os.unlink(tf_path)
    assert st == 200 and imp.get("ok"), f"OCI import failed: {st} {imp}"
    created.append(imp_name)

    req("POST", "/api/v1/instances/batch", {"names": created, "action": "delete"})
    print("  [PASS] Suite 3")


def suite4_real_whodb_and_autodiscovery():
    print("\n=== [Suite 4] Real WhoDB Binary & DB Auto-Discovery Test ===")
    pgrep = subprocess.run(["pgrep", "-x", "whodb"], stdout=subprocess.DEVNULL)
    assert pgrep.returncode == 0, "Real whodb binary is NOT running!"

    ts = int(time.time())
    st, pg = req("POST", "/api/v1/databases", {"name": f"e2e_pg_{ts}", "engine": "PostgreSQL"})
    assert st == 200 and pg.get("ok")
    inst_name = f"e2e-mongo-{ts}"
    st, inst = req("POST", "/api/v1/instances", {"name": inst_name, "templateId": "node", "kind": "container", "ports": [27017]})
    assert st == 200 and inst.get("ok")

    st, dbs = req("GET", "/api/v1/databases")
    mongo_dbs = [d for d in dbs["databases"] if d["engine"] == "MongoDB" and inst_name in d["id"]]
    assert mongo_dbs, "MongoDB not auto-discovered"
    mdb_id = mongo_dbs[0]["id"]

    st, html = req("GET", f"/_db/{mdb_id}/", raw=True)
    assert st == 200, f"WhoDB /_db/{mdb_id}/ failed: {st}"
    assert b"bin/whodb" not in html and b"Authorization: Bearer" not in html, "Placeholder or auth error returned instead of real WhoDB!"

    req("DELETE", f"/api/v1/instances/{inst_name}")
    req("DELETE", f"/api/v1/databases?id={pg['database']['id']}")
    req("DELETE", f"/api/v1/databases?id={mdb_id}")
    print("  [PASS] Suite 4")


def suite5_cluster_auto_registration():
    print("\n=== [Suite 5] Cluster Auto-Registration Test ===")
    tmpd = tempfile.mkdtemp(prefix="e2e-admin-")
    cb_bin = os.environ.get("CYANBOX_BIN", "./target/debug/cyanbox")
    proc = subprocess.Popen(
        [cb_bin, "--listen", "127.0.0.1:18099", "--data-dir", tmpd, "--hub-url", BASE],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
    )
    try:
        found = False
        for _ in range(30):
            time.sleep(0.5)
            st, d = req("GET", "/api/v1/cluster/nodes")
            if st == 200 and len(d.get("nodes", [])) >= 2:
                found = True
                break
        assert found, "Admin node did not auto-register to SuperAdmin"
    finally:
        proc.terminate()
        proc.wait(timeout=5)
    print("  [PASS] Suite 5")


if __name__ == "__main__":
    suite1_protocol_git_wuyuan_and_resend()
    suite2_workers_and_pages()
    suite3_strict_ssh_files_vnc_snapshot_oci()
    suite4_real_whodb_and_autodiscovery()
    suite5_cluster_auto_registration()
    print("\nALL 5 ANTI-CHEATING E2E SUITES PASSED!")
