#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

mkdir -p dist

# 1. Linux x64 Portable Release Archive
if [ -f target/release/cyanbox ]; then
  STAGE_LINUX="dist/.stage-linux-x64"
  rm -rf "$STAGE_LINUX"
  mkdir -p "$STAGE_LINUX/bin" "$STAGE_LINUX/data"
  cp target/release/cyanbox "$STAGE_LINUX/cyanbox"
  chmod +x "$STAGE_LINUX/cyanbox"
  if [ -d bin ]; then
    cp -a bin/. "$STAGE_LINUX/bin/"
  fi
  if [ -f data/appstore-zh.json ]; then
    cp data/appstore-zh.json "$STAGE_LINUX/data/appstore-zh.json"
  fi
  tar -czf dist/cyanbox-linux-x64.tar.gz -C "$STAGE_LINUX" .
  rm -rf "$STAGE_LINUX"
  echo "Packaged: dist/cyanbox-linux-x64.tar.gz"
else
  echo "Skip Linux archive: target/release/cyanbox not built yet"
fi

# 2. Windows x64 Portable Release Archive (when cyanbox.exe + Windows bin/ are present)
if [ -f target/release/cyanbox.exe ] || [ -f target/x86_64-pc-windows-gnu/release/cyanbox.exe ] || [ -f target/x86_64-pc-windows-msvc/release/cyanbox.exe ]; then
  WIN_BIN=""
  for cand in target/release/cyanbox.exe target/x86_64-pc-windows-msvc/release/cyanbox.exe target/x86_64-pc-windows-gnu/release/cyanbox.exe; do
    if [ -f "$cand" ]; then WIN_BIN="$cand"; break; fi
  done
  STAGE_WIN="dist/.stage-windows-x64"
  rm -rf "$STAGE_WIN"
  mkdir -p "$STAGE_WIN/bin" "$STAGE_WIN/data"
  cp "$WIN_BIN" "$STAGE_WIN/cyanbox.exe"
  if [ -d bin-windows ]; then
    cp -a bin-windows/. "$STAGE_WIN/bin/"
  elif [ -d bin ]; then
    cp -a bin/*.exe bin/*.dll "$STAGE_WIN/bin/" 2>/dev/null || true
  fi
  if [ -f data/appstore-zh.json ]; then
    cp data/appstore-zh.json "$STAGE_WIN/data/appstore-zh.json"
  fi
  if command -v zip >/dev/null 2>&1; then
    (cd "$STAGE_WIN" && zip -qr ../cyanbox-windows-x64.zip .)
    echo "Packaged: dist/cyanbox-windows-x64.zip"
  else
    echo "Staging ready in $STAGE_WIN (install zip to produce dist/cyanbox-windows-x64.zip)"
  fi
  rm -rf "$STAGE_WIN"
else
  echo "Windows archive instructions: place cyanbox.exe + Windows bin/ (a3s-box.exe, krun.dll, libkrunfw.dll, docker-compose.exe) and re-run to produce dist/cyanbox-windows-x64.zip"
fi
