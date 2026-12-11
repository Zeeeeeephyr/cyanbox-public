#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN_DIR="${1:-${CYANBOX_BIN_DIR:-$HOME/.local/share/cyanbox/bin}}"
mkdir -p "$BIN_DIR"

echo "[cyanbox] 准备伴生单二进制目录: $BIN_DIR"

# 1. WuYuan 伴生组件 (commons / caddy / cloudflared / tinyauth)
if [ -f "$ROOT/../commons-domains/dist/commons-gateway-linux-amd64.zip" ]; then
  unzip -o -j "$ROOT/../commons-domains/dist/commons-gateway-linux-amd64.zip" commons caddy cloudflared tinyauth -d "$BIN_DIR" >/dev/null
  chmod +x "$BIN_DIR/commons" "$BIN_DIR/caddy" "$BIN_DIR/cloudflared" "$BIN_DIR/tinyauth"
  echo "[ok] WuYuan 套件已就绪"
fi

dl() {
  local name="$1" url="$2"
  echo "[fetch] $name <- $url"
  curl -fsSL --retry 3 "$url" -o "$BIN_DIR/.tmp_$name"
}

# 2. Komodo Periphery (v2.3.4)
if [ ! -x "$BIN_DIR/periphery" ]; then
  dl periphery "https://github.com/moghtech/komodo/releases/download/v2.3.4/periphery-x86_64"
  mv "$BIN_DIR/.tmp_periphery" "$BIN_DIR/periphery"
  chmod +x "$BIN_DIR/periphery"
fi

# 3. FerretDB v1.24.0 (SQLite Mongo-wire backend)
if [ ! -x "$BIN_DIR/ferretdb" ]; then
  dl ferretdb "https://github.com/FerretDB/FerretDB/releases/download/v1.24.0/ferretdb-linux-amd64"
  mv "$BIN_DIR/.tmp_ferretdb" "$BIN_DIR/ferretdb"
  chmod +x "$BIN_DIR/ferretdb"
fi

# 4. dufs (v0.47.0)
if [ ! -x "$BIN_DIR/dufs" ]; then
  dl dufs.tar.gz "https://github.com/sigoden/dufs/releases/download/v0.47.0/dufs-v0.47.0-x86_64-unknown-linux-musl.tar.gz"
  tar -xzf "$BIN_DIR/.tmp_dufs.tar.gz" -C "$BIN_DIR" dufs
  rm -f "$BIN_DIR/.tmp_dufs.tar.gz"
  chmod +x "$BIN_DIR/dufs"
fi

# 5. SFTPGo (v2.7.6)
if [ ! -x "$BIN_DIR/sftpgo" ]; then
  dl sftpgo.tar.xz "https://github.com/drakkan/sftpgo/releases/download/v2.7.6/sftpgo_v2.7.6_linux_x86_64.tar.xz"
  tar -xJf "$BIN_DIR/.tmp_sftpgo.tar.xz" -C "$BIN_DIR" sftpgo
  rm -f "$BIN_DIR/.tmp_sftpgo.tar.xz"
  chmod +x "$BIN_DIR/sftpgo"
fi

# 6. WhoDB (0.141.0)
if [ ! -x "$BIN_DIR/whodb" ]; then
  dl whodb "https://github.com/clidey/whodb/releases/download/0.141.0/whodb-0.141.0-linux-amd64"
  mv "$BIN_DIR/.tmp_whodb" "$BIN_DIR/whodb"
  chmod +x "$BIN_DIR/whodb"
fi

# 7. ttyd (1.7.7)
if [ ! -x "$BIN_DIR/ttyd" ]; then
  dl ttyd "https://github.com/tsl0922/ttyd/releases/download/1.7.7/ttyd.x86_64"
  mv "$BIN_DIR/.tmp_ttyd" "$BIN_DIR/ttyd"
  chmod +x "$BIN_DIR/ttyd"
fi

# 8. workerd (v1.20261202.1)
if [ ! -x "$BIN_DIR/workerd" ]; then
  dl workerd.gz "https://github.com/cloudflare/workerd/releases/download/v1.20261202.1/workerd-linux-64.gz"
  gzip -df "$BIN_DIR/.tmp_workerd.gz"
  mv "$BIN_DIR/.tmp_workerd" "$BIN_DIR/workerd"
  chmod +x "$BIN_DIR/workerd"
fi

# 9. act (v0.2.99)
if [ ! -x "$BIN_DIR/act" ]; then
  dl act.tar.gz "https://github.com/nektos/act/releases/download/v0.2.99/act_Linux_x86_64.tar.gz"
  tar -xzf "$BIN_DIR/.tmp_act.tar.gz" -C "$BIN_DIR" act
  rm -f "$BIN_DIR/.tmp_act.tar.gz"
  chmod +x "$BIN_DIR/act"
fi

# 10. soft-serve (v0.12.4)
if [ ! -x "$BIN_DIR/soft" ]; then
  dl soft.tar.gz "https://github.com/charmbracelet/soft-serve/releases/download/v0.12.4/soft-serve_0.12.4_Linux_x86_64.tar.gz"
  tar -xzf "$BIN_DIR/.tmp_soft.tar.gz" --strip-components=1 -C "$BIN_DIR" "soft-serve_0.12.4_Linux_x86_64/soft"
  rm -f "$BIN_DIR/.tmp_soft.tar.gz"
  chmod +x "$BIN_DIR/soft"
fi

# 11. ntfy (v2.38.3)
if [ ! -x "$BIN_DIR/ntfy" ]; then
  dl ntfy.tar.gz "https://github.com/binwiederhier/ntfy/releases/download/v2.38.3/ntfy_2.38.3_linux_amd64.tar.gz"
  tar -xzf "$BIN_DIR/.tmp_ntfy.tar.gz" --strip-components=1 -C "$BIN_DIR" "ntfy_2.38.3_linux_amd64/ntfy"
  rm -f "$BIN_DIR/.tmp_ntfy.tar.gz"
  chmod +x "$BIN_DIR/ntfy"
fi

ls -lh "$BIN_DIR"
