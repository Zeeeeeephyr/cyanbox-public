#!/usr/bin/env bash
set -euo pipefail

MODE="${1:-all}" # all 或 core (仅编 base + gui + agent + honeypot)
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
STAGE="/tmp/cyanbox-img-build"
LOG="/tmp/cyanbox_unified_build.log"
KASMVNC_URL="https://github.com/kasmtech/KasmVNC/releases/download/v1.5.2/kasmvncserver_debian_trixie_1.5.2_amd64.deb"
LIGHTPANDA_URL="https://github.com/lightpanda-io/browser/releases/download/nightly/lightpanda-x86_64-linux"
XP_THEME_URL="https://github.com/B00merang-Project/Windows-XP/archive/refs/heads/master.tar.gz"
XP_ICON_URL="https://github.com/B00merang-Artwork/Windows-XP/archive/refs/heads/master.tar.gz"
BLISS_URL="https://upload.wikimedia.org/wikipedia/en/2/27/Bliss_%28Windows_XP%29.png"

export LD_LIBRARY_PATH="$REPO_ROOT/bin:$REPO_ROOT/target/release/bin:${LD_LIBRARY_PATH:-}"

: > "$LOG"
rm -rf "$STAGE"
mkdir -p "$STAGE/assets/suckless" "$STAGE/assets/config" "$STAGE/assets/bin" "$STAGE/assets/wallpapers"

echo "=== [1/6] 采集本机 DWM 源码、配置与轻量脚本（只读拷贝，绝不修改本机文件）===" | tee -a "$LOG"
if [ -d "$HOME/Workspace/dotfiles-master/suckless/dwm" ]; then
  cp -a "$HOME/Workspace/dotfiles-master/suckless/dwm" "$STAGE/assets/suckless/dwm"
  rm -rf "$STAGE/assets/suckless/dwm/backup-"* "$STAGE/assets/suckless/dwm/"*.o "$STAGE/assets/suckless/dwm/dwm" 2>/dev/null || true
  # 替换大体积中文字体为最小的 WenQuanYi Micro Hei
  python3 - "$STAGE/assets/suckless/dwm/config.h" <<'PY'
import re, sys
from pathlib import Path
p = Path(sys.argv[1])
if p.exists():
    txt = p.read_text(encoding="utf-8", errors="ignore")
    txt = re.sub(r'FZYaSongS-R-GB[^"]*', 'WenQuanYi Micro Hei:size=11:antialias=true:autohint=true', txt)
    txt = re.sub(r'(?:Noto Sans CJK|Sarasa|Source Han|PingFang|Microsoft YaHei)[^"]*', 'WenQuanYi Micro Hei:size=11:antialias=true:autohint=true', txt)
    p.write_text(txt, encoding="utf-8")
    print("  已将容器内 dwm/config.h 字体替换为 WenQuanYi Micro Hei")
PY
fi

if [ -d "$HOME/Workspace/dotfiles-master/suckless/st" ]; then
  cp -a "$HOME/Workspace/dotfiles-master/suckless/st" "$STAGE/assets/suckless/st"
  rm -rf "$STAGE/assets/suckless/st/"*.o "$STAGE/assets/suckless/st/st" 2>/dev/null || true
  python3 - "$STAGE/assets/suckless/st/config.h" <<'PY'
import re, sys
from pathlib import Path
p = Path(sys.argv[1])
if p.exists():
    txt = p.read_text(encoding="utf-8", errors="ignore")
    txt = re.sub(r'static char \*font\s*=\s*"[^"]+";', 'static char *font = "DejaVu Sans Mono:pixelsize=14:antialias=true:autohint=true";', txt)
    p.write_text(txt, encoding="utf-8")
PY
fi

# 采集配置目录与壁纸
for cfg in sxhkd rofi picom dunst; do
  [ -d "$HOME/.config/$cfg" ] && cp -a "$HOME/.config/$cfg" "$STAGE/assets/config/$cfg"
done
[ -f "$HOME/Workspace/dotfiles-master/wallpapers-images/wallpaper.png" ] && \
  cp -f "$HOME/Workspace/dotfiles-master/wallpapers-images/wallpaper.png" "$STAGE/assets/wallpapers/dwm-wallpaper.png"

# 采集轻量脚本（guest/opt/cyanbox/bin + ~/.local/bin 中 <1MB 的文本脚本）
[ -d "$REPO_ROOT/guest/opt/cyanbox/bin" ] && cp -a "$REPO_ROOT/guest/opt/cyanbox/bin/." "$STAGE/assets/bin/" 2>/dev/null || true
if [ -d "$HOME/.local/bin" ]; then
  while IFS= read -r f; do
    bn="$(basename "$f")"
    case "$bn" in agy*|claude|board|agent-chrome|*.bak) continue ;; esac
    if LC_ALL=C file -L "$f" 2>/dev/null | grep -qiE 'script|text|ascii|utf-8'; then
      cp -f "$f" "$STAGE/assets/bin/$bn"
      chmod +x "$STAGE/assets/bin/$bn"
    fi
  done < <(find "$HOME/.local/bin" -maxdepth 1 \( -type f -o -type l \) -size -1M 2>/dev/null)
fi
echo "  已打包轻量脚本数量: $(ls -1 "$STAGE/assets/bin" | wc -l)" | tee -a "$LOG"

# 生成统一图形会话启动脚本 cyan-session（支持 browser / kiosk / xfce / dwm，KasmVNC 免密直连）
cat <<'EOS' > "$STAGE/assets/cyan-session"
#!/usr/bin/env bash
set -euo pipefail

SESSION="${CYAN_SESSION:-xfce}"
RES="${VNC_RESOLUTION:-1280x800}"
WS_PORT="${VNC_PORT:-6080}"
USER_HOME="/home/box"

# 确保 sshd 可用
mkdir -p /run/sshd
/usr/sbin/sshd 2>/dev/null || true

# 清理残留 X 锁
rm -rf /tmp/.X1-lock /tmp/.X11-unix/X1 2>/dev/null || true

mkdir -p "$USER_HOME/.vnc" "$USER_HOME/.config"
touch "$USER_HOME/.vnc/.de-was-selected"

# 生成占位 kasmpasswd（配合 -disableBasicAuth 免密嵌入 iframe）
if [ ! -f "$USER_HOME/.kasmpasswd" ]; then
  if command -v kasmvncpasswd >/dev/null 2>&1; then
    printf "cyanbox\ncyanbox\n" | su -s /bin/bash box -c "kasmvncpasswd -u box -w -r" >/dev/null 2>&1 || true
  elif command -v vncpasswd >/dev/null 2>&1; then
    printf "cyanbox\ncyanbox\n" | su -s /bin/bash box -c "vncpasswd -u box -w -r" >/dev/null 2>&1 || true
  fi
fi

# 写入对应会话的 xstartup（使用 eval dbus-launch，杜绝单引号嵌套报错）
cat <<'XSTART' > "$USER_HOME/.vnc/xstartup"
#!/usr/bin/env bash
export LANG=zh_CN.UTF-8
export LC_ALL=zh_CN.UTF-8
export HOME=/home/box
export PATH="$HOME/.local/bin:/opt/cyanbox/bin:/usr/local/bin:/usr/bin:/bin"
SESSION="__SESSION__"
KIOSK_URL="__KIOSK_URL__"

xsetroot -solid "#245EDC" 2>/dev/null || true
if [ -z "${DBUS_SESSION_BUS_ADDRESS:-}" ]; then
  eval "$(dbus-launch --sh-syntax)" 2>/dev/null || true
fi

case "$SESSION" in
  browser)
    exec chromium --no-sandbox --disable-dev-shm-usage --disable-gpu \
      --remote-debugging-address=0.0.0.0 --remote-debugging-port=9222 \
      --window-size=1280,800 --start-maximized --no-first-run "about:blank"
    ;;
  kiosk)
    URL="${KIOSK_URL:-https://example.com}"
    exec chromium --no-sandbox --disable-dev-shm-usage --disable-gpu \
      --remote-debugging-address=0.0.0.0 --remote-debugging-port=9222 \
      --kiosk --window-size=1280,800 --no-first-run "$URL"
    ;;
  dwm)
    [ -f /usr/share/backgrounds/dwm-wallpaper.png ] && feh --bg-scale /usr/share/backgrounds/dwm-wallpaper.png &
    picom --backend xrender --no-vsync &
    dunst &
    [ -f "$HOME/.config/sxhkd/sxhkdrc" ] && sxhkd -c "$HOME/.config/sxhkd/sxhkdrc" &
    [ -x "$HOME/.local/bin/statusbar.sh" ] && "$HOME/.local/bin/statusbar.sh" &
    exec dwm
    ;;
  xfce|*)
    (
      sleep 3
      XP_T="Windows XP Luna"
      [ -d "/usr/share/themes/$XP_T" ] || XP_T=$(ls -1 /usr/share/themes | grep -iE 'luna|xp' | head -n 1 || echo "Default")
      xfconf-query -c xsettings -p /Net/ThemeName -n -t string -s "$XP_T" 2>/dev/null || true
      xfconf-query -c xsettings -p /Net/IconThemeName -n -t string -s "Windows-XP" 2>/dev/null || true
      xfconf-query -c xfwm4 -p /general/theme -n -t string -s "$XP_T" 2>/dev/null || true
      for prop in $(xfconf-query -c xfce4-desktop -l 2>/dev/null | grep 'last-image$'); do
        xfconf-query -c xfce4-desktop -p "$prop" -s /usr/share/backgrounds/xp-bliss.jpg 2>/dev/null || true
      done
    ) &
    exec startxfce4
    ;;
esac
XSTART
sed -i "s|__SESSION__|${SESSION}|g; s|__KIOSK_URL__|${KIOSK_URL:-}|g" "$USER_HOME/.vnc/xstartup"
chmod +x "$USER_HOME/.vnc/xstartup"
chown -R box:box "$USER_HOME"

echo "[cyan-session] 启动 KasmVNC (session=$SESSION, res=$RES, port=$WS_PORT)..."
su -s /bin/bash box -c "vncserver :1 -geometry ${RES} -websocketPort ${WS_PORT} -interface 0.0.0.0 -disableBasicAuth -PublicIP 0.0.0.0" \
  || su -s /bin/bash box -c "vncserver :1 -geometry ${RES} -websocketPort ${WS_PORT} -interface 0.0.0.0 -disableBasicAuth"

sleep 1
exec tail -F "$USER_HOME"/.vnc/*.log
EOS
chmod +x "$STAGE/assets/cyan-session"

echo "=== [2/6] 构建统一底座 cyanbox/base:13 ===" | tee -a "$LOG"
cat <<'DOCKER' > "$STAGE/Dockerfile.base"
FROM debian:13-slim
ENV DEBIAN_FRONTEND=noninteractive LANG=zh_CN.UTF-8 LC_ALL=zh_CN.UTF-8
RUN apt-get update && apt-get install -y --no-install-recommends \
      ca-certificates curl wget jq git openssh-server iproute2 procps tmux locales \
      net-tools iputils-ping sudo unzip xz-utils \
    && sed -i 's/# zh_CN.UTF-8 UTF-8/zh_CN.UTF-8 UTF-8/' /etc/locale.gen \
    && locale-gen \
    && mkdir -p /run/sshd /workspace \
    && rm -rf /var/lib/apt/lists/*
DOCKER
docker build -t cyanbox/base:13 -f "$STAGE/Dockerfile.base" "$STAGE" >> "$LOG" 2>&1
echo "✅ cyanbox/base:13 构建完成" | tee -a "$LOG"

echo "=== [3/6] 构建统一图形桌面镜像 cyanbox/gui:13 (KasmVNC + XP-XFCE + 本机DWM + Chromium) ===" | tee -a "$LOG"
cat <<DOCKER > "$STAGE/Dockerfile.gui"
FROM cyanbox/base:13
ENV DEBIAN_FRONTEND=noninteractive

# 1. 安装图形基础、最小中文字体(fonts-wqy-microhei)、XFCE、DWM工具链与 Chromium
RUN apt-get update && apt-get install -y --no-install-recommends \
      dbus-x11 xauth x11-xserver-utils x11-utils xdg-utils \
      fonts-wqy-microhei fonts-dejavu-core fontconfig \
      chromium xfce4-session xfce4-panel xfdesktop4 xfwm4 xfce4-settings xfconf thunar xterm \
      gtk2-engines-murrine gtk2-engines-pixbuf \
      rofi feh dunst sxhkd xclip dmenu picom \
      build-essential libx11-dev libxft-dev libxinerama-dev libimlib2-dev libharfbuzz-dev pkg-config \
    && fc-cache -fv \
    && rm -rf /var/lib/apt/lists/*

# 2. 安装 KasmVNC 1.5.2 (Debian 13 Trixie 原生包)
RUN curl -fsSL "${KASMVNC_URL}" -o /tmp/kasmvnc.deb \
    && apt-get update \
    && apt-get install -y --no-install-recommends /tmp/kasmvnc.deb \
    && rm -f /tmp/kasmvnc.deb && rm -rf /var/lib/apt/lists/*

# 3. 拷贝并原生编译本机 DWM / ST（已替换最小中文字体）
COPY assets/suckless /tmp/suckless
RUN if [ -d /tmp/suckless/dwm ]; then make -C /tmp/suckless/dwm clean install; fi \
    && if [ -d /tmp/suckless/st ]; then make -C /tmp/suckless/st clean install || true; fi \
    && rm -rf /tmp/suckless \
    && apt-get purge -y --auto-remove build-essential libx11-dev libxft-dev libxinerama-dev libimlib2-dev libharfbuzz-dev pkg-config \
    && rm -rf /var/lib/apt/lists/*

# 4. 在线拉取 Windows XP Luna 主题、XP 经典图标与 Bliss 壁纸
RUN mkdir -p /usr/share/themes /usr/share/icons /usr/share/backgrounds \
    && (curl -fsSL "${XP_THEME_URL}" | tar -xz -C /tmp \
        && cp -r /tmp/Windows-XP-master/* /usr/share/themes/ 2>/dev/null || true \
        && rm -rf /tmp/Windows-XP-master) \
    && (curl -fsSL "${XP_ICON_URL}" | tar -xz -C /tmp \
        && mv /tmp/Windows-XP-master /usr/share/icons/Windows-XP 2>/dev/null || true) \
    && (curl -fsSL -A "Mozilla/5.0" "${BLISS_URL}" -o /usr/share/backgrounds/xp-bliss.jpg \
        || cp /usr/share/backgrounds/xfce/xfce-blue.jpg /usr/share/backgrounds/xp-bliss.jpg 2>/dev/null || true)

# 5. 创建 box 用户并写入 KasmVNC 免 SSL / 1280x800 配置 + DWM 脚本 + XP XFCE 默认配置
RUN useradd -m -s /bin/bash -G sudo,ssl-cert box \
    && echo "box:cyanbox" | chpasswd \
    && echo "box ALL=(ALL) NOPASSWD:ALL" > /etc/sudoers.d/box \
    && mkdir -p /etc/kasmvnc /home/box/.local/bin /home/box/.config/xfce4/xfconf/xfce-perchannel-xml /opt/cyanbox/bin

COPY assets/config /home/box/.config
COPY assets/bin /home/box/.local/bin
COPY assets/wallpapers /usr/share/backgrounds
COPY assets/cyan-session /usr/local/bin/cyan-session

RUN printf 'desktop:\n  resolution:\n    width: 1280\n    height: 800\n  allow_resize: true\nnetwork:\n  protocol: http\n  interface: 0.0.0.0\n  websocket_port: 6080\n  ssl:\n    require_ssl: false\n' > /etc/kasmvnc/kasmvnc.yaml \
    && XP_THEME_NAME=\$(find /usr/share/themes -maxdepth 2 -iname "*luna*" -type d | head -n 1 | xargs -r basename) \
    && XP_THEME_NAME="\${XP_THEME_NAME:-Default}" \
    && printf '<?xml version="1.0" encoding="UTF-8"?>\n<channel name="xsettings" version="1.0">\n  <property name="Net" type="empty">\n    <property name="ThemeName" type="string" value="%s"/>\n    <property name="IconThemeName" type="string" value="Windows-XP"/>\n  </property>\n  <property name="Gtk" type="empty">\n    <property name="FontName" type="string" value="WenQuanYi Micro Hei 10"/>\n  </property>\n</channel>\n' "\$XP_THEME_NAME" > /home/box/.config/xfce4/xfconf/xfce-perchannel-xml/xsettings.xml \
    && printf '<?xml version="1.0" encoding="UTF-8"?>\n<channel name="xfwm4" version="1.0">\n  <property name="general" type="empty">\n    <property name="theme" type="string" value="%s"/>\n    <property name="title_font" type="string" value="WenQuanYi Micro Hei Bold 10"/>\n  </property>\n</channel>\n' "\$XP_THEME_NAME" > /home/box/.config/xfce4/xfconf/xfce-perchannel-xml/xfwm4.xml \
    && printf '<?xml version="1.0" encoding="UTF-8"?>\n<channel name="xfce4-desktop" version="1.0">\n  <property name="backdrop" type="empty">\n    <property name="screen0" type="empty">\n      <property name="monitorVNC-0" type="empty">\n        <property name="workspace0" type="empty">\n          <property name="last-image" type="string" value="/usr/share/backgrounds/xp-bliss.jpg"/>\n        </property>\n      </property>\n    </property>\n  </property>\n</channel>\n' > /home/box/.config/xfce4/xfconf/xfce-perchannel-xml/xfce4-desktop.xml \
    && chmod +x /usr/local/bin/cyan-session /home/box/.local/bin/* 2>/dev/null || true \
    && ln -sfn /home/box /home/zephyr \
    && printf '#!/bin/sh\nexec /usr/bin/chromium --no-sandbox --disable-dev-shm-usage "$@"\n' > /usr/local/bin/chromium \
    && chmod +x /usr/local/bin/chromium \
    && chown -R box:box /home/box

EXPOSE 6080 9222 22
ENV CYAN_SESSION=xfce VNC_RESOLUTION=1280x800
CMD ["/usr/local/bin/cyan-session"]
DOCKER
docker build -t cyanbox/gui:13 -f "$STAGE/Dockerfile.gui" "$STAGE" >> "$LOG" 2>&1
# 兼容旧标签别名（0 字节额外占用，共享同一镜像 ID）
docker tag cyanbox/gui:13 cyanbox/browser:13
docker tag cyanbox/gui:13 cyanbox/kiosk:13
docker tag cyanbox/gui:13 cyanbox/desktop-xfce:13
docker tag cyanbox/gui:13 cyanbox/desktop-dwm:13
echo "✅ cyanbox/gui:13 构建完成（已零占用映射 browser/kiosk/desktop-xfce/desktop-dwm 别名）" | tee -a "$LOG"

echo "=== [4/6] 构建极速 AI Agent 镜像 cyanbox/agent:13 (Lightpanda Zig 无头浏览器 + MCP 工具链) ===" | tee -a "$LOG"
cat <<DOCKER > "$STAGE/Dockerfile.agent"
FROM cyanbox/base:13
ENV DEBIAN_FRONTEND=noninteractive LIGHTPANDA_DISABLE_TELEMETRY=true
RUN apt-get update && apt-get install -y --no-install-recommends \
      python3 python3-venv python3-pip nodejs npm ripgrep fd-find \
    && curl -fsSL "${LIGHTPANDA_URL}" -o /usr/local/bin/lightpanda \
    && chmod +x /usr/local/bin/lightpanda \
    && /usr/local/bin/lightpanda version || true \
    && rm -rf /var/lib/apt/lists/*
EXPOSE 9222
WORKDIR /workspace
CMD ["lightpanda", "serve", "--host", "0.0.0.0", "--port", "9222"]
DOCKER
docker build -t cyanbox/agent:13 -f "$STAGE/Dockerfile.agent" "$STAGE" >> "$LOG" 2>&1
echo "✅ cyanbox/agent:13 构建完成" | tee -a "$LOG"

echo "=== [5/6] 构建蜜罐(含抓包) + 全栈开发 + 安全分析统一镜像 ===" | tee -a "$LOG"
cat <<'DOCKER' > "$STAGE/Dockerfile.honeypot"
FROM cyanbox/base:13
ENV DEBIAN_FRONTEND=noninteractive
RUN echo "wireshark-common wireshark-common/install-setuid boolean false" | debconf-set-selections \
    && apt-get update && apt-get install -y --no-install-recommends \
      endlessh tcpdump tshark ngrep netcat-openbsd dnsutils \
    && rm -rf /var/lib/apt/lists/*
EXPOSE 2222 8080
CMD ["endlessh", "-p", "2222", "-v"]
DOCKER
docker build -t cyanbox/honeypot:13 -f "$STAGE/Dockerfile.honeypot" "$STAGE" >> "$LOG" 2>&1
echo "✅ cyanbox/honeypot:13 (含 tcpdump/tshark/ngrep 抓包) 构建完成" | tee -a "$LOG"

if [ "$MODE" = "all" ]; then
  cat <<'DOCKER' > "$STAGE/Dockerfile.dev"
FROM cyanbox/base:13
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
      build-essential pkg-config libssl-dev nodejs npm python3 python3-venv python3-pip golang-go rustc cargo \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /workspace
CMD ["sleep", "infinity"]
DOCKER
  docker build -t cyanbox/dev:13 -f "$STAGE/Dockerfile.dev" "$STAGE" >> "$LOG" 2>&1
  echo "✅ cyanbox/dev:13 构建完成" | tee -a "$LOG"

  cat <<'DOCKER' > "$STAGE/Dockerfile.sec"
FROM cyanbox/base:13
ENV DEBIAN_FRONTEND=noninteractive
RUN echo "wireshark-common wireshark-common/install-setuid boolean false" | debconf-set-selections \
    && apt-get update && apt-get install -y --no-install-recommends \
      tcpdump tshark termshark ngrep nmap netcat-openbsd dnsutils \
      ffuf gobuster openssl binutils gdb strace ltrace yara binwalk xxd file python3 python3-pip \
    && pip3 install --no-cache-dir --break-system-packages mitmproxy \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /workspace
CMD ["sleep", "infinity"]
DOCKER
  docker build -t cyanbox/sec:13 -f "$STAGE/Dockerfile.sec" "$STAGE" >> "$LOG" 2>&1
  echo "✅ cyanbox/sec:13 构建完成" | tee -a "$LOG"
fi

echo "=== [6/6] 导入核心镜像到 a3s-box MicroVM 并打印真实磁盘占用 ===" | tee -a "$LOG"
for img in cyanbox/gui:13 cyanbox/agent:13 cyanbox/honeypot:13; do
  safe="${img//\//_}"
  safe="${safe//:/_}"
  docker save "$img" -o "/tmp/${safe}.tar"
  "$REPO_ROOT/bin/a3s-box" load -i "/tmp/${safe}.tar" -t "$img" >> "$LOG" 2>&1
  rm -f "/tmp/${safe}.tar"
done

echo -e "\n--- Docker 真实磁盘共享占用 (看 SHARED SIZE vs UNIQUE SIZE) ---" | tee -a "$LOG"
docker system df -v | awk '/^REPOSITORY/{p=1} /^Containers space usage:/{p=0} p' | grep -E 'REPOSITORY|cyanbox/' | tee -a "$LOG"
echo -e "\n--- a3s-box MicroVM 已就绪镜像列表 ---" | tee -a "$LOG"
"$REPO_ROOT/bin/a3s-box" images | tee -a "$LOG"

echo -e "\n✅ 全套统一镜像构建与 a3s-box 导入完成！详细日志: $LOG"
