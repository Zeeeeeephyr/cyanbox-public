#!/bin/bash
# ~/.local/bin/record_screen.sh - Intel GPU 硬件加速 + 系统音频录制版
# 仅录制桌面系统播放音，不收录麦克风输入

OUTDIR="$HOME/Videos/screen_recordings"
RECORDING_MARKER="$HOME/.cache/screen_recording_current"

# 创建必要目录
mkdir -p "$OUTDIR"
mkdir -p "$(dirname "$RECORDING_MARKER")"

if pgrep -x "ffmpeg" > /dev/null; then
    # 停止录制
    pkill -INT ffmpeg
    
    # 读取真实录制文件路径，修正通知显示的文件名
    if [ -f "$RECORDING_MARKER" ]; then
        SAVED_FILE=$(cat "$RECORDING_MARKER")
        rm -f "$RECORDING_MARKER"
        notify-send "录制已停止" "已保存为: $(basename "$SAVED_FILE")"
    else
        notify-send "录制已停止" "录制已结束"
    fi
else
    # 生成带时间戳的录制文件名
    FILENAME="$OUTDIR/rec_$(date +%Y-%m-%d_%H-%M-%S).mp4"
    echo "$FILENAME" > "$RECORDING_MARKER"

    # 自动获取默认音频输出的 monitor 源（仅录制系统声音，不包含麦克风）
    # 兼容 PulseAudio 与 PipeWire 两种主流桌面音频服务
    DEFAULT_SINK=$(pactl get-default-sink 2>/dev/null)
    if [ -z "$DEFAULT_SINK" ]; then
        notify-send "录制启动失败" "无法检测到音频输出设备，请检查音频服务"
        rm -f "$RECORDING_MARKER"
        exit 1
    fi
    AUDIO_SOURCE="${DEFAULT_SINK}.monitor"

    # 启动录制：VAAPI 硬件编码 + 系统音频
    ffmpeg -video_size 1920x1080 -framerate 60 -f x11grab -i :0.0 \
           -f pulse -i "$AUDIO_SOURCE" \
           -map 0:v -map 1:a \
           -c:v h264_vaapi -vaapi_device /dev/dri/renderD128 \
           -vf 'format=nv12,hwupload' \
           -global_quality 23 -speed 2 \
           -c:a aac -b:a 192k \
           -async 1 -vsync 1 \
           "$FILENAME" &
    
    notify-send "录制已启动" "硬件加速 60fps + 系统音频录制"
fi
