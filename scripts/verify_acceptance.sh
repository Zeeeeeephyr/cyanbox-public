#!/usr/bin/env bash
set -uo pipefail

BASE="${1:-http://127.0.0.1:8090}"
BASE="${BASE%/}"
PW="/home/zephyr/.npm-global/lib/node_modules/@playwright/cli/playwright-cli.js"
PW_SESSION="cyanbox-final-$$"
LOG="/tmp/cyanbox_acceptance.log"
TEST_NET="cyanbox-accept-net-$$"

PASS=0
FAIL=0

cleanup() {
  "$PW" -s="$PW_SESSION" close >/dev/null 2>&1 || true
  docker rm -f cyanbox-accept-realapp >/dev/null 2>&1 || true
  docker network rm "$TEST_NET" >/dev/null 2>&1 || true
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
    printf "❌ FAIL | %s (%s)\n" "$name" "${detail:0:90}"
    printf "[FAIL] %s | %s\n" "$name" "$detail" >> "$LOG"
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
        obj = json.loads(m.group(0))
        print(json.dumps(obj, ensure_ascii=False))
        sys.exit(0)
    except Exception:
        pass
for m in reversed(list(re.finditer(r'"(\{.*?\})"', txt))):
    try:
        obj = json.loads(json.loads(m.group(0)))
        print(json.dumps(obj, ensure_ascii=False))
        sys.exit(0)
    except Exception:
        pass
print("{}")
PY
}

# 1. 同目录绿色伴生二进制与打包脚本验收
A3S_BIN=""
for p in target/release/bin/a3s-box bin/a3s-box; do
  [ -x "$p" ] && A3S_BIN="$p" && break
done
A3S_VER=""
if [ -n "$A3S_BIN" ]; then
  A3S_DIR=$(dirname "$A3S_BIN")
  A3S_VER=$(LD_LIBRARY_PATH="$PWD/$A3S_DIR:${LD_LIBRARY_PATH:-}" "./$A3S_BIN" --version 2>&1 | head -n 1 || true)
fi
record "1.1 同目录 bin/a3s-box 绿色二进制可执行" "$([ -n "$A3S_VER" ] && echo 1 || echo 0)" "${A3S_BIN:-缺失} ${A3S_VER}"
record "1.2 绿色发行包打包脚本 scripts/package_release.sh 就绪" "$([ -f scripts/package_release.sh ] && echo 1 || echo 0)" "scripts/package_release.sh"

# 2. 应用商店配方已清洗 + 真实部署并核对 docker ps Up
FREE_PORT=$(curl -s "$BASE/api/v1/ports/free" | python3 -c 'import sys,json; d=json.load(sys.stdin); print(d.get("port") or (d.get("data") or {}).get("port") or 0)' 2>/dev/null || echo "0")
CLEAN_CHECK=$(python3 -c '
import json
items = json.load(open("data/appstore-zh.json", encoding="utf-8"))
bad_ext = sum(1 for x in items if "1panel-network:\n    external: true" in (x.get("compose") or ""))
bad_dp = sum(1 for x in items if "${DATA_PATH}" in (x.get("compose") or ""))
print(f"{1 if (bad_ext==0 and bad_dp==0 and len(items)>500) else 0}|total={len(items)},bad_ext={bad_ext},bad_data_path={bad_dp}")
' 2>/dev/null || echo "0|check_err")
record "2.1 应用商店配方已去 1Panel 外部网络与空路径依赖" "${CLEAN_CHECK%%|*}" "${CLEAN_CHECK#*|}"

DEPLOY_PAYLOAD=$(cat <<JSON
{
  "name": "cyanbox-accept-realapp",
  "port": ${FREE_PORT:-38991},
  "compose": "services:\n  app:\n    image: traefik/whoami:latest\n    container_name: \${CONTAINER_NAME}\n    ports:\n      - \"\${PANEL_APP_PORT_HTTP}:80\"\n    networks:\n      - 1panel-network\nnetworks:\n  1panel-network:\n    driver: bridge\n"
}
JSON
)
DEPLOY_RESP=$(curl -s -X POST "$BASE/api/v1/appstore" -H "Content-Type: application/json" -d "$DEPLOY_PAYLOAD" || echo "{}")
printf "DEPLOY_RESP: %s\n" "$DEPLOY_RESP" >> "$LOG"
# 轮询等待最多 15 秒确认真实容器启动
CONTAINER_UP=""
for _ in 1 2 3 4 5; do
  sleep 3
  CONTAINER_UP=$(docker ps --format '{{.Names}} {{.Status}}' | grep -E 'cyanbox-accept-realapp|whoami' | grep 'Up' | head -n 1 || true)
  [ -n "$CONTAINER_UP" ] && break
done
record "2.2 应用商店真实拉起容器 (docker ps 实测 Up)" "$([ -n "$CONTAINER_UP" ] && echo 1 || echo 0)" "${CONTAINER_UP:-未发现运行容器 | $DEPLOY_RESP}"

# 3. 网络/网桥管理真实 CRUD 闭环
NET_CREATE=$(curl -s -X POST "$BASE/api/v1/networks" -H "Content-Type: application/json" -d "{\"name\":\"$TEST_NET\",\"driver\":\"bridge\"}" || echo "")
NET_EXISTS=$(docker network ls --format '{{.Name}}' | grep -Fx "$TEST_NET" || true)
curl -s -X DELETE "$BASE/api/v1/networks/$TEST_NET" >/dev/null 2>&1 || true
NET_GONE=$(docker network ls --format '{{.Name}}' | grep -Fx "$TEST_NET" || true)
record "3.1 网络管理接口真实创建并删除 Docker 网桥" "$([ -n "$NET_EXISTS" ] && [ -z "$NET_GONE" ] && echo 1 || echo 0)" "created=${NET_EXISTS:-no}, deleted=$([ -z "$NET_GONE" ] && echo yes || echo no) | $NET_CREATE"

# 4. WhoDB 服务端免登接口实测（校验 302 + Set-Cookie + 跳转目标 + Playwright 不拦截登录页）
DB_ID=$(curl -s "$BASE/api/v1/databases" | python3 -c '
import sys, json
raw = json.load(sys.stdin)
arr = raw if isinstance(raw, list) else (raw.get("items") or raw.get("databases") or raw.get("data") or [])
print(arr[0].get("id") or arr[0].get("name") or "" if arr else "")
' 2>/dev/null || echo "")

if [ -n "$DB_ID" ]; then
  WHODB_HDR=$(curl -s -D - -o /dev/null "$BASE/api/v1/databases/$DB_ID/whodb-login" 2>/dev/null || true)
  printf "WHODB_LOGIN_HDR:\n%s\n" "$WHODB_HDR" >> "$LOG"
  HAS_302=$(printf "%s" "$WHODB_HDR" | grep -iE '^HTTP/.* 30[12]' || true)
  HAS_COOKIE=$(printf "%s" "$WHODB_HDR" | grep -i '^Set-Cookie:' || true)
  HAS_LOC=$(printf "%s" "$WHODB_HDR" | grep -iE '^Location:.*_whodb' || true)
  record "4.1 WhoDB 服务端免登接口返回 302 + 会话 Cookie" "$([ -n "$HAS_302" ] && [ -n "$HAS_COOKIE" ] && [ -n "$HAS_LOC" ] && echo 1 || echo 0)" "db=$DB_ID, 302=$([ -n "$HAS_302" ] && echo Y || echo N), cookie=$([ -n "$HAS_COOKIE" ] && echo Y || echo N)"

  "$PW" -s="$PW_SESSION" open "$BASE/api/v1/databases/$DB_ID/whodb-login" --browser=chromium >> "$LOG" 2>&1 || true
  sleep 2
  R_WHODB=$(pw_eval_json "(() => JSON.stringify({ url: location.href, hasLoginBtn: [...document.querySelectorAll('button')].some(b => /login|登录/i.test(b.textContent||'') && b.offsetParent !== null) }))()")
  WHODB_UI_OK=$(python3 -c 'import sys,json; d=json.loads(sys.argv[1]); print(1 if ("_whodb" in d.get("url","") and not d.get("hasLoginBtn", True)) else 0)' "$R_WHODB" 2>/dev/null || echo "0")
  record "4.2 浏览器直达 WhoDB 数据界面（零登录页）" "$WHODB_UI_OK" "$R_WHODB"
else
  record "4.1 WhoDB 服务端免登接口实测" "0" "当前无已创建数据库实例，请先在数据库页建一个测试库"
fi

# 5. Komodo 原生 UI 按钮、/_komodo/ 反代与三路由实测
KOMODO_PROXY_CODE=$(curl -s -o /dev/null -w "%{http_code}" "$BASE/_komodo/" || echo "000")
record "5.1 /_komodo/ 反向代理路由已挂载 (非 CyanBox 404)" "$([ "$KOMODO_PROXY_CODE" != "404" ] && [ "$KOMODO_PROXY_CODE" != "000" ] && echo 1 || echo 0)" "HTTP $KOMODO_PROXY_CODE"

"$PW" -s="$PW_SESSION" open "$BASE/" --browser=chromium >> "$LOG" 2>&1 || true
sleep 1
R_UI=$(pw_eval_json "(async () => {
  const go = async (t) => {
    const e = [...document.querySelectorAll('button,a,div,span')].find(x => (x.textContent||'').trim() === t && x.offsetParent !== null);
    if (e) e.click();
    await new Promise(r => setTimeout(r, 450));
    return document.body.innerText || '';
  };
  const kTxt = await go('Komodo 编排/构建');
  const komodoBtn = kTxt.includes('打开原生 Komodo UI') || kTxt.includes('原生 Komodo');
  const dbTxt = await go('数据库');
  const hasWhoDbLink = [...document.querySelectorAll('a,button')].some(el => (el.getAttribute('href')||'').includes('whodb-login') || (el.textContent||'').includes('可视化管理'));
  const netTxt = await go('网络管理');
  const hasNetPanel = netTxt.includes('1panel-network') || netTxt.includes('bridge') || netTxt.includes('子网');
  const wyTxt = await go('内网穿透');
  const wyOk = ['API Key','免登','原生无垣'].every(k => wyTxt.includes(k));
  return JSON.stringify({ komodoBtn, hasWhoDbLink, hasNetPanel, wyOk });
})()")

for pair in \
  "komodoBtn:5.2 Komodo 编排页存在「打开原生 Komodo UI」按钮" \
  "hasWhoDbLink:5.3 数据库页绑定免登 WhoDB 入口" \
  "hasNetPanel:5.4 控制台已集成网络/网桥管理界面" \
  "wyOk:5.5 无垣网关字段与原生 UI 按钮正常"; do
  k="${pair%%:*}"; lbl="${pair#*:}"
  ok=$(python3 -c 'import sys,json; print(1 if json.loads(sys.argv[1]).get(sys.argv[2]) else 0)' "$R_UI" "$k" 2>/dev/null || echo "0")
  record "$lbl" "$ok" "$R_UI"
done

# 6. /idc 与 /mobile 路由回归
IDC_CODE=$(curl -s -o /dev/null -w "%{http_code}" "$BASE/idc" || echo "000")
MOB_CODE=$(curl -s -o /dev/null -w "%{http_code}" "$BASE/mobile" || echo "000")
record "6.1 /idc 与 /mobile 独立入口 HTTP 200" "$([ "$IDC_CODE" = "200" ] && [ "$MOB_CODE" = "200" ] && echo 1 || echo 0)" "idc=$IDC_CODE, mobile=$MOB_CODE"

echo "------------------------------------------------------"
echo "终极验收汇总: $PASS / $((PASS + FAIL)) 通过 | 详细日志: $LOG"

SUMMARY_TXT=$(grep -E '^\[(PASS|FAIL)\]' "$LOG" || true)
if command -v xclip >/dev/null 2>&1 && [ -n "${DISPLAY:-}" ]; then
  printf "%s\n" "$SUMMARY_TXT" | xclip -selection clipboard && echo "(已复制到本地剪贴板)"
else
  B64=$(printf "%s\n" "$SUMMARY_TXT" | base64 | tr -d '\n')
  printf '\033]52;c;%s\a' "$B64"
  echo "(已通过 OSC 52 推送至剪贴板，或查看: cat $LOG)"
fi
