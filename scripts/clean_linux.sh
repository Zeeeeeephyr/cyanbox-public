#!/usr/bin/env bash
set -uo pipefail

APPLY=0
[ "${1:-}" = "--apply" ] && APPLY=1

echo "============================================================"
echo "  CyanBox Linux/Debian 开发者安全清理脚本  (模式: $([ $APPLY -eq 1 ] && echo '执行清理' || echo '仅预览 --apply 执行'))"
echo "============================================================"
df -h / | awk 'NR==1 || NR==2 {print "  " $0}'

run_cmd() {
  local desc="$1"; shift
  echo -e "\n▶ $desc"
  if [ "$APPLY" -eq 1 ]; then
    "$@" 2>&1 | tail -n 8 || true
  else
    echo "  [预览] 将执行: $*"
  fi
}

echo -e "\n--- 1. 当前大户体检 ---"
docker system df 2>/dev/null || true
echo -e "\n各开发缓存占用:"
du -sh \
  "$HOME/.cargo/registry" "$HOME/.cargo/git" \
  "$HOME/.npm" "$HOME/.cache/pip" "$HOME/.cache/uv" \
  "$HOME/.cache/pnpm" "$HOME/.cache/yarn" \
  "$HOME/go/pkg/mod/cache" \
  "/tmp/cyanbox-img-build" \
  /var/cache/apt/archives \
  /var/log/journal 2>/dev/null | sort -hr || true

echo -e "\n--- 2. 开始安全清理（绝不删已打标签的 cyanbox/* 镜像和运行中容器）---"
# Docker 仅清悬空层(<none>)和构建缓存，保留所有已命名镜像与卷
run_cmd "清理 Docker 构建缓存 (docker builder prune -f)" docker builder prune -f
run_cmd "清理 Docker 悬空无标签镜像 (docker image prune -f)" docker image prune -f
run_cmd "清理临时镜像构建目录 (/tmp/cyanbox-img-build)" rm -rf /tmp/cyanbox-img-build /tmp/a3s_*.tar

# APT 与系统日志（需要 sudo）
if command -v apt-get >/dev/null 2>&1; then
  run_cmd "清理 APT 无用依赖与安装包缓存" sudo apt-get autoremove -y
  run_cmd "清空 /var/cache/apt/archives" sudo apt-get clean
fi
if command -v journalctl >/dev/null 2>&1; then
  run_cmd "压缩 systemd 日志（仅保留最近 7 天 / 上限 200M）" sudo journalctl --vacuum-time=7d --vacuum-size=200M
fi

# 开发者全局包缓存（下次需要会自动重下，不影响当前项目编译产物）
[ -d "$HOME/.cargo/registry/cache" ] && run_cmd "清理 Cargo 下载压缩包缓存 (~/.cargo/registry/cache)" rm -rf "$HOME/.cargo/registry/cache"/*
[ -d "$HOME/.cargo/registry/src" ]   && run_cmd "清理 Cargo 解压源码缓存 (~/.cargo/registry/src)" rm -rf "$HOME/.cargo/registry/src"/*
command -v npm  >/dev/null 2>&1 && run_cmd "清理 npm 缓存" npm cache clean --force
command -v pnpm >/dev/null 2>&1 && run_cmd "清理 pnpm store" pnpm store prune
command -v pip3 >/dev/null 2>&1 && run_cmd "清理 pip 缓存" pip3 cache purge
command -v uv   >/dev/null 2>&1 && run_cmd "清理 uv 缓存" uv cache clean
command -v go   >/dev/null 2>&1 && run_cmd "清理 Go 构建缓存" go clean -cache

# 扫描 ~/Workspace 下体积最大的构建目录（仅列出，不自动删除，防止误伤正在开发的项目）
echo -e "\n--- 3. ~/Workspace 中体积最大的构建目录（仅列出供您按需手删或用 kondo 清理）---"
find "$HOME/Workspace" -maxdepth 3 -type d \( -name "target" -o -name "node_modules" -o -name ".venv" -o -name "dist" \) 2>/dev/null \
  | xargs -r du -sh 2>/dev/null | sort -hr | head -n 12 || true

echo -e "\n============================================================"
echo "  清理后磁盘状态:"
df -h / | awk 'NR==1 || NR==2 {print "  " $0}'
[ "$APPLY" -eq 0 ] && echo "  💡 确认无误后执行: bash scripts/clean_linux.sh --apply"
echo "============================================================"
