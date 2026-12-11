#!/usr/bin/env bash
# picom-swap-bak-no-restart.sh
# 在 ~/.config/picom/picom.conf 与 ~/.config/picom/picom.conf.bak 之间互换（不重启 picom）

CONF="${1:-$HOME/.config/picom/picom.conf}"
BAK="${CONF}.bak"

if [ ! -f "$CONF" ]; then
  echo "错误：找不到配置文件：$CONF"
  exit 1
fi

# 如果没有备份，先创建一个并提示用户编辑备份为另一个版本
if [ ! -f "$BAK" ]; then
  cp -a "$CONF" "$BAK"
  echo "已创建备份：$BAK"
  echo "请编辑 $BAK 为你想切换到的另一个版本（例如把 opacity 改为 window-raw-opacity），然后再次运行本脚本以切换。"
  exit 0
fi

# 互换文件（原子操作）
TMP="$(mktemp "${CONF}.swap.XXXX")"
mv "$CONF" "$TMP"
mv "$BAK" "$CONF"
mv "$TMP" "$BAK"

echo "已交换："
echo "  当前使用 -> $CONF"
echo "  备份文件 -> $BAK"
echo "注意：脚本不重启 picom。若你的 picom 会在保存时自动重新加载配置，则无需其它操作。"
