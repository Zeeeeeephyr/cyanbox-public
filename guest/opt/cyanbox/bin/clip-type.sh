#!/usr/bin/env bash
set -u

LOG_FILE="/tmp/clip-type.log"
PID_FILE="/tmp/clip-type.pid"
STOP_FLAG="/tmp/clip-type.stop"

log_info()  { echo "[$(date '+%Y-%m-%d %H:%M:%S')] [INFO ] $*" >> "$LOG_FILE"; }
log_warn()  { echo "[$(date '+%Y-%m-%d %H:%M:%S')] [WARN ] $*" >> "$LOG_FILE"; }
log_error() { echo "[$(date '+%Y-%m-%d %H:%M:%S')] [ERROR] $*" >> "$LOG_FILE"; }

cleanup() {
    rm -f "$PID_FILE" "$STOP_FLAG"
    exit ${1:-0}
}

trap 'log_warn "收到停止信号"; cleanup 0' TERM INT

if [[ -f "$PID_FILE" ]]; then
    old_pid=$(cat "$PID_FILE" 2>/dev/null)
    if [[ -n "$old_pid" ]] && kill -0 "$old_pid" 2>/dev/null; then
        exit 0
    else
        rm -f "$PID_FILE"
    fi
fi
echo $$ > "$PID_FILE"

CLIP_CONTENT=$(xclip -o -selection clipboard 2>/dev/null)
if [ -z "$CLIP_CONTENT" ]; then cleanup 0; fi

# 过滤掉 \r，保留 Tab(\11)、换行(\12)和英文/符号
CLIP_CONTENT=$(echo "$CLIP_CONTENT" | tr -d '\r' | tr -cd '\11\12\40-\176')

log_info "开始输入 (真人节奏版: 支持快速缩进 & 打错删除)..."
sleep 0.5
rm -f "$STOP_FLAG"

is_first=1

while IFS= read -r line; do
    if [ -f "$STOP_FLAG" ]; then cleanup 0; fi
    
    # ---------------- 换行操作核心 ----------------
    if [ "$is_first" -eq 0 ]; then
        xdotool key --clearmodifiers Escape
        sleep 0.2  
        
        xdotool key --clearmodifiers Return
        sleep 0.2  
        
        # 清理 Zed 的自动缩进和右括号
        xdotool key --clearmodifiers Home
        sleep 0.05
        xdotool key --clearmodifiers Shift+End
        sleep 0.05
        xdotool key --clearmodifiers Delete
        sleep 0.2  
    fi
    is_first=0

    # ---------------- 分离缩进与正文 ----------------
    indent=$(echo "$line" | sed -n 's/^\([[:space:]]*\).*/\1/p')
    content="${line#$indent}"

    # ---------------- 输入缩进 (像真人一样快速) ----------------
    if [ -n "$indent" ]; then
        if [[ "$indent" == *$'\t'* ]]; then
            # 如果原文本包含 Tab，按 Tab 键
            tabs=$(echo "$indent" | tr -cd '\11' | wc -c)
            for (( t=0; t<tabs; t++ )); do
                xdotool key --clearmodifiers Tab
                sleep 0.05
            done
        else
            # 如果是空格，采用极快的速度（30ms）连续输入，视觉上就是“唰”地一下缩进好了
            xdotool type --clearmodifiers --delay 30 -- "$indent"
            sleep 0.1
        fi
    fi

    # ---------------- 输入正文 (带拟人化打错) ----------------
    if [ -n "$content" ]; then
        len=${#content}
        for (( i=0; i<len; i+=5 )); do
            if [ -f "$STOP_FLAG" ]; then cleanup 0; fi
            
            chunk="${content:i:5}"
            
            # 【拟人化逻辑】：在行长大于 15 字符时，有 15% 概率触发打错
            if (( len > 15 )) && (( RANDOM % 100 < 15 )); then
                # 随机挑一个常见字母打错
                typo_chars=("a" "s" "d" "f" "j" "k" "l" "q" "w" "e" "r" "t" "y" "u")
                typo="${typo_chars[$RANDOM % 14]}"
                
                # 1. 敲出错误字符
                xdotool type --clearmodifiers --delay 120 -- "$typo"
                # 2. 发现打错，愣住 0.3~0.7 秒
                sleep 0.$((RANDOM % 4 + 3))
                # 3. 按退格键删除
                xdotool key --clearmodifiers BackSpace
                sleep 0.1
                # 4. 发个 Escape，防止错误字符触发了 Zed 的代码补全框挡住输入
                xdotool key --clearmodifiers Escape
                sleep 0.1
            fi

            # 正常输入当前块 (延迟保持 150ms，接近真实手速)
            xdotool type --clearmodifiers --delay 150 -- "$chunk"
            
            # 块间随机休息
            pause_time=$(awk "BEGIN {print ($((RANDOM % 20 + 10))) / 100}")
            sleep "$pause_time"
        done
    fi
done <<< "$CLIP_CONTENT"

xdotool key --clearmodifiers Escape
log_info "输入完成"
cleanup 0
