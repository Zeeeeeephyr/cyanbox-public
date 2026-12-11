#!/usr/bin/env bash
set -euo pipefail

# Supply the gateway distribution ZIPs from the commons-domains build or an
# explicitly chosen artifact directory. No network or credentials are needed.
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
dist="${COMMONS_DIST_DIR:-$root/../commons-domains/dist}"

extract() {
  local archive="$1" member="$2" destination="$3"
  if [[ ! -f "$archive" ]]; then
    printf '缺少无垣构建包: %s\n请设置 COMMONS_DIST_DIR 指向包含网关 ZIP 的目录。\n' "$archive" >&2
    return 1
  fi
  mkdir -p "$(dirname "$destination")"
  unzip -p "$archive" "$member" > "$destination.tmp"
  test -s "$destination.tmp"
  mv "$destination.tmp" "$destination"
  chmod +x "$destination"
  printf '[ok] %s\n' "$destination"
}

case "${1:-all}" in
  linux) extract "$dist/commons-gateway-linux-amd64.zip" commons "$root/vendor/wuyuan/linux/commons" ;;
  windows) extract "$dist/commons-gateway-windows-amd64.zip" commons.exe "$root/vendor/wuyuan/windows/commons.exe" ;;
  all)
    extract "$dist/commons-gateway-linux-amd64.zip" commons "$root/vendor/wuyuan/linux/commons"
    extract "$dist/commons-gateway-windows-amd64.zip" commons.exe "$root/vendor/wuyuan/windows/commons.exe"
    ;;
  *) printf '用法: %s [linux|windows|all]\n' "$0" >&2; exit 2 ;;
esac
