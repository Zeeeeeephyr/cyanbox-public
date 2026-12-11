#!/usr/bin/env bash
# clip-type-stop.sh — 停止 clip-type.sh 的键入过程

LOG_FILE="/tmp/clip-type.log"
PID_FILE="/tmp/clip-type.pid"
STOP_FLAG="/tmp/clip-type.stop"

log_info() { echo "[$(date '+%Y-%m-%d %H:%M:%S')] [INFO ] $*" >> "$LOG_FILE"; }
log_warn() { echo "[$(date '+%Y-%m-%d %H:%M:%S')] [WARN ] $*" >> "$LOG_FILE"; }

touch "$STOP_FLAG"

if [[ -f "$PID_FILE" ]]; then
    pid=$(cat "$PID_FILE" 2>/dev/null)
    if [[ -n "$pid" ]] && kill -0 "$pid" 2>/dev/null; then
        kill -TERM "$pid" 2>/dev/null
        log_info "已向 PID $pid 发送停止信号"
    else
        log_warn "PID 文件存在但进程 $pid 不存在"
    fi
else
    log_warn "未找到运行中的 clip-type 进程"
fi
