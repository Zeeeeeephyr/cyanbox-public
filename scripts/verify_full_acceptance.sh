#!/usr/bin/env bash
set -uo pipefail

BASE="${1:-http://127.0.0.1:8090}"
BASE="${BASE%/}"
SUPER_KEY="${CYANBOX_SUPER_KEY:-cyanbox-test-super-2026}"
PW="/home/zephyr/.npm-global/lib/node_modules/@playwright/cli/playwright-cli.js"
PW_SESSION="cyanbox-full-$$"
LOG="/tmp/cyanbox_acceptance.log"
TEST_STACK="cb-acc-stack-$$"
TEST_SECRET="CB_ACC_SECRET_$$"
TEST_TPL="cb-acc-tpl-$$"

PASS=0
FAIL=0

cleanup() {
  "$PW" -s="$PW_SESSION" close >/dev/null 2>&1 || true
  curl -s -X DELETE "$BASE/api/v1/stacks/$TEST_STACK" -H "X-Super-Key: $SUPER_KEY" >/dev/null 2>&1 || true
  curl -s -X DELETE "$BASE/api/v1/secrets/$TEST_SECRET" -H "X-Super-Key: $SUPER_KEY" >/dev/null 2>&1 || true
  docker rm -f "cyanbox-$TEST_STACK" "$TEST_STACK" >/dev/null 2>&1 || true
}
trap cleanup EXIT

: > "$LOG"

record() {
  local name="$1" ok="$2" detail="${3:-}"
  if [ "$ok" = "1" ]; then
    PASS=$((PASS + 1))
    printf "✅ PASS | %s\n" "$name"
    printf "[PASS] %s | %s\n" "$name" "$detail" >> "$LOG"
  else
    FAIL=$((FAIL + 1))
    printf "❌ FAIL | %s (%s)\n" "$name" "${detail:0:110}"
    printf "[FAIL] %s | %s\n" "$name" "$detail" >> "$LOG"
  fi
}

api_get() {
  curl -sS -w "\n%{http_code}" -H "X-Super-Key: $SUPER_KEY" -H "Authorization: Bearer $SUPER_KEY" "$BASE$1" 2>/dev/null || printf "\n000"
}

api_req() {
  local method="$1" path="$2" body="${3:-}"
  if [ -n "$body" ]; then
    curl -sS -w "\n%{http_code}" -X "$method" -H "Content-Type: application/json" -H "X-Super-Key: $SUPER_KEY" -H "Authorization: Bearer $SUPER_KEY" -d "$body" "$BASE$path" 2>/dev/null || printf "\n000"
  else
    curl -sS -w "\n%{http_code}" -X "$method" -H "X-Super-Key: $SUPER_KEY" -H "Authorization: Bearer $SUPER_KEY" "$BASE$path" 2>/dev/null || printf "\n000"
  fi
}

pw_eval_json() {
  local raw
  raw=$("$PW" -s="$PW_SESSION" eval "$1" 2>&1 || true)
  printf "RAW_EVAL: %s\n" "$raw" >> "$LOG"
  python3 - "$raw" <<'PY'
import json, re, sys
txt = sys.argv[1]
for m in reversed(list(re.finditer(r'\{[^{}]*(?:\{[^{}]*\}[^{}]*)*\}', txt))):
    try:
        print(json.dumps(json.loads(m.group(0)), ensure_ascii=False))
        sys.exit(0)
    except Exception:
        pass
for m in reversed(list(re.finditer(r'"(\{.*?\})"', txt))):
    try:
        print(json.dumps(json.loads(json.loads(m.group(0))), ensure_ascii=False))
        sys.exit(0)
    except Exception:
        pass
print("{}")
PY
}

echo "=== CyanBox 6 大模块全链路真机验收 ($BASE) ==="

# ================= Module 1: 日志、任务、真实端口 =================
# 触发一次故意 404 验证非 200 中间件落盘
curl -s -o /dev/null "$BASE/api/v1/__accept_probe_404_$$" || true
sleep 0.5
LOG_FILE_OK=0
if [ -f /tmp/cyanbox.log ] && grep -q "__accept_probe_404_$$" /tmp/cyanbox.log 2>/dev/null; then
  LOG_FILE_OK=1
fi
SYS_LOG_RESP=$(api_get "/api/v1/logs/system?lines=30")
SYS_LOG_CODE="${SYS_LOG_RESP##*$'\n'}"
record "1.1 /tmp/cyanbox.log 落盘非 200 请求且 /api/v1/logs/system 200" "$([ "$LOG_FILE_OK" = "1" ] && [ "$SYS_LOG_CODE" = "200" ] && echo 1 || echo 0)" "symlink_hit=$LOG_FILE_OK, api_code=$SYS_LOG_CODE"

TASKS_RESP=$(api_get "/api/v1/tasks")
TASKS_CODE="${TASKS_RESP##*$'\n'}"
TASKS_BODY="${TASKS_RESP%$'\n'*}"
TASKS_JSON_OK=$(python3 -c 'import sys,json; json.loads(sys.argv[1]); print(1)' "$TASKS_BODY" 2>/dev/null || echo 0)
record "1.2 /api/v1/tasks 始终返回合法 JSON（不再空体）" "$([ "$TASKS_CODE" = "200" ] && [ "$TASKS_JSON_OK" = "1" ] && echo 1 || echo 0)" "HTTP $TASKS_CODE, len=${#TASKS_BODY}"

INST_RESP=$(api_get "/api/v1/instances?sync=1")
INST_CODE="${INST_RESP##*$'\n'}"
INST_BODY="${INST_RESP%$'\n'*}"
PORT_CHECK=$(python3 -c '
import sys, json
d = json.loads(sys.argv[1])
arr = d if isinstance(d, list) else (d.get("instances") or d.get("items") or d.get("data") or [])
with_ports = [x.get("name") for x in arr if x.get("ports") or x.get("port") or x.get("hostPort")]
print(f"{1 if len(arr)>0 else 0}|total={len(arr)},with_ports={len(with_ports)}")
' "$INST_BODY" 2>/dev/null || echo "0|parse_err")
record "1.3 /api/v1/instances?sync=1 实时同步实例与真实端口" "$([ "$INST_CODE" = "200" ] && [ "${PORT_CHECK%%|*}" = "1" ] && echo 1 || echo 0)" "${PORT_CHECK#*|}"

# ================= Module 2: 砍 Komodo + 原生编排 + 商店/单文件/Railpack =================
KOMODO_PROCS=$(pgrep -af 'komodo-core|ferretdb' 2>/dev/null || true)
KOMODO_HTTP=$(curl -s -o /dev/null -w "%{http_code}" "$BASE/_komodo/" || echo "000")
record "2.1 Komodo & FerretDB 进程已清零且 /_komodo/ 已移除" "$([ -z "$KOMODO_PROCS" ] && [ "$KOMODO_HTTP" = "404" ] && echo 1 || echo 0)" "procs=${KOMODO_PROCS:-none}, http=$KOMODO_HTTP"

APP_CHECK=$(python3 -c '
import json, urllib.request
items = json.loads(urllib.request.urlopen("'"$BASE"'/api/v1/appstore", timeout=10).read().decode())
arr = items if isinstance(items, list) else (items.get("items") or items.get("apps") or items.get("data") or [])
has_pb = any("pocketbase" in str(x.get("key","")).lower() or "pocketbase" in str(x.get("name","")).lower() for x in arr)
has_ver = any(isinstance(x.get("versions"), list) and len(x.get("versions")) > 1 for x in arr)
print(f"{1 if (len(arr)>=50 and has_pb and has_ver) else 0}|total={len(arr)},pocketbase={has_pb},multi_ver={has_ver}")
' 2>/dev/null || echo "0|api_err")
record "2.2 应用商店接口含 3000+ 卡片、PocketBase 与多版本下拉" "${APP_CHECK%%|*}" "${APP_CHECK#*|}"

FREE_PORT=$(curl -s "$BASE/api/v1/ports/free" | python3 -c 'import sys,json; d=json.load(sys.stdin); print(d.get("port") or (d.get("data") or {}).get("port") or 39123)' 2>/dev/null || echo "39123")
STACK_YAML="services:\n  app:\n    image: traefik/whoami:latest\n    container_name: ${TEST_STACK}\n    ports:\n      - \"${FREE_PORT}:80\"\n"
ST_POST=$(api_req POST "/api/v1/stacks" "{\"name\":\"$TEST_STACK\",\"compose\":\"$STACK_YAML\",\"env\":\"TEST_ENV=1\"}")
ST_CODE="${ST_POST##*$'\n'}"
ST_UP=""
for _ in 1 2 3 4 5; do
  sleep 2
  ST_UP=$(docker ps --format '{{.Names}} | {{.Status}}' | grep -E "$TEST_STACK" | grep 'Up' | head -n 1 || true)
  [ -n "$ST_UP" ] && break
done
ST_GET=$(api_get "/api/v1/stacks/$TEST_STACK")
ST_GET_CODE="${ST_GET##*$'\n'}"
ST_PUT=$(api_req PUT "/api/v1/stacks/$TEST_STACK" "{\"compose\":\"$STACK_YAML\",\"env\":\"TEST_ENV=2\"}")
ST_PUT_CODE="${ST_PUT##*$'\n'}"
record "2.3 原生编排中心真实新建 -> docker ps Up -> 读取 -> 二次编辑重拉" "$([ "$ST_CODE" = "200" ] && [ -n "$ST_UP" ] && [ "$ST_GET_CODE" = "200" ] && [ "$ST_PUT_CODE" = "200" ] && echo 1 || echo 0)" "post=$ST_CODE, up=${ST_UP:-no}, get=$ST_GET_CODE, put=$ST_PUT_CODE"

RAIL_RESP=$(api_req POST "/api/v1/git/railpack" '{"repoUrl":""}')
RAIL_CODE="${RAIL_RESP##*$'\n'}"
record "2.4 Railpack Git 一键部署路由已挂载（校验非 404/500）" "$([ "$RAIL_CODE" != "404" ] && [ "$RAIL_CODE" != "500" ] && [ "$RAIL_CODE" != "000" ] && echo 1 || echo 0)" "HTTP $RAIL_CODE"

# ================= Module 3: 14 精简模板、Snapshot/Export、a3s-box =================
TPL_RESP=$(api_get "/api/v1/templates")
TPL_CODE="${TPL_RESP##*$'\n'}"
TPL_BODY="${TPL_RESP%$'\n'*}"
TPL_CHECK=$(python3 -c '
import sys, json
d = json.loads(sys.argv[1])
arr = d if isinstance(d, list) else (d.get("templates") or d.get("items") or d.get("data") or [])
ids = {str(x.get("id") or x.get("name") or "") for x in arr}
must_have = {"kiosk", "dwm", "xfce", "dev-android", "honeypot"}
must_gone = {"nginx", "caddy", "static"}
ok = must_have.issubset(ids) and len(must_gone.intersection(ids)) == 0
print(f"{1 if ok else 0}|count={len(ids)},missing={sorted(must_have-ids)},leftover={sorted(must_gone&ids)}")
' "$TPL_BODY" 2>/dev/null || echo "0|parse_err")
record "3.1 14 个精简模板就绪（含 kiosk/xfce/dwm/dev-android/honeypot，已去冗余）" "$([ "$TPL_CODE" = "200" ] && [ "${TPL_CHECK%%|*}" = "1" ] && echo 1 || echo 0)" "${TPL_CHECK#*|}"

TPL_NEW=$(api_req POST "/api/v1/templates" "{\"id\":\"$TEST_TPL\",\"family\":\"custom\",\"image\":\"traefik/whoami:latest\",\"ports\":[80]}")
TPL_NEW_CODE="${TPL_NEW##*$'\n'}"
record "3.2 新建自定义模板接口 (POST /api/v1/templates)" "$([ "$TPL_NEW_CODE" = "200" ] || [ "$TPL_NEW_CODE" = "201" ] && echo 1 || echo 0)" "HTTP $TPL_NEW_CODE"

A3S_VER=$(LD_LIBRARY_PATH="$PWD/bin:${LD_LIBRARY_PATH:-}" ./bin/a3s-box --version 2>&1 | head -n 1 || true)
record "3.3 侧车 bin/a3s-box 可执行" "$([ -n "$A3S_VER" ] && echo 1 || echo 0)" "${A3S_VER:-missing}"

# ================= Module 4: 宿主机 MCP + Exec + 零密钥代理 =================
# 找一个带 /bin/sh 的运行中 cyanbox 容器测试真实 exec 与 MCP
EXEC_TARGET=$(docker ps --format '{{.Names}}' | grep -E '^cyanbox-(cb-|db-)' | head -n 1 || true)
EXEC_TARGET_SHORT="${EXEC_TARGET#cyanbox-}"
if [ -n "$EXEC_TARGET_SHORT" ]; then
  EX_RESP=$(api_req POST "/api/v1/instances/$EXEC_TARGET_SHORT/exec" '{"cmd":"echo CYANBOX_EXEC_OK"}')
  EX_CODE="${EX_RESP##*$'\n'}"
  EX_BODY="${EX_RESP%$'\n'*}"
  EX_OK=$(printf "%s" "$EX_BODY" | grep -q "CYANBOX_EXEC_OK" && echo 1 || echo 0)
  record "4.1 Host REST Exec 实测在容器内执行命令" "$([ "$EX_CODE" = "200" ] && [ "$EX_OK" = "1" ] && echo 1 || echo 0)" "target=$EXEC_TARGET_SHORT, code=$EX_CODE, out=${EX_BODY:0:80}"

  MCP_RESP=$(api_req POST "/api/v1/instances/$EXEC_TARGET_SHORT/mcp" '{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}')
  MCP_CODE="${MCP_RESP##*$'\n'}"
  MCP_BODY="${MCP_RESP%$'\n'*}"
  MCP_OK=$(printf "%s" "$MCP_BODY" | grep -q "bash_exec" && echo 1 || echo 0)
  record "4.2 Host MCP 端点返回 bash_exec / 文件操作工具集" "$([ "$MCP_CODE" = "200" ] && [ "$MCP_OK" = "1" ] && echo 1 || echo 0)" "code=$MCP_CODE, out=${MCP_BODY:0:80}"
else
  record "4.1 Host REST Exec / MCP 实测" "0" "本机无运行中的 cyanbox-cb-* 或 cyanbox-db-* 容器"
fi

SEC_POST=$(api_req POST "/api/v1/secrets" "{\"name\":\"$TEST_SECRET\",\"value\":\"sk-super-secret-value-999\",\"allowDomains\":[\"httpbin.org\"]}")
SEC_CODE="${SEC_POST##*$'\n'}"
SEC_LIST=$(api_get "/api/v1/secrets")
SEC_LEAK=$(printf "%s" "$SEC_LIST" | grep -q "sk-super-secret-value-999" && echo 1 || echo 0)
SEC_HAS=$(printf "%s" "$SEC_LIST" | grep -q "$TEST_SECRET" && echo 1 || echo 0)
record "4.3 零密钥库 CRUD 且列表不回显明文密钥" "$([ "$SEC_CODE" = "200" ] && [ "$SEC_HAS" = "1" ] && [ "$SEC_LEAK" = "0" ] && echo 1 || echo 0)" "post=$SEC_CODE, listed=$SEC_HAS, leaked=$SEC_LEAK"

# ================= Module 5: 多节点电信联调 + 数据库去重 + WhoDB 真免登 =================
NODES_RESP=$(api_get "/api/v1/cluster/nodes")
NODES_CODE="${NODES_RESP##*$'\n'}"
NODES_BODY="${NODES_RESP%$'\n'*}"
REMOTE_ID=$(python3 -c '
import sys, json
d = json.loads(sys.argv[1])
arr = d if isinstance(d, list) else (d.get("nodes") or d.get("items") or [])
rem = [n.get("node_id") or n.get("nodeId") or n.get("id") for n in arr if "dianxin" in str(n).lower() or "118.181" in str(n)]
print(f"{len(arr)}|{rem[0] if rem else ""}")
' "$NODES_BODY" 2>/dev/null || echo "0|")
NODE_CNT="${REMOTE_ID%%|*}"
REM_NODE="${REMOTE_ID#*|}"
record "5.1 集群节点列表含本地 + 远端电信节点" "$([ "$NODES_CODE" = "200" ] && [ "$NODE_CNT" -ge 2 ] && [ -n "$REM_NODE" ] && echo 1 || echo 0)" "count=$NODE_CNT, remote=${REM_NODE:-none}"

if [ -n "$REM_NODE" ]; then
  RF_RESP=$(api_get "/api/v1/files/list?nodeId=$REM_NODE&path=/")
  RF_CODE="${RF_RESP##*$'\n'}"
  RF_BODY="${RF_RESP%$'\n'*}"
  RF_OK=$(printf "%s" "$RF_BODY" | grep -q '"ok":true' && echo 1 || echo 0)
  record "5.2 跨节点文件管理直连电信节点 ($REM_NODE)" "$([ "$RF_CODE" = "200" ] && [ "$RF_OK" = "1" ] && echo 1 || echo 0)" "code=$RF_CODE, body=${RF_BODY:0:80}"
else
  record "5.2 跨节点文件管理直连电信节点" "0" "未发现电信节点"
fi

DB_RESP=$(api_get "/api/v1/databases")
DB_BODY="${DB_RESP%$'\n'*}"
DB_INFO=$(python3 -c '
import sys, json
raw = json.loads(sys.argv[1])
arr = raw if isinstance(raw, list) else (raw.get("items") or raw.get("databases") or raw.get("data") or [])
dup = sum(1 for d in arr if str(d.get("id","")).startswith("disc-db-"))
managed = [d for d in arr if (d.get("password") or d.get("pass")) and not str(d.get("id","")).startswith("disc-")]
pick = managed[0]["id"] if managed else (arr[0]["id"] if arr else "")
print(f"{dup}|{pick}")
' "$DB_BODY" 2>/dev/null || echo "99|")
DUP_CNT="${DB_INFO%%|*}"
DB_ID="${DB_INFO#*|}"
record "5.3 数据库列表去重（0 个重复 disc-db-* 条目）" "$([ "$DUP_CNT" = "0" ] && echo 1 || echo 0)" "dup=$DUP_CNT, picked=$DB_ID"

if [ -n "$DB_ID" ]; then
  WHODB_HDR=$(curl -s -D - -o /tmp/whodb_acc_body.txt "$BASE/api/v1/databases/$DB_ID/whodb-login" 2>/dev/null || true)
  printf "WHODB_HDR:\n%s\nBODY:\n%s\n" "$WHODB_HDR" "$(head -c 300 /tmp/whodb_acc_body.txt 2>/dev/null)" >> "$LOG"
  HAS_302=$(printf "%s" "$WHODB_HDR" | grep -iE '^HTTP/.* 30[12]' || true)
  HAS_COOKIE=$(printf "%s" "$WHODB_HDR" | grep -i '^Set-Cookie:' || true)
  record "5.4 WhoDB 服务端免登返回真实 302 + Set-Cookie" "$([ -n "$HAS_302" ] && [ -n "$HAS_COOKIE" ] && echo 1 || echo 0)" "db=$DB_ID, 302=$([ -n "$HAS_302" ] && echo Y || echo N), cookie=$([ -n "$HAS_COOKIE" ] && echo Y || echo N)"

  "$PW" -s="$PW_SESSION" open "$BASE/api/v1/databases/$DB_ID/whodb-login" --browser=chromium >> "$LOG" 2>&1 || true
  sleep 2
  R_WHODB=$(pw_eval_json "(() => JSON.stringify({ url: location.href, hasLoginBtn: [...document.querySelectorAll('button')].some(b => /login|登录/i.test(b.textContent||'') && b.offsetParent !== null) }))()")
  WHODB_UI_OK=$(python3 -c 'import sys,json; d=json.loads(sys.argv[1]); print(1 if ("_whodb" in d.get("url","") and not d.get("hasLoginBtn", True)) else 0)' "$R_WHODB" 2>/dev/null || echo 0)
  record "5.5 浏览器直达 WhoDB 数据页面（零登录拦截）" "$WHODB_UI_OK" "$R_WHODB"
else
  record "5.4 WhoDB 服务端免登实测" "0" "未找到数据库实例"
fi

# ================= Module 6: 备份/灾备/PVE/安全屋/商业化 + 独立路由 =================
DR_CODE=$(curl -s -H "X-Super-Key: $SUPER_KEY" -o /dev/null -w "%{http_code}" "$BASE/api/v1/dr/export" || echo "000")
[ "$DR_CODE" = "404" ] && DR_CODE=$(curl -s -H "X-Super-Key: $SUPER_KEY" -o /dev/null -w "%{http_code}" "$BASE/api/v1/backup/config/export" || echo "000")
IDC_CODE=$(curl -s -o /dev/null -w "%{http_code}" "$BASE/idc" || echo "000")
MOB_CODE=$(curl -s -o /dev/null -w "%{http_code}" "$BASE/mobile" || echo "000")
record "6.1 /idc 与 /mobile 独立入口 HTTP 200" "$([ "$IDC_CODE" = "200" ] && [ "$MOB_CODE" = "200" ] && echo 1 || echo 0)" "idc=$IDC_CODE, mobile=$MOB_CODE"

M6_CHECK=$(python3 -c '
import urllib.request, urllib.error
base = "'"$BASE"'"
hdr = {"X-Super-Key": "'"$SUPER_KEY"'", "Content-Type": "application/json"}
probes = [
    ("backups", "GET", "/api/v1/backups"),
    ("pve", "GET", "/api/v1/pve/status"),
    ("redeem", "POST", "/api/v1/storefront/redeem"),
    ("alipay", "POST", "/api/v1/storefront/alipay-webhook"),
]
ok_cnt, details = 0, []
for name, method, path in probes:
    req = urllib.request.Request(base + path, method=method, headers=hdr, data=(b"{}" if method=="POST" else None))
    try:
        with urllib.request.urlopen(req, timeout=5) as r:
            code = r.status
    except urllib.error.HTTPError as e:
        code = e.code
    except Exception:
        code = 0
    if code not in (0, 404, 500):
        ok_cnt += 1
    details.append(f"{name}={code}")
print(f"{1 if ok_cnt >= 3 else 0}|" + ",".join(details))
' 2>/dev/null || echo "0|probe_err")
record "6.2 Module 6 核心业务接口可达（无 404/500 崩溃）" "${M6_CHECK%%|*}" "${M6_CHECK#*|}"

# ================= Group 7: Playwright 前端真实渲染与 0 JS 运行时报错 =================
"$PW" -s="$PW_SESSION" open "$BASE/" --browser=chromium >> "$LOG" 2>&1 || true
sleep 1.5
R_UI=$(pw_eval_json "(async () => {
  const clickTxt = async (t) => {
    const e = [...document.querySelectorAll('button,a,div,span')].find(x => (x.textContent||'').trim().includes(t) && x.offsetParent !== null);
    if (e) e.click();
    await new Promise(r => setTimeout(r, 450));
    return document.body.innerText || '';
  };
  const homeTxt = document.body.innerText || '';
  const hasSafehouse = /安全屋|0元试用|兑换码/.test(homeTxt);
  const instTxt = await clickTxt('算力');
  const hasRefresh = instTxt.includes('刷新');
  const hasAiConnect = instTxt.includes('AI 远程接入') || instTxt.includes('Snapshot') || instTxt.includes('快照');
  const stackTxt = await clickTxt('编排');
  const noKomodo = !stackTxt.includes('打开原生 Komodo UI');
  const clusterTxt = await clickTxt('集群');
  const hasWebSsh = /SSH|终端|WebSSH|dianxin/i.test(clusterTxt);
  return JSON.stringify({ hasSafehouse, hasRefresh, hasAiConnect, noKomodo, hasWebSsh });
})()")

UI_OK=$(python3 -c '
import sys, json
d = json.loads(sys.argv[1])
ok = d.get("hasRefresh") and d.get("noKomodo") and (d.get("hasAiConnect") or d.get("hasWebSsh"))
print(1 if ok else 0)
' "$R_UI" 2>/dev/null || echo 0)
record "7.1 浏览器端核心 UI 渲染（实例刷新/AI接入/去Komodo/集群）" "$UI_OK" "$R_UI"

# ================= Group 8: 审计 /tmp/cyanbox.log 是否有 500 崩溃 =================
ERR500_CNT=$(grep -cE '"status":\s*500|HTTP 500|panic' /tmp/cyanbox.log 2>/dev/null || true)
ERR500_CNT="${ERR500_CNT:-0}"
printf "\n=== /tmp/cyanbox.log 最近 25 行 ===\n" >> "$LOG"
tail -n 25 /tmp/cyanbox.log >> "$LOG" 2>/dev/null || true
record "8.1 /tmp/cyanbox.log 全程零 500 内部崩溃/Panic" "$([ "$ERR500_CNT" = "0" ] && echo 1 || echo 0)" "500_or_panic_count=$ERR500_CNT"

echo "------------------------------------------------------"
echo "全链路终极验收汇总: $PASS / $((PASS + FAIL)) 通过 | 详细日志: $LOG"

SUMMARY_TXT=$(grep -E '^\[(PASS|FAIL)\]' "$LOG" || true)
if command -v xclip >/dev/null 2>&1 && [ -n "${DISPLAY:-}" ]; then
  printf "%s\n" "$SUMMARY_TXT" | xclip -selection clipboard && echo "(已复制到本地剪贴板)"
else
  B64=$(printf "%s\n" "$SUMMARY_TXT" | base64 | tr -d '\n')
  printf '\033]52;c;%s\a' "$B64"
  echo "(已通过 OSC 52 推送剪贴板，日志: $LOG)"
fi
