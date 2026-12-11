#!/usr/bin/env bash
set -uo pipefail
LOG="/tmp/local_desktop_assets.txt"
: > "$LOG"

echo "=== 1. 本机 DWM / Suckless 二进制与源码目录探测 ===" | tee -a "$LOG"
for bin in dwm st dmenu slstatus dwmblocks rofi picom feh dunst sxhkd; do
  p=$(command -v "$bin" 2>/dev/null || true)
  [ -n "$p" ] && echo "  BIN: $bin -> $p" | tee -a "$LOG"
done

echo -e "\n--- 搜索本机 suckless / dwm 源码与配置目录 ---" | tee -a "$LOG"
find "$HOME" -maxdepth 3 \( -iname "*dwm*" -o -iname "*suckless*" -o -iname "*slstatus*" -o -iname "*st" \) 2>/dev/null | head -n 30 | tee -a "$LOG"

echo -e "\n--- 检查 ~/.dwm / ~/.config / ~/scripts / ~/.local/bin ---" | tee -a "$LOG"
for d in "$HOME/.dwm" "$HOME/.config/dwm" "$HOME/.config/sxhkd" "$HOME/.config/rofi" "$HOME/.config/picom" "$HOME/scripts" "$HOME/.local/bin"; do
  if [ -e "$d" ]; then
    echo "  DIR: $d" | tee -a "$LOG"
    ls -la "$d" 2>/dev/null | head -n 15 | sed 's/^/    /' | tee -a "$LOG"
  fi
done

echo -e "\n--- 检查 DWM config.h 中的字体与关键配置 ---" | tee -a "$LOG"
CONF_H=$(find "$HOME" -maxdepth 4 -path "*dwm*/*config.h" 2>/dev/null | head -n 1 || true)
if [ -n "$CONF_H" ]; then
  echo "  找到 config.h: $CONF_H" | tee -a "$LOG"
  grep -nE 'fonts\[\]|dmenufont|termcmd|autostart' "$CONF_H" | head -n 20 | tee -a "$LOG"
else
  echo "  未在 $HOME 4层内找到 dwm config.h（可顺手告诉我您的 suckless 源码路径）" | tee -a "$LOG"
fi

echo -e "\n=== 2. 本机 XFCE Windows XP 主题 / 图标 / 壁纸探测 ===" | tee -a "$LOG"
ls -la "$HOME/.themes" "$HOME/.icons" /usr/share/themes/*XP* /usr/share/themes/*xp* /usr/share/themes/*Luna* /usr/share/icons/*XP* /usr/share/icons/*xp* /usr/share/backgrounds/* 2>/dev/null | head -n 40 | tee -a "$LOG" || true
echo "--- 检查仓库已有 guest/XP 相关脚本 ---" | tee -a "$LOG"
ls -la guest/ guest/usr/local/bin/ guest/opt/cyanbox/bin/ 2>/dev/null | head -n 30 | tee -a "$LOG" || true

echo -e "\n=== 3. 探测 KasmVNC 最新 Release 的 Debian 包链接 ===" | tee -a "$LOG"
curl -sS --max-time 8 "https://api.github.com/repos/kasmtech/KasmVNC/releases/latest" \
  | python3 -c 'import sys,json; d=json.load(sys.stdin); print("  tag:", d.get("tag_name")); [print(" ", a["name"], "->", a["browser_download_url"]) for a in d.get("assets",[]) if "amd64.deb" in a["name"] and any(k in a["name"] for k in ("bookworm","kali","trixie","noble"))]' 2>&1 | tee -a "$LOG"

if command -v xclip >/dev/null 2>&1 && [ -n "${DISPLAY:-}" ]; then
  xclip -selection clipboard < "$LOG" && echo -e "\n(已复制到剪贴板，完整日志: $LOG)"
else
  B64=$(base64 < "$LOG" | tr -d '\n')
  printf '\033]52;c;%s\a' "$B64"
  echo -e "\n(已通过 OSC 52 推送剪贴板，完整日志: $LOG)"
fi
