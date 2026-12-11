#!/usr/bin/env bash
set -uo pipefail
LOG="/tmp/cyanbox_unknowns_probe.txt"
: > "$LOG"

echo "==================== 1. A3S-BOX MICROVM 深度实测 ====================" | tee -a "$LOG"
ls -la /dev/kvm 2>&1 | tee -a "$LOG" || true
id | tee -a "$LOG"
ls -la bin/ 2>&1 | tee -a "$LOG"
export LD_LIBRARY_PATH="$PWD/bin:$PWD/target/release/bin:${LD_LIBRARY_PATH:-}"
echo "--- ldd bin/a3s-box ---" | tee -a "$LOG"
ldd ./bin/a3s-box 2>&1 | grep -iE 'not found|krun|error' | tee -a "$LOG" || echo "ldd OK" | tee -a "$LOG"
echo "--- a3s-box --version & images & ps ---" | tee -a "$LOG"
./bin/a3s-box --version 2>&1 | tee -a "$LOG" || true
./bin/a3s-box images 2>&1 | tee -a "$LOG" || true
./bin/a3s-box ps -a 2>&1 | tee -a "$LOG" || true
echo "--- a3s-box load --help ---" | tee -a "$LOG"
./bin/a3s-box load --help 2>&1 | head -n 20 | tee -a "$LOG" || true

echo "--- 实测 docker save cyanbox/minbase:13 -> a3s-box load -> a3s-box run ---" | tee -a "$LOG"
docker save cyanbox/minbase:13 -o /tmp/a3s_probe_minbase.tar 2>&1 | tee -a "$LOG" || true
./bin/a3s-box load -i /tmp/a3s_probe_minbase.tar 2>&1 | tail -n 15 | tee -a "$LOG" || true
rm -f /tmp/a3s_probe_minbase.tar
./bin/a3s-box run --rm cyanbox/minbase:13 echo "A3S_MICROVM_BOOT_OK" 2>&1 | tail -n 15 | tee -a "$LOG" || true

echo -e "\n==================== 2. 查 ntfy 为何忽略 start_cmd ====================" | tee -a "$LOG"
grep -rnE 'start_cmd|deploy_native_binary_task|启动进程' src/routes.rs cyanbox/js/08-apps-dev.js 2>/dev/null | head -n 18 | tee -a "$LOG" || true

echo -e "\n==================== 3. 查 Railpack 为何仍报 os error 2 ====================" | tee -a "$LOG"
grep -rn -C 4 'railpack' src/routes.rs 2>/dev/null | head -n 25 | tee -a "$LOG" || true

echo -e "\n==================== 4. 查 PVE 重复 TEST(0) 与真实返回 ====================" | tee -a "$LOG"
curl -sS -H "X-Super-Key: cyanbox-test-super-2026" "http://127.0.0.1:8090/api/v1/pve/cluster-instances" | head -c 500 | tee -a "$LOG"
echo "" | tee -a "$LOG"

echo -e "\n==================== 5. 查 Soft-Serve 公钥配置与鉴权逻辑 ====================" | tee -a "$LOG"
grep -rn -C 3 'ssh-keys\|add_ssh_key\|soft_serve\|authorized' src/gitci.rs src/routes.rs 2>/dev/null | head -n 25 | tee -a "$LOG" || true

echo -e "\n==================== 6. 查 WhoDB 最新 GraphQL 报错 ====================" | tee -a "$LOG"
grep -i 'whodb_graphql' /tmp/cyanbox.log 2>/dev/null | tail -n 6 | tee -a "$LOG" || true

if command -v xclip >/dev/null 2>&1 && [ -n "${DISPLAY:-}" ]; then
  xclip -selection clipboard < "$LOG" && echo -e "\n(已复制到本地剪贴板，日志: $LOG)"
else
  B64=$(base64 < "$LOG" | tr -d '\n')
  printf '\033]52;c;%s\a' "$B64"
  echo -e "\n(已通过 OSC 52 推送剪贴板，日志: $LOG)"
fi
