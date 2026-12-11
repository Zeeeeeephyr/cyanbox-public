#!/bin/bash
# start background services for dwm session

# small delay to let display manager settle
sleep 0.5

# set wallpaper
xsetroot -solid '#0f172a' 2>/dev/null || true
[ -f /usr/share/cyanbox/wallpaper.png ] && feh --bg-scale /usr/share/cyanbox/wallpaper.png 2>/dev/null &

# compositor
pkill -x picom 2>/dev/null || true
picom --backend xrender --config "$HOME/.config/picom/picom.conf" >/dev/null 2>&1 &

# notification daemon (ensure single instance)
pkill -x dunst 2>/dev/null || true
dunst >/dev/null 2>&1 &

# launch a default terminal so desktop is never blank
(sleep 1 && st >/dev/null 2>&1 &) || (sleep 1 && xterm >/dev/null 2>&1 &)

# 启动 sxhkd
sxhkd -c ~/.config/sxhkd/sxhkdrc &

# 启动 CM_SELECTIONS="clipboard" clipmenud
command -v clipmenud >/dev/null 2>&1 && CM_SELECTIONS="clipboard" clipmenud &
/usr/local/bin/clipimgd &

# statusbar script
if [ -x "$HOME/.local/bin/statusbar.sh" ]; then
  "$HOME/.local/bin/statusbar.sh" &
elif [ -x /usr/local/bin/statusbar.sh ]; then
  /usr/local/bin/statusbar.sh &
fi

# other user scripts you want autostart (nm-applet, fcitx, etc.)
# nm-applet &

# finally start dwm
exec dwm
