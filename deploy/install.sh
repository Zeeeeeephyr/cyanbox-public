#!/usr/bin/env bash
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DATA_DIR="${CYANBOX_DATA_DIR:-$HOME/.local/share/cyanbox}"
mkdir -p "$DATA_DIR/bin"

if [ -d "$HERE/bin" ]; then
  cp -f "$HERE/bin/"* "$DATA_DIR/bin/" 2>/dev/null || true
  chmod +x "$DATA_DIR/bin/"* 2>/dev/null || true
fi

echo "[cyanbox] 伴生二进制已同步至 $DATA_DIR/bin"
echo "[cyanbox] 启动普通节点: $HERE/cyanbox"
echo "[cyanbox] 启动 SuperAdmin 主控: $HERE/cyanbox --super-admin cyanbox-test-super-2026"
