#!/bin/bash
# statusbar.sh - dwm 状态栏脚本
# wifi 逻辑已注释，带宽显示替代 wifi 位置，格式： iface 0.0/0.0 （下行/上行，一位小数）

# --- 原 wifi() 函数已注释，保留以便将来恢复 ---
: <<'WIFI_COMMENT'
wifi() {
    # Check if WiFi is off (Airplane mode)
    if ! nmcli radio wifi | grep -q enabled; then
        echo "󰤮  Off"
        return
    fi

    ssid=$(nmcli -t -f active,ssid dev wifi | grep '^yes' | cut -d: -f2)
    strength=$(nmcli -t -f active,signal dev wifi | grep '^yes' | cut -d: -f2)

    if [ -z "$ssid" ]; then
        echo "󰤯  Disconnected"
        return
    fi

    if [ "$strength" -ge 80 ]; then
        icon="󰤨"
    elif [ "$strength" -ge 60 ]; then
        icon="󰤥"
    elif [ "$strength" -ge 40 ]; then
        icon="󰤢"
    elif [ "$strength" -ge 20 ]; then
        icon="󰤟"
    else
        icon="󰤯"
    fi

    echo "$icon  $ssid"
}
WIFI_COMMENT

# --- battery() 与 fallback（沿用你原实现） ---
battery() {
    if command -v upower >/dev/null 2>&1; then
        battery_info=$(upower -i $(upower -e | grep 'BAT') 2>/dev/null)
        if [ -n "$battery_info" ]; then
            status=$(echo "$battery_info" | grep -E "state" | awk '{print $2}')
            capacity=$(echo "$battery_info" | grep -E "percentage" | awk '{print $2}' | sed 's/%//')
            case "$status" in
                "charging") charging=true ;;
                "fully-charged"|"full") charging=false ;;
                "discharging"|"not-charging"|"unknown") charging=false ;;
                *) charging=false ;;
            esac
        else
            battery_fallback
            return
        fi
    else
        battery_fallback
        return
    fi

    if [ "$charging" = true ]; then
        icon="󰂄"
    else
        if [ "$capacity" -ge 90 ]; then icon="󰁹"
        elif [ "$capacity" -ge 70 ]; then icon="󰂁"
        elif [ "$capacity" -ge 50 ]; then icon="󰁾"
        elif [ "$capacity" -ge 21 ]; then icon="󰁻"
        else icon="󰂃"
        fi
    fi

    echo "$icon ${capacity}%"
}

battery_fallback() {
    if command -v acpi >/dev/null 2>&1; then
        acpi_output=$(acpi -b 2>/dev/null | head -1)
        if [ -n "$acpi_output" ]; then
            capacity=$(echo "$acpi_output" | grep -o '[0-9]\+%' | tr -d '%')
            if echo "$acpi_output" | grep -qi "charging"; then
                icon="󰂄"
            elif echo "$acpi_output" | grep -qi "full"; then
                icon="󰁹"
            else
                if [ "$capacity" -ge 75 ]; then icon="󰂁"
                elif [ "$capacity" -ge 50 ]; then icon="󰁾"
                elif [ "$capacity" -ge 25 ]; then icon="󰁻"
                else icon="󰂃"
                fi
            fi
            echo "$icon ${capacity}%"
            return
        fi
    fi

    battery_path="/sys/class/power_supply/BAT0"
    if [ -f "$battery_path/status" ] && [ -f "$battery_path/capacity" ]; then
        status=$(cat "$battery_path/status")
        capacity=$(cat "$battery_path/capacity")
        case "$status" in
            "Charging") icon="󰂄" ;;
            "Full") icon="󰁹" ;;
            *)
                if [ "$capacity" -ge 75 ]; then icon="󰂁"
                elif [ "$capacity" -ge 50 ]; then icon="󰁾"
                elif [ "$capacity" -ge 25 ]; then icon="󰁻"
                else icon="󰂃"
                fi ;;
        esac
        echo "$icon ${capacity}%"
    else
        echo "󰂃  N/A"
    fi
}

# --- net_traffic()：输出格式 iface 0.0/0.0 （下行/上行，一位小数） ---
net_traffic() {
    iface=$(ip route get 1.1.1.1 2>/dev/null | awk '{for(i=1;i<=NF;i++) if($i=="dev") print $(i+1)}' | head -n1)
    if [ -z "$iface" ] && command -v nmcli >/dev/null 2>&1; then
        iface=$(nmcli -t -f DEVICE,STATE dev | awk -F: '$2=="connected"{print $1; exit}')
    fi
    if [ -z "$iface" ]; then
        iface=$(ls /sys/class/net | grep -v lo | head -n1)
    fi

    if [ -z "$iface" ]; then
        echo "Net N/A"
        return
    fi

    rx_file="/sys/class/net/${iface}/statistics/rx_bytes"
    tx_file="/sys/class/net/${iface}/statistics/tx_bytes"
    if [ ! -f "$rx_file" ] || [ ! -f "$tx_file" ]; then
        echo "${iface} N/A"
        return
    fi

    rx=$(cat "$rx_file")
    tx=$(cat "$tx_file")

    prevfile="/tmp/statusbar_net_prev_${iface}"
    if [ -f "$prevfile" ]; then
        read prev_rx prev_tx < "$prevfile"
    else
        prev_rx=$rx
        prev_tx=$tx
    fi

    # 保存当前值供下一次计算
    printf "%s %s" "$rx" "$tx" > "$prevfile"

    drx=$((rx - prev_rx))
    dtx=$((tx - prev_tx))
    if [ "$drx" -lt 0 ]; then drx=0; fi
    if [ "$dtx" -lt 0 ]; then dtx=0; fi

    # 转换为 MB/s（1 MB = 1024*1024 bytes），保留一位小数
    drx_mb=$(awk "BEGIN{printf \"%.1f\", $drx/1024/1024}")
    dtx_mb=$(awk "BEGIN{printf \"%.1f\", $dtx/1024/1024}")

    # 输出： iface down/up （下行/上行）
    printf "%s %s/%s" "$iface" "$drx_mb" "$dtx_mb"
}

# --- 主循环：中文 24 小时制时间，右侧把 NET 放在原 wifi 位置 ---
while true; do
    if ! xset q &>/dev/null; then
        exit 0
    fi

    BAT=$(battery)
    NET=$(net_traffic)   # 替代原来的 WIFI 显示
    MEM=$(free | awk 'NR==2{printf "%.0f", $3*100/$2}')
    CPU=$(top -bn1 | grep "Cpu(s)" | sed "s/.*, *\([0-9.]*\)%* id.*/\1/" | awk '{printf "%.0f", 100 - $1}')
    DISK=$(df -h / | awk 'NR==2{gsub("%",""); print $5}')

    # 中文星期（24 小时制）
    weekday_num=$(date +%u)
    case "$weekday_num" in
        1) weekday_cn="星期一" ;;
        2) weekday_cn="星期二" ;;
        3) weekday_cn="星期三" ;;
        4) weekday_cn="星期四" ;;
        5) weekday_cn="星期五" ;;
        6) weekday_cn="星期六" ;;
        7) weekday_cn="星期日" ;;
        *) weekday_cn="$(date +%A)" ;;
    esac
    day=$(date +%-d)
    month=$(date +%-m)
    year=$(date +%Y)
    time24=$(date +%H:%M)
    DATE="$weekday_cn，${day}日 ${month}月 ${year}年 - ${time24}"

    CENTER=$(printf "%s" "$DATE")
    RIGHT=$(printf "   %1s%% |   %2s%% |   %2s%% | %s | %s " \
        "$DISK" "$MEM" "$CPU" "$BAT" "$NET")
    STATUS="$CENTER;$RIGHT"

    xsetroot -name "$STATUS"
    sleep 1
done
