#!/usr/bin/env bash
set -uo pipefail

APPLY=0
DEEP=0
for arg in "$@"; do
  [ "$arg" = "--apply" ] && APPLY=1
  [ "$arg" = "--deep" ] && DEEP=1
done

echo "=================================================================="
echo "  CyanBox 终极全量清理脚本 (Linux/Debian + Android + AI + Docker)"
echo "  模式: $([ $APPLY -eq 1 ] && echo '执行清理' || echo '仅预览') | 深度清理(--deep): $([ $DEEP -eq 1 ] && echo '开启' || echo '关闭')"
echo "=================================================================="
echo "▶ 清理前磁盘状态:"
df -h / | awk 'NR==1 || NR==2 {print "  " $0}'

do_rm() {
  local label="$1"; shift
  local existing=()
  for p in "$@"; do
    [ -e "$p" ] && existing+=("$p")
  done
  [ ${#existing[@]} -eq 0 ] && return 0
  local sz
  sz=$(du -shc "${existing[@]}" 2>/dev/null | tail -n 1 | awk '{print $1}')
  echo "  [清理 $sz] $label"
  if [ "$APPLY" -eq 1 ]; then
    rm -rf "${existing[@]}" 2>/dev/null || true
  fi
}

do_cmd() {
  local label="$1"; shift
  echo "  [执行] $label"
  if [ "$APPLY" -eq 1 ]; then
    "$@" >/dev/null 2>&1 || true
  fi
}

echo -e "\n=== 1. Android / Flutter / Java / Kotlin 缓存 ==="
do_rm "Gradle 全局缓存 (~/.gradle/caches)" "$HOME/.gradle/caches"
do_rm "Gradle 后台日志 (~/.gradle/daemon)" "$HOME/.gradle/daemon"
do_rm "Gradle Wrapper 缓存 (~/.gradle/wrapper/dists)" "$HOME/.gradle/wrapper/dists"
do_rm "Android Build Cache (~/.android/build-cache & cache)" "$HOME/.android/build-cache" "$HOME/.android/cache"
do_rm "Flutter / Dart Pub 缓存 (~/.pub-cache)" "$HOME/.pub-cache"
do_rm "Maven 本地仓库缓存 (~/.m2/repository)" "$HOME/.m2/repository"
command -v flutter >/dev/null 2>&1 && do_cmd "Flutter pub cache gc" flutter pub cache gc
# 若连接了安卓手机，顺手清理手机端 App 缓存
if command -v adb >/dev/null 2>&1 && adb devices 2>/dev/null | grep -qE '\tdevice$'; then
  do_cmd "ADB 清理已连接安卓手机全部 App 缓存" adb shell pm trim-caches 999G
fi

echo -e "\n=== 2. Docker 悬空层与构建缓存（严格保留所有已命名 cyanbox/* 镜像）==="
if command -v docker >/dev/null 2>&1; then
  do_cmd "Docker 全部构建缓存 (docker builder prune -af)" docker builder prune -af
  do_cmd "Docker 悬空无标签镜像 (docker image prune -f)" docker image prune -f
fi
do_rm "临时镜像构建与导出目录 (/tmp/cyanbox-img-build)" /tmp/cyanbox-img-build /tmp/a3s_*.tar

echo -e "\n=== 3. AI 工具 / 浏览器自动化 / IDE 缓存 ==="
# 清理 Claude Code 旧版本二进制（仅保留当前软链指向的活跃版本）
if [ -d "$HOME/.local/share/claude/versions" ] && [ -L "$HOME/.local/bin/claude" ]; then
  ACTIVE_CLAUDE=$(readlink -f "$HOME/.local/bin/claude" 2>/dev/null || true)
  for v in "$HOME/.local/share/claude/versions"/*; do
    [ -e "$v" ] || continue
    [ "$(readlink -f "$v")" = "$ACTIVE_CLAUDE" ] && continue
    do_rm "Claude Code 旧版本 ($(basename "$v"))" "$v"
  done
fi
do_rm "Playwright / Puppeteer 浏览器缓存" "$HOME/.cache/ms-playwright" "$HOME/.cache/puppeteer"
do_rm "Zed / VSCode / JetBrains 缓存" \
  "$HOME/.cache/zed" "$HOME/.cache/JetBrains" \
  "$HOME/.config/Code/Cache" "$HOME/.config/Code/CachedData" "$HOME/.config/Code/CachedExtensionVSIXs"
do_rm "Chrome / Chromium / Brave / Firefox 网页缓存" \
  "$HOME/.cache/google-chrome" "$HOME/.cache/chromium" "$HOME/.cache/BraveSoftware" "$HOME/.cache/mozilla"

echo -e "\n=== 4. 全语言包管理器缓存 (Cargo / Node / Python / Go / Bun) ==="
do_rm "Cargo 注册表压缩包与解压源码" "$HOME/.cargo/registry/cache" "$HOME/.cargo/registry/src" "$HOME/.cargo/git/db"
do_rm "npm / pnpm / yarn / bun / node 缓存" "$HOME/.npm" "$HOME/.cache/pnpm" "$HOME/.cache/yarn" "$HOME/.bun/install/cache" "$HOME/.cache/node"
do_rm "pip / uv / poetry 缓存" "$HOME/.cache/pip" "$HOME/.cache/uv" "$HOME/.cache/pypoetry"
do_rm "Go 构建与模块缓存" "$HOME/.cache/go-build" "$HOME/go/pkg/mod/cache"
command -v npm  >/dev/null 2>&1 && do_cmd "npm cache clean --force" npm cache clean --force
command -v pip3 >/dev/null 2>&1 && do_cmd "pip3 cache purge" pip3 cache purge
command -v uv   >/dev/null 2>&1 && do_cmd "uv cache clean" uv cache clean
command -v go   >/dev/null 2>&1 && do_cmd "go clean -cache" go clean -cache

echo -e "\n=== 5. Debian 系统缓存 / 日志 / 缩略图 / 回收站 ==="
if command -v apt-get >/dev/null 2>&1; then
  do_cmd "sudo apt-get autoremove -y" sudo apt-get autoremove -y
  do_cmd "sudo apt-get clean" sudo apt-get clean
fi
if command -v journalctl >/dev/null 2>&1; then
  do_cmd "压缩 systemd 日志 (保留 3 天 / 上限 100M)" sudo journalctl --vacuum-time=3d --vacuum-size=100M
fi
do_rm "用户缩略图缓存 (~/.cache/thumbnails)" "$HOME/.cache/thumbnails"
do_rm "桌面回收站 (~/.local/share/Trash)" "$HOME/.local/share/Trash/files" "$HOME/.local/share/Trash/info"

if [ "$DEEP" -eq 1 ]; then
  echo -e "\n=== 6. [深度模式] 清理旧项目构建产物与大备份文件（保护 cyanbox/target）==="
  do_rm "旧版 agy 备份文件 (~/.local/bin/agy.agybak / pre_restore)" "$HOME/.local/bin/agy.agybak" "$HOME/.local/bin/agy.pre_restore"*
  while IFS= read -r d; do
    [ -z "$d" ] && continue
    case "$d" in
      "$HOME/Workspace/cyanbox/target"*) continue ;;
    esac
    do_rm "项目构建产物 ($d)" "$d"
  done < <(find "$HOME/Workspace" -maxdepth 4 -type d \( -name "node_modules" -o -name ".dart_tool" -o -name ".gradle" -o -path "*/android/build" -o -path "*/android/app/build" \) 2>/dev/null)
fi

echo -e "\n=== 7. 剩余超大目录提醒（未自动删除，如模型权重等，供您决定）==="
du -sh "$HOME/.cache/huggingface" "$HOME/.ollama" "$HOME/Android" /var/lib/docker 2>/dev/null | sort -hr || true

echo -e "\n=================================================================="
echo "▶ 清理后磁盘状态:"
df -h / | awk 'NR==1 || NR==2 {print "  " $0}'
[ "$APPLY" -eq 0 ] && echo "  💡 立即执行清理: bash scripts/clean_all.sh --apply"
[ "$DEEP" -eq 0 ]  && echo "  💡 如需连同旧项目 node_modules/Android构建产物一并清掉: bash scripts/clean_all.sh --apply --deep"
echo "=================================================================="
