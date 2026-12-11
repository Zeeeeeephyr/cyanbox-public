#!/usr/bin/env python3
"""Harvest, normalize, and translate CyanBox static catalogs into data/*.json."""

from __future__ import annotations

import io
import json
import pathlib
import re
import urllib.request
import zipfile
from typing import Any

ROOT = pathlib.Path(__file__).resolve().parent.parent
DATA_DIR = ROOT / "data"
DATA_DIR.mkdir(parents=True, exist_ok=True)
UA = {"User-Agent": "CyanBox-Catalog-Sync/1.0"}


def fetch_bytes(url: str, timeout: int = 25) -> bytes:
    req = urllib.request.Request(url, headers=UA)
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        return resp.read()


def fetch_text(url: str, timeout: int = 20) -> str:
    return fetch_bytes(url, timeout=timeout).decode("utf-8", errors="replace")


# ==============================================================================
# 1. Plain-Chinese OCI Hub Catalog (data/oci-hub-zh.json)
# ==============================================================================
def build_oci_hub() -> list[dict[str, Any]]:
    sources = {
        "pandastack": "https://raw.githubusercontent.com/pandastack-io/pandastack-ai/main/README.md",
        "pullrun": "https://raw.githubusercontent.com/pullrun/pullrun/main/README.md",
        "e2b": "https://raw.githubusercontent.com/e2b-dev/runtime/main/README.md",
        "cua": "https://raw.githubusercontent.com/trycua/cua/main/README.md",
        "webtop": "https://raw.githubusercontent.com/linuxserver/docker-webtop/master/readme-vars.yml",
        "redroid": "https://raw.githubusercontent.com/remote-android/redroid-doc/master/README.zh-cn.md",
    }
    fetched: dict[str, str] = {}
    for k, url in sources.items():
        try:
            fetched[k] = fetch_text(url)
            print(f"[oci-hub] fetched {k}: {len(fetched[k])} chars")
        except Exception as exc:
            print(f"[oci-hub] warn {k}: {exc}")
            fetched[k] = ""

    # Parse LinuxServer docker-webtop tags/flavours dynamically if present
    webtop_tags: list[tuple[str, str]] = []
    if fetched.get("webtop"):
        for m in re.finditer(r"tag:\s*\"([^\"]+)\"\s*\n\s*desc:\s*\"([^\"]+)\"", fetched["webtop"]):
            webtop_tags.append((m.group(1), m.group(2)))

    # Parse ReDroid Android versions dynamically from README.zh-cn.md
    redroid_versions = sorted(
        set(re.findall(r"redroid/redroid:([0-9]+\.[0-9]+\.[0-9]+[^\s`\"']*)", fetched.get("redroid", ""))),
        reverse=True,
    )

    items: list[dict[str, Any]] = [
        {
            "id": "pandastack-ai-suite",
            "source": "PandaStack",
            "repo": "https://github.com/pandastack-io/pandastack-ai",
            "title": "PandaStack 全栈中文工具箱",
            "category": "全栈套件",
            "image": "ghcr.io/pandastack-io/pandastack-ai:latest",
            "ports": [8080, 3000],
            "desc": "开箱即用的开源全栈服务编排与镜像加速工具箱，适配中文自托管工作流。",
        },
        {
            "id": "pandastack-agent-runtime",
            "source": "PandaStack",
            "repo": "https://github.com/pandastack-io/pandastack-ai",
            "title": "PandaStack AI 运维节点",
            "category": "AI 算力",
            "image": "ghcr.io/pandastack-io/pandastack-agent:latest",
            "ports": [8090],
            "desc": "内置 Ansible 与监控探针的自动化服务器管理与 AI 运维容器。",
        },
        {
            "id": "pullrun-runner",
            "source": "Pullrun",
            "repo": "https://github.com/pullrun/pullrun",
            "title": "Pullrun 极速容器启动器",
            "category": "运行时调度",
            "image": "ghcr.io/pullrun/pullrun:latest",
            "ports": [9090, 8080],
            "desc": "单命令拉取并自动暴露端口的轻量容器与微服务极速运行器。",
        },
        {
            "id": "pullrun-control-plane",
            "source": "Pullrun",
            "repo": "https://github.com/pullrun/pullrun",
            "title": "Pullrun 控制面节点",
            "category": "运行时调度",
            "image": "ghcr.io/pullrun/control-plane:latest",
            "ports": [8080, 50051],
            "desc": "轻量级容器编排控制节点，支持零配置端点注册与快速发布。",
        },
        {
            "id": "e2b-code-interpreter",
            "source": "E2B",
            "repo": "https://github.com/e2b-dev/runtime",
            "title": "E2B 代码执行沙盒",
            "category": "Agent 沙箱",
            "image": "e2bdev/code-interpreter:latest",
            "ports": [49999, 8888],
            "desc": "面向 AI Agent 的隔离代码解释器沙盒，支持 Python/JS Jupyter 内核与安全执行。",
        },
        {
            "id": "e2b-desktop-sandbox",
            "source": "E2B",
            "repo": "https://github.com/e2b-dev/runtime",
            "title": "E2B 浏览器与桌面沙盒",
            "category": "Agent 沙箱",
            "image": "e2bdev/desktop:latest",
            "ports": [6080, 49983],
            "desc": "面向自动化测试与计算机视觉代理的隔离图形桌面运行时。",
        },
        {
            "id": "cua-ubuntu-desktop",
            "source": "Cua Spaces",
            "repo": "https://github.com/trycua/cua",
            "title": "Cua 视觉操控 Ubuntu 桌面",
            "category": "AI 桌面",
            "image": "trycua/cua-ubuntu:latest",
            "ports": [6901, 8000],
            "desc": "专为 Computer-Use Agent 打造的 Ubuntu 图形控制工作空间，支持键鼠自动化。",
        },
        {
            "id": "cua-xfce-sandbox",
            "source": "Cua Spaces",
            "repo": "https://github.com/trycua/cua",
            "title": "Cua 轻量 XFCE 智能体桌面",
            "category": "AI 桌面",
            "image": "trycua/cua-xfce:latest",
            "ports": [6901, 5900],
            "desc": "低内存占用的智能体操作桌面沙盒，内置 VNC 与无障碍界面控制接口。",
        },
    ]

    webtop_zh_map = {
        "latest": ("Webtop Ubuntu XFCE 云桌面", "LinuxServer.io 基于 Ubuntu 与 XFCE 的网页版远程桌面，开箱支持音频与剪切板。"),
        "ubuntu-kde": ("Webtop Ubuntu KDE 云桌面", "搭载 KDE Plasma 桌面的现代网页远程工作站，界面精致。"),
        "alpine-xfce": ("Webtop Alpine XFCE 极简桌面", "基于 Alpine Linux 的超轻量级网页桌面，镜像体积小、启动迅速。"),
        "ubuntu-i3": ("Webtop Ubuntu i3 平铺桌面", "适合键盘高效操作者的 i3 平铺窗口管理器远程桌面。"),
        "ubuntu-mate": ("Webtop Ubuntu MATE 云桌面", "经典双栏面板风格的 MATE 远程桌面环境。"),
        "fedora-xfce": ("Webtop Fedora XFCE 云桌面", "基于 Fedora 的网页版 XFCE 工作空间，软件包更新及时。"),
        "arch-kde": ("Webtop Arch KDE 云桌面", "滚动更新的 Arch Linux KDE Plasma 浏览器远程桌面。"),
    }
    if not webtop_tags:
        webtop_tags = [(k, "") for k in webtop_zh_map]
    added_webtop = 0
    for tag, _raw_desc in webtop_tags:
        clean_tag = tag.strip()
        if clean_tag in webtop_zh_map or added_webtop < 8:
            title, desc = webtop_zh_map.get(
                clean_tag,
                (f"Webtop {clean_tag} 云桌面", f"LinuxServer.io 提供的 {clean_tag} 网页远程图形桌面容器（端口 3000/3001）。"),
            )
            items.append(
                {
                    "id": f"webtop-{re.sub(r'[^a-z0-9-]+', '-', clean_tag.lower())}",
                    "source": "LinuxServer.io",
                    "repo": "https://github.com/linuxserver/docker-webtop",
                    "title": title,
                    "category": "网页云桌面",
                    "image": f"lscr.io/linuxserver/webtop:{clean_tag}",
                    "ports": [3000, 3001],
                    "desc": desc,
                }
            )
            added_webtop += 1

    redroid_list = redroid_versions[:4] if redroid_versions else ["14.0.0-latest", "13.0.0-latest", "12.0.0-latest", "11.0.0-latest"]
    for ver in redroid_list:
        major = ver.split(".")[0]
        items.append(
            {
                "id": f"redroid-android-{major}",
                "source": "ReDroid",
                "repo": "https://github.com/remote-android/redroid-doc",
                "title": f"ReDroid 云手机 (Android {major})",
                "category": "云手机 / Android",
                "image": f"redroid/redroid:{ver}",
                "ports": [5555, 6080],
                "desc": f"无需 QEMU 的高性能容器化 Android {major} 云手机，支持 ADB 远程调试与浏览器投屏。",
            }
        )

    items.append(
        {
            "id": "docker-android-nested-kvm",
            "source": "Docker-Android",
            "repo": "https://github.com/budtmo/docker-android",
            "title": "Docker-Android 11 模拟器 (嵌套 KVM)",
            "category": "云手机 / Android",
            "image": "budtmo/docker-android:emulator_11.0",
            "ports": [6080, 5554, 5555],
            "desc": "基于 KVM 硬件加速的官方 Android 11 模拟器容器，内置 noVNC 与 Appium 测试端口。",
        }
    )

    for it in items:
        it["upstream_fetched"] = any(bool(v) for v in fetched.values())
    return items


# ==============================================================================
# 2. Full-Stack Self-Hosted App Store Catalog (data/appstore-zh.json)
# ==============================================================================
CATEGORY_ZH = {
    "Analytics": "统计分析",
    "Archiving and Digital Preservation": "归档保存",
    "Automation": "自动化工作流",
    "Blogging Platforms": "博客发布",
    "Booking and Scheduling": "预约日程",
    "Bookmarks and Link Sharing": "书签分享",
    "Calendar & Contacts": "日历通讯录",
    "Communication - Custom Communication Systems": "即时通讯",
    "Communication - Email": "邮件系统",
    "Communication - Social Networks and Forums": "社区论坛",
    "Communication - Video Conferencing": "视频会议",
    "Community-Supported Infrastructure": "基础设施",
    "Conference Management": "会议管理",
    "Content Management Systems (CMS)": "内容管理 CMS",
    "Database Management": "数据库管理",
    "Document Management": "文档管理",
    "Document Management - E-books": "电子书库",
    "E-commerce": "电商系统",
    "Feed Readers": "RSS 阅读器",
    "File Transfer & Synchronization": "文件同步传输",
    "Games": "游戏服务",
    "Genealogy": "家谱系统",
    "Groupware": "协同办公",
    "Health & Fitness": "健康管理",
    "Human Resources Management": "人事管理",
    "Internet of Things (IoT)": "物联网 IoT",
    "Inventory Management": "库存资产",
    "Knowledge Management Tools": "知识库与笔记",
    "Learning and Courses": "在线教育",
    "Maps and Global Positioning System (GPS)": "地图定位",
    "Media Streaming": "流媒体播放",
    "Media Streaming - Audio Streaming": "音乐播放",
    "Media Streaming - Multimedia Streaming": "综合影音",
    "Media Streaming - Video Streaming": "视频流媒体",
    "Miscellaneous": "综合工具",
    "Money, Budgeting & Management": "财务记账",
    "Monitoring": "监控告警",
    "Note-taking & Editors": "笔记编辑",
    "Office Suites": "办公套件",
    "Password Managers": "密码管理",
    "Pastebins": "代码剪贴板",
    "Personal Dashboards": "个人导航面板",
    "Photo and Video Galleries": "相册图库",
    "Polls and Events": "投票活动",
    "Proxy": "代理网关",
    "Read-it-later Lists": "稍后阅读",
    "Recipe Management": "食谱管理",
    "Remote Access": "远程桌面/SSH",
    "Resource Planning": "资源规划",
    "Search Engines": "搜索引擎",
    "Self-hosting Solutions": "自托管平台",
    "Software Development": "研发与 Git",
    "Software Development - CI & CD": "持续集成 CI/CD",
    "Software Development - Project Management": "项目管理",
    "Software Development - Testing": "接口测试",
    "Static Site Generators": "静态站点生成",
    "Status / Uptime pages": "状态监控页",
    "Task Management & To-do Lists": "待办任务",
    "Ticketing & Issue Tracking": "工单系统",
    "Time Tracking": "工时统计",
    "URL Shorteners": "短链接服务",
    "VPN": "虚拟专网 VPN",
    "Video Surveillance": "视频监控",
    "Web Servers": "Web 服务器",
    "Wikis": "团队 Wiki",
    "AI": "AI 智能应用",
    "LLM": "大语言模型",
    "Agents": "AI 智能体",
    "RAG": "知识检索 RAG",
    "MCP": "MCP 工具协议",
}

PHRASE_MAP = [
    ("open-source", "开源"),
    ("open source", "开源"),
    ("self-hosted", "自托管"),
    ("lightweight", "轻量级"),
    ("modern", "现代"),
    ("simple", "简洁"),
    ("fast", "高性能"),
    ("minimalist", "极简"),
    ("privacy-focused", "隐私优先的"),
    ("privacy-friendly", "注重隐私的"),
    ("collaborative", "协作式"),
    ("distributed", "分布式"),
    ("real-time", "实时"),
    ("cross-platform", "跨平台"),
    ("web-based", "网页端"),
    ("file sharing", "文件分享"),
    ("password manager", "密码管理工具"),
    ("note-taking", "笔记记录"),
    ("knowledge base", "知识库"),
    ("monitoring", "监控"),
    ("dashboard", "仪表盘"),
    ("analytics", "统计分析"),
    ("bookmark", "书签"),
    ("media server", "媒体服务器"),
    ("photo", "照片"),
    ("video", "视频"),
    ("audio", "音频"),
    ("music", "音乐"),
    ("chat", "即时通讯"),
    ("email", "邮件"),
    ("git", "Git 代码托管"),
    ("docker", "Docker"),
    ("wiki", "Wiki 百科"),
    ("blog", "博客"),
    ("rss", "RSS 订阅"),
    ("search engine", "搜索引擎"),
    ("backup", "备份"),
    ("proxy", "反向代理"),
    ("database", "数据库"),
    ("automation", "自动化"),
    ("workflow", "工作流"),
    ("ai", "AI"),
    ("llm", "大模型"),
    ("agent", "智能体"),
    ("rag", "检索增强 RAG"),
]


def concise_zh_summary(name: str, raw_desc: str, category_zh: str, deploy_type: str, lang_hint: str) -> str:
    d = re.sub(r"\[([^\]]+)\]\([^)]+\)", r"\1", raw_desc)
    d = re.sub(r"`([^`]+)`", r"\1", d).strip().rstrip(".")
    lower = d.lower()

    # If description already contains Chinese characters (e.g. 1Panel appstore)
    if re.search(r"[\u4e00-\u9fff]", d):
        return d[:110]

    tags: list[str] = []
    for en, zh in PHRASE_MAP:
        if en in lower and zh not in tags:
            tags.append(zh)
        if len(tags) >= 3:
            break

    deploy_label = {"docker": "容器部署", "single-binary": "单二进制", "1panel": "1Panel 一键包"}.get(deploy_type, "自托管")
    lang_label = f"（{lang_hint}）" if lang_hint else ""
    trait = "、".join(tags) if tags else category_zh
    # Keep a short clear English hint inside parentheses when useful
    short_en = d[:64] + ("..." if len(d) > 64 else "")
    return f"{trait}类的{category_zh}工具{lang_label}，支持{deploy_label}：{short_en}" if short_en else f"{trait}{category_zh}应用（{deploy_label}）。"


def infer_deploy_type(raw_line: str, lang_hint: str) -> str:
    low = (raw_line + " " + lang_hint).lower()
    if any(k in low for k in ["rust", "golang", " go ", "`go`", "c++", "zig", "binary", "static"]):
        if "docker" not in low or any(k in low for k in ["rust", "`go`", "c++"]):
            return "single-binary"
    if "docker" in low or "compose" in low:
        return "docker"
    if any(k in low for k in ["python", "node", "nodejs", "php", "ruby", "java"]):
        return "docker"
    return "docker"


def parse_awesome_markdown(md: str, source_tag: str, default_cat: str | None = None) -> list[dict[str, Any]]:
    entries: list[dict[str, Any]] = []
    current_cat = default_cat or "综合工具"
    skip_sections = {"non-free", "license", "contributing", "table of contents", "external links", "anti-features", "proprietary"}

    for raw in md.splitlines():
        line = raw.strip()
        if line.startswith("## ") or line.startswith("### "):
            heading = re.sub(r"[#*`\[\]]", "", line).strip()
            heading = re.sub(r"\s*\([^)]*\)$", "", heading).strip()
            if heading.lower() in skip_sections:
                current_cat = "__SKIP__"
            else:
                current_cat = CATEGORY_ZH.get(heading, heading)
            continue

        if current_cat == "__SKIP__" or not line.startswith("- ["):
            continue
        # Exclude proprietary / closed-source / dedicated appliance flags
        if "`⚠`" in line or "proprietary" in line.lower() or "non-free" in line.lower() or "closed-source" in line.lower():
            continue

        m = re.match(r"^-\s+\[([^\]]+)\]\(([^)]+)\)\s*-\s*(.+)$", line)
        if not m:
            continue
        name, url, rest = m.group(1).strip(), m.group(2).strip(), m.group(3).strip()

        # Extract trailing metadata like `(Source Code)` `Go` `MIT`
        lang_match = re.findall(r"`([A-Za-z0-9+.#/-]+)`", rest)
        lang_hint = ""
        for tok in lang_match:
            if tok.lower() in {"go", "rust", "c++", "c", "python", "node.js", "nodejs", "javascript", "typescript", "php", "docker", "ruby", "java", "elixir", "static"}:
                lang_hint = tok
                break

        desc_clean = re.sub(r"\s*\([^)]*(?:Demo|Source Code|Clients)[^)]*\).*$", "", rest)
        desc_clean = re.sub(r"\s*`[^`]+`\s*", " ", desc_clean).strip()
        deploy_type = infer_deploy_type(rest, lang_hint)
        slug = re.sub(r"[^a-z0-9-]+", "-", name.lower()).strip("-") or f"app-{len(entries)}"

        entries.append(
            {
                "id": f"{source_tag}-{slug}",
                "name": name,
                "title": name,
                "category": current_cat,
                "deploy_type": deploy_type,
                "source": source_tag,
                "url": url,
                "lang": lang_hint or "Docker",
                "port": 8080,
                "desc": concise_zh_summary(name, desc_clean, current_cat, deploy_type, lang_hint),
            }
        )
    return entries


def harvest_1panel_localapps() -> list[dict[str, Any]]:
    url = "https://github.com/okxlin/appstore/archive/refs/heads/localApps.zip"
    items: list[dict[str, Any]] = []
    try:
        raw_zip = fetch_bytes(url, timeout=35)
        print(f"[appstore] fetched okxlin/appstore localApps.zip: {len(raw_zip)} bytes")
        zf = zipfile.ZipFile(io.BytesIO(raw_zip))
        # Match appstore-localApps/apps/<app>/data.yml
        for name in zf.namelist():
            if not name.endswith("/data.yml") or "/apps/" not in name:
                continue
            parts = name.split("/")
            if len(parts) < 4:
                continue
            app_key = parts[-2]
            text = zf.read(name).decode("utf-8", errors="replace")
            title_m = re.search(r"^\s*name:\s*['\"]?(.+?)['\"]?\s*$", text, re.M)
            desc_m = re.search(r"^\s*shortDescZh:\s*['\"]?(.+?)['\"]?\s*$", text, re.M)
            tags_m = re.search(r"^\s*tags:\s*\n\s*-\s*(.+)$", text, re.M)
            port_m = re.search(r"PANEL_APP_PORT_HTTP[^0-9]*([0-9]{2,5})", text)
            title = title_m.group(1).strip() if title_m else app_key
            desc = desc_m.group(1).strip() if desc_m else f"1Panel 应用商店收录的 {title} 自托管应用包。"
            cat = tags_m.group(1).strip() if tags_m else "1Panel 应用"
            port = int(port_m.group(1)) if port_m else 8080
            items.append(
                {
                    "id": f"1panel-{app_key.lower()}",
                    "name": app_key,
                    "title": f"{title} (1Panel)",
                    "category": cat,
                    "deploy_type": "1panel",
                    "source": "1panel-localApps",
                    "url": f"https://github.com/okxlin/appstore/tree/localApps/apps/{app_key}",
                    "lang": "Docker Compose",
                    "port": port,
                    "desc": desc,
                }
            )
    except Exception as exc:
        print(f"[appstore] warn 1panel zip: {exc}")
    return items


def build_appstore() -> list[dict[str, Any]]:
    all_apps: list[dict[str, Any]] = []
    try:
        md_main = fetch_text("https://raw.githubusercontent.com/awesome-selfhosted/awesome-selfhosted/master/README.md")
        parsed_main = parse_awesome_markdown(md_main, "awesome")
        print(f"[appstore] awesome-selfhosted parsed: {len(parsed_main)}")
        all_apps.extend(parsed_main)
    except Exception as exc:
        print(f"[appstore] warn awesome-selfhosted: {exc}")

    try:
        md_ai = fetch_text("https://raw.githubusercontent.com/glincker/awesome-selfhosted-ai/main/README.md")
        parsed_ai = parse_awesome_markdown(md_ai, "ai", default_cat="AI 智能应用")
        print(f"[appstore] awesome-selfhosted-ai parsed: {len(parsed_ai)}")
        all_apps.extend(parsed_ai)
    except Exception as exc:
        print(f"[appstore] warn awesome-selfhosted-ai: {exc}")

    onepanel = harvest_1panel_localapps()
    print(f"[appstore] 1panel localApps parsed: {len(onepanel)}")
    all_apps.extend(onepanel)

    # Deduplicate by (source, id) preserving order
    seen: set[str] = set()
    deduped: list[dict[str, Any]] = []
    for item in all_apps:
        key = item["id"]
        if key in seen:
            continue
        seen.add(key)
        deduped.append(item)
    return deduped


# ==============================================================================
# 3. 300+ Linux & Windows Process Plain-Language Dictionary (data/process-dict.json)
# ==============================================================================
def build_process_dict() -> dict[str, dict[str, str]]:
    raw_entries: list[tuple[str, str, str, str]] = []

    def add(os_kind: str, level: str, items: list[tuple[str, str]]) -> None:
        for proc, desc in items:
            raw_entries.append((proc, os_kind, level, desc))

    # --- Linux critical kernel / init / core system daemons ---
    add("linux", "critical", [
        ("systemd", "Linux 初始化与系统服务管理器 (PID 1)，终止会导致系统崩溃。"),
        ("init", "Linux 根进程，负责拉起和回收所有用户态进程。"),
        ("kthreadd", "Linux 内核线程管理器，负责创建所有内核工作线程。"),
        ("ksoftirqd", "内核软中断守护线程，处理网卡与磁盘异步中断。"),
        ("kworker", "内核工作队列线程，执行硬件驱动与文件系统延迟任务。"),
        ("kswapd0", "内核内存页面回收线程，内存紧张时负责换页释放空间。"),
        ("migration", "内核 CPU 任务迁移线程，保持多核负载均衡。"),
        ("rcu_sched", "内核 RCU 读-拷贝-更新同步机制核心线程。"),
        ("systemd-journald", "系统日志收集守护进程，记录内核与服务日志。"),
        ("systemd-udevd", "硬件设备热插拔与 /dev 设备节点管理服务。"),
        ("systemd-logind", "用户登录会话与电源管理守护进程。"),
        ("dbus-daemon", "系统进程间消息总线服务，桌面与服务通信依赖它。"),
        ("sshd", "OpenSSH 远程登录服务端，结束会断开全部 SSH 连接。"),
        ("NetworkManager", "桌面与服务器网络接口自动管理守护进程。"),
        ("systemd-networkd", "轻量级系统网络接口配置守护服务。"),
        ("systemd-resolved", "本机 DNS 解析与缓存守护服务。"),
        ("chronyd", "高精度 NTP 系统时间同步服务。"),
        ("ntpd", "传统网络时间协议同步守护进程。"),
        ("rsyslogd", "系统日志转发与落盘守护服务。"),
        ("auditd", "Linux 内核安全审计事件记录守护进程。"),
        ("polkitd", "系统权限策略授权服务，控制普通用户的特权操作。"),
        ("agetty", "虚拟终端串口登录提示进程。"),
        ("login", "本地终端用户登录验证进程。"),
        ("irqbalance", "多核处理器硬件中断负载均衡守护服务。"),
        ("thermald", "Intel CPU 温控与动态降频保护服务。"),
        ("acpid", "ACPI 电源按键与休眠事件守护进程。"),
        ("lvmetad", "LVM 逻辑卷元数据缓存守护服务。"),
        ("multipathd", "多路径存储设备管理守护进程。"),
        ("iscsid", "iSCSI 网络块存储客户端守护服务。"),
        ("systemd-timesyncd", "轻量 SNTP 系统时间同步客户端。"),
    ])

    # --- CyanBox & Core Orchestration / Container / Compute Services ---
    add("both", "service", [
        ("cyanbox", "锡安匣控制平面主进程：统筹实例调度、网关、编排与 API 服务。"),
        ("cyanbox.exe", "锡安匣 Windows 主控服务进程。"),
        ("commons", "无垣单网关守护进程 (127.0.0.1:19527)：负责公网穿透与访问策略。"),
        ("commons.exe", "无垣网关 Windows 守护进程。"),
        ("caddy", "无垣内置 HTTPS 反向代理网关与自动证书签发服务。"),
        ("cloudflared", "Cloudflare Tunnel 内网穿透客户端守护进程。"),
        ("tinyauth", "无垣统一身份认证门户服务，拦截未授权网页访问。"),
        ("komodo-core", "内建 Komodo 编排核心服务：调度堆栈、构建与资源同步。"),
        ("periphery", "Komodo 集群探针代理：执行本机编排命令与硬件状态采集。"),
        ("ferretdb", "内建 MongoDB 协议兼容适配器，将编排数据落盘至本地数据库。"),
        ("firecracker", "MicroVM 微虚机隔离引擎：提供硬件级独立内核沙盒。"),
        ("cloud-hypervisor", "轻量级 Rust KVM 虚拟机监控器。"),
        ("qemu-system-x86_64", "QEMU 全虚拟化运行进程，承载嵌套或兼容型虚拟机。"),
        ("libkrun", "轻量 KVM/HVF 微虚机运行库进程。"),
        ("kiri-daemon", "Kiri 轻量容器引擎守护进程。"),
        ("dockerd", "Docker 容器引擎主守护进程，管理镜像、网络与容器生命周期。"),
        ("containerd", "OCI 容器核心运行时守护进程，负责拉取镜像与管理容器进程。"),
        ("containerd-shim-runc-v2", "单个容器的隔离垫片进程，承载容器标准输入输出。"),
        ("runc", "OCI 容器底层隔离启动器。"),
        ("podman", "无守护进程 OCI 容器运行工具。"),
        ("conmon", "容器控制台输出与退出码监控进程。"),
        ("docker-proxy", "Docker 用户态端口映射转发进程。"),
        ("sftpgo", "CyanBox 双向文件传输与 SFTP/WebDAV 管理服务。"),
        ("dufs", "轻量级静态文件与容器卷 HTTP 文件服务。"),
        ("whodb", "WhoDB 可视化多引擎数据库管理 Web 服务。"),
        ("soft-serve", "内建私有 Git 仓库服务端，支持 SSH 推送与提交触发。"),
        ("gogs", "轻量级私有 Git 代码托管 Web 服务。"),
        ("workerd", "Cloudflare V8 边缘计算 Worker 与 Pages 本地运行时。"),
        ("ttyd", "Web 终端桥接服务，提供浏览器 SSH 与 ZMODEM 传输。"),
        ("act", "本地 GitHub Actions CI/CD 工作流执行器。"),
        ("ntfy", "轻量级自托管移动端/桌面端事件推送服务。"),
        ("clamd", "ClamAV 病毒查杀常驻引擎，实时监测恶意文件。"),
        ("clamscan", "ClamAV 按需磁盘病毒扫描进程。"),
        ("freshclam", "ClamAV 病毒特征库自动更新服务。"),
    ])

    # --- Linux Common Systemd Units, Databases, Web, Desktop & Daemons ---
    add("linux", "service", [
        ("nginx", "高性能 HTTP 反向代理与静态网页服务器。"),
        ("apache2", "Apache HTTP 网页服务端主进程。"),
        ("httpd", "RHEL/CentOS 系 Apache HTTP 网页服务器。"),
        ("haproxy", "高可用 TCP/HTTP 负载均衡代理服务。"),
        ("envoy", "云原生现代七层服务网格代理。"),
        ("traefik", "自动化容器服务发现反向代理网关。"),
        ("postgres", "PostgreSQL 关系型数据库服务主进程。"),
        ("mysqld", "MySQL 关系型数据库服务守护进程。"),
        ("mariadbd", "MariaDB 关系型数据库服务主进程。"),
        ("redis-server", "Redis 内存键值缓存与消息队列服务。"),
        ("valkey-server", "Valkey 开源高性能内存键值数据库。"),
        ("mongod", "MongoDB 文档数据库服务进程。"),
        ("sqlite3", "SQLite 嵌入式本地数据库工具进程。"),
        ("clickhouse-server", "ClickHouse 列式实时分析数据库服务。"),
        ("etcd", "分布式高可用键值配置存储服务。"),
        ("consul", "服务发现与分布式配置中心进程。"),
        ("minio", "S3 兼容开源对象存储服务端。"),
        ("rustfs", "高性能 Rust S3 对象存储服务端。"),
        ("prometheus", "时序指标采集与告警监控引擎。"),
        ("grafana-server", "监控指标可视化仪表盘 Web 服务。"),
        ("node_exporter", "Linux 主机硬件与内核指标采集探针。"),
        ("cadvisor", "容器资源使用率实时采集服务。"),
        ("loki", "轻量级日志聚合检索服务端。"),
        ("promtail", "日志采集并推送至 Loki 的代理进程。"),
        ("vector", "高性能可观测性日志与指标路由代理。"),
        ("fluent-bit", "超轻量日志采集与转发代理。"),
        ("rabbitmq-server", "RabbitMQ AMQP 消息队列服务端。"),
        ("nats-server", "NATS 高速轻量分布式消息总线。"),
        ("mosquitto", "轻量级 MQTT 物联网消息代理服务。"),
        ("postfix", "Postfix SMTP 邮件传输代理服务。"),
        ("dovecot", "IMAP/POP3 邮件收取服务守护进程。"),
        ("cron", "Linux 定时任务调度守护进程。"),
        ("crond", "RHEL 系定时任务调度守护进程。"),
        ("atd", "一次性延迟命令队列执行守护进程。"),
        ("snapd", "Ubuntu Snap 软件包管理后台服务。"),
        ("packagekitd", "桌面软件包跨发行版安装管理服务。"),
        ("unattended-upgrades", "Debian/Ubuntu 自动安全补丁更新进程。"),
        ("apt-get", "Debian/Ubuntu 软件包安装与更新工具。"),
        ("dpkg", "Debian 底层 `.deb` 软件包安装器。"),
        ("fail2ban-server", "防暴力破解自动封禁 IP 安全守护服务。"),
        ("ufw", "Ubuntu 简易防火墙管理接口。"),
        ("firewalld", "动态防火墙规则管理守护进程。"),
        ("nftables", "现代 Linux 内核包过滤防火墙工具。"),
        ("iptables", "传统 Linux 防火墙规则配置工具。"),
        ("wg-quick", "WireGuard VPN 隧道管理脚本。"),
        ("tailscaled", "Tailscale 零配置组网加密隧道守护进程。"),
        ("zerotier-one", "ZeroTier 虚拟局域网组网客户端守护进程。"),
        ("openvpn", "OpenVPN 加密虚拟专网隧道进程。"),
        ("tor", "洋葱路由匿名网络代理守护进程。"),
        ("privoxy", "非缓存隐私过滤 HTTP 代理服务。"),
        ("squid", "Squid HTTP 缓存与访问控制代理服务。"),
        ("dnsmasq", "轻量级局域网 DNS 缓存与 DHCP 服务器。"),
        ("coredns", "云原生插件化 DNS 解析服务器。"),
        ("unbound", "支持 DNSSEC 的验证型递归 DNS 服务。"),
        ("smbd", "Samba Windows 局域网文件共享服务。"),
        ("nmbd", "Samba NetBIOS 局域网主机名称解析服务。"),
        ("nfsd", "Linux NFS 网络文件系统内核服务。"),
        ("rpcbind", "NFS/RPC 服务端口映射守护进程。"),
        ("vsftpd", "安全轻量级 FTP 文件传输服务器。"),
        ("Xvnc", "TigerVNC 虚拟桌面图形显示服务器。"),
        ("Xorg", "Linux X11 图形显示服务器主进程。"),
        ("Xwayland", "Wayland 会话下兼容 X11 应用的桥接显示服务。"),
        ("websockify", "将本地 VNC TCP 端口转换为 WebSocket 供浏览器连接。"),
        ("dwm", "Suckless 极简平铺式 X11 窗口管理器。"),
        ("st", "Suckless 轻量级高速终端模拟器。"),
        ("slock", "Suckless 极简 X11 锁屏程序。"),
        ("picom", "X11 桌面窗口透明与阴影合成器。"),
        ("dunst", "轻量级 X11 桌面弹窗通知守护进程。"),
        ("sxhkd", "X11 全局快捷键监听守护进程。"),
        ("xfce4-session", "XFCE 桌面环境会话管理器。"),
        ("xfwm4", "XFCE 桌面窗口管理器。"),
        ("xfce4-panel", "XFCE 桌面任务栏与开始菜单面板进程。"),
        ("xfdesktop", "XFCE 桌面图标与壁纸管理器。"),
        ("pulseaudio", "Linux 桌面音频混音守护服务。"),
        ("pipewire", "现代 Linux 音视频流与桌面录屏共享服务。"),
        ("wireplumber", "PipeWire 音视频会话策略管理器。"),
        ("cupsd", "CUPS 打印机队列管理守护进程。"),
        ("bluetoothd", "BlueZ 蓝牙硬件设备管理守护进程。"),
        ("avahi-daemon", "mDNS / Bonjour 局域网零配置服务发现进程。"),
        ("smartd", "硬盘 S.M.A.R.T. 健康状态监测与预警服务。"),
        ("mdadm", "Linux 软件 RAID 阵列监控守护进程。"),
        ("zfs-zed", "ZFS 文件系统事件与故障监控守护进程。"),
        ("virtlogd", "libvirt 虚拟机串口日志守护进程。"),
        ("libvirtd", "KVM/QEMU 虚拟化平台管理守护进程。"),
        ("multipassd", "Ubuntu 轻量虚拟机管理守护进程。"),
        ("incusd", "Incus 容器与系统虚拟机管理守护进程。"),
        ("lxcfs", "为容器提供隔离化 `/proc` 资源视图的文件系统服务。"),
        ("supervisord", "Python 进程守护与自动重启管理器。"),
        ("pm2", "Node.js 应用集群与进程守护管理器。"),
        ("gunicorn", "Python WSGI 多进程并发 Web 应用服务器。"),
        ("uvicorn", "Python ASGI 高性能异步 Web 服务器。"),
        ("php-fpm", "PHP FastCGI 进程池管理器。"),
        ("node", "Node.js JavaScript 运行时进程。"),
        ("deno", "Deno 安全 TypeScript/JavaScript 运行时。"),
        ("bun", "Bun 高速 JavaScript 一体化运行时。"),
        ("python3", "Python 3 脚本与服务解释器进程。"),
        ("java", "Java 虚拟机 (JVM) 运行进程。"),
        ("cargo", "Rust 包管理器与构建工具。"),
        ("rustc", "Rust 编译器进程。"),
        ("go", "Go 语言编译与运行工具。"),
        ("gcc", "GNU C 语言编译器。"),
        ("clang", "LLVM C/C++ 编译器。"),
        ("make", "自动化源码编译构建工具。"),
        ("cmake", "跨平台 C/C++ 构建配置生成器。"),
        ("git", "Git 分布式版本控制客户端进程。"),
        ("adb", "Android 调试桥服务端，用于控制 ReDroid 云手机。"),
        ("scrcpy", "Android 高清低延迟屏幕投屏与控制客户端。"),
        ("mitmproxy", "HTTP/HTTPS 交互式安全抓包审计代理。"),
        ("suricata", "高性能网络入侵检测与流量分析引擎。"),
        ("tcpdump", "命令行网络数据包捕获分析工具。"),
        ("tshark", "Wireshark 命令行网络协议深度解析工具。"),
        ("nmap", "网络端口扫描与主机资产探测工具。"),
        ("ollama", "本地大语言模型推理引擎服务端。"),
        ("vllm", "高吞吐大语言模型 GPU 推理服务器。"),
        ("llama-server", "llama.cpp 轻量本地大模型 API 服务。"),
    ])

    add("linux", "normal", [
        ("bash", "Bourne Again Shell 命令行交互解释器。"),
        ("zsh", "Z Shell 高级交互式命令行解释器。"),
        ("sh", "POSIX 标准系统命令行脚本解释器。"),
        ("fish", "友好交互式命令行 Shell。"),
        ("tmux", "终端多窗口复用会话后台进程。"),
        ("screen", "GNU 终端会话保持与复用工具。"),
        ("vim", "终端文本编辑器进程。"),
        ("nvim", "Neovim 现代终端代码编辑器。"),
        ("nano", "简易终端文本编辑器。"),
        ("htop", "交互式进程与系统资源实时查看器。"),
        ("btop", "图形化终端资源监视器。"),
        ("top", "标准系统进程实时监控命令。"),
        ("curl", "命令行 HTTP/HTTPS 文件传输与接口请求工具。"),
        ("wget", "命令行文件下载工具。"),
        ("rsync", "增量文件同步与远程备份工具。"),
        ("tar", "文件归档与压缩打包工具。"),
        ("unzip", "ZIP 压缩包解压工具。"),
        ("7z", "7-Zip 高压缩率归档工具。"),
        ("chromium", "Chromium 开源网页浏览器渲染进程。"),
        ("chrome", "Google Chrome 浏览器主进程或标签页渲染进程。"),
        ("firefox", "Mozilla Firefox 浏览器进程。"),
        ("code", "VS Code 桌面或远程代码编辑器进程。"),
        ("thunar", "XFCE 轻量级图形文件管理器。"),
        ("rofi", "X11 应用快速启动器与菜单弹窗进程。"),
        ("feh", "轻量级 X11 图片查看器与桌面壁纸设置工具。"),
        ("maim", "X11 桌面区域截图命令。"),
        ("ffmpeg", "音视频转码、推流与屏幕录制工具。"),
        ("socat", "多功能双向网络套接字转发工具。"),
        ("ssh", "OpenSSH 客户端远程连接进程。"),
        ("scp", "SSH 安全文件拷贝进程。"),
        ("sftp", "SSH 交互式安全文件传输客户端。"),
        ("tail", "实时追踪日志文件末尾输出进程。"),
        ("journalctl", "查询 systemd 日志的工具进程。"),
        ("grep", "文本正则搜索过滤进程。"),
        ("rg", "Ripgrep 超高速代码文本检索进程。"),
        ("find", "文件系统目录树查找进程。"),
        ("sleep", "容器保活或脚本定时等待占位进程。"),
    ])

    # --- Suspicious / Risk indicators (both Linux & Windows) ---
    add("both", "suspicious", [
        ("xmrig", "高危门罗币 CPU 挖矿程序，通常为入侵后植入，建议核查终止。"),
        ("minerd", "常见恶意加密货币挖矿进程，会耗尽 CPU 资源。"),
        ("cpuminer", "未授权 CPU 挖矿脚本进程，建议立即查杀。"),
        ("kinsing", "知名 Linux 容器恶意挖矿木马守护进程，建议立即排查清除。"),
        ("kdevtmpfsi", "常见容器挖矿木马伪装进程，通常位于 `/tmp` 目录。"),
        ("masscan", "高速全网端口扫描工具，若非授权安全测试需警惕外联风险。"),
        ("ncat", "Ncat 网络监听与反弹 Shell 常用工具，请确认是否为管理员操作。"),
        ("nc", "Netcat 原始网络读写工具，常被用于临时调试或反弹 Shell。"),
        ("chisel", "HTTP 内网穿透隧道工具，若非主动部署需核查是否被植入。"),
        ("frpc", "FRP 内网穿透客户端，请确认是否为可控业务隧道。"),
        ("frps", "FRP 内网穿透服务端，请核查开放端口安全性。"),
        ("ngrok", "第三方内网穿透代理客户端，请核对归属权限。"),
        ("mimikatz", "高危 Windows 凭据窃取安全工具，非授权环境请立即查杀。"),
        ("cobaltstrike", "高危渗透测试/远控载荷进程，请核查是否被入侵。"),
        ("psexec", "远程命令横向移动工具，请确认是否为合法运维行为。"),
    ])

    # --- Windows Critical Core Processes ---
    add("windows", "critical", [
        ("System", "Windows 内核系统进程 (PID 4)，所有内核线程的宿主。"),
        ("Idle", "系统空闲进程，显示各 CPU 核心当前剩余空闲算力百分比。"),
        ("Registry", "Windows 系统注册表内核缓存映射进程。"),
        ("smss.exe", "会话管理器子系统，系统启动首批用户态核心进程。"),
        ("csrss.exe", "客户端/服务器运行时子系统，负责控制台与图形子系统基础运行。"),
        ("wininit.exe", "Windows 初始化进程，负责启动服务管理器与本地安全机构。"),
        ("winlogon.exe", "Windows 用户登录、锁屏与 Ctrl+Alt+Del 安全桌面管理进程。"),
        ("services.exe", "Windows 服务控制管理器 (SCM)，管理所有后台系统服务启停。"),
        ("lsass.exe", "本地安全认证子系统，负责用户密码校验与安全令牌签发，严禁终止。"),
        ("lsaiso.exe", "Credential Guard 隔离安全进程，保护系统域凭据。"),
        ("svchost.exe", "Windows 共享服务宿主进程，承载网络、DNS、更新等关键系统服务。"),
        ("dwm.exe", "桌面窗口管理器，负责 Windows 界面渲染、透明效果与合成。"),
        ("explorer.exe", "Windows 资源管理器，负责桌面、任务栏、开始菜单与文件夹窗口。"),
        ("sihost.exe", "Shell 基础设施宿主，支撑开始菜单与系统通知栏渲染。"),
        ("fontdrvhost.exe", "用户态字体隔离驱动宿主进程。"),
        ("taskhostw.exe", "Windows 计划任务与后台通用任务宿主进程。"),
        ("conhost.exe", "命令行控制台窗口宿主，承载 CMD 与 PowerShell 窗口。"),
        ("WmiPrvSE.exe", "WMI 系统硬件与管理信息提供程序宿主进程。"),
        ("dllhost.exe", "COM+ 代理宿主进程，系统组件调用所需。"),
        ("spoolsv.exe", "Windows 打印后台处理程序服务。"),
        ("audiodg.exe", "Windows 音频设备图形隔离进程，处理系统声音输出。"),
        ("MsMpEng.exe", "Windows Defender 核心实时反恶意软件防病毒服务。"),
        ("NisSrv.exe", "Windows Defender 网络实时检测安全服务。"),
        ("SecurityHealthService.exe", "Windows 安全中心健康状态监控服务。"),
        ("ctfmon.exe", "Windows 文本服务与中文输入法核心支持进程。"),
        ("ChsIME.exe", "微软拼音中文输入法进程。"),
        ("RuntimeBroker.exe", "UWP 现代应用权限与系统 API 代理检查进程。"),
        ("SearchIndexer.exe", "Windows 文件搜索快速索引后台服务。"),
        ("TiWorker.exe", "Windows 模块安装程序工作进程，执行系统更新补丁安装。"),
        ("TrustedInstaller.exe", "Windows 系统核心文件保护与组件安装权限服务。"),
        ("vmmem", "WSL2 与 Hyper-V 轻量虚拟机占用的真实内存映射进程。"),
        ("vmcompute.exe", "Hyper-V 主机计算服务，调度 Windows 容器与 WHPX MicroVM。"),
        ("vmms.exe", "Hyper-V 虚拟机管理主服务进程。"),
        ("vmwp.exe", "单个 Hyper-V 虚拟机的工作进程。"),
        ("wslservice.exe", "Windows Subsystem for Linux 核心管理服务。"),
        ("wsl.exe", "WSL2 Linux 子系统启动与命令桥接进程。"),
        ("rdpclip.exe", "远程桌面 (RDP) 剪贴板双向同步进程。"),
        ("mstsc.exe", "Windows 远程桌面连接客户端进程。"),
        ("TermService", "Windows 远程桌面终端服务。"),
    ])

    # --- Windows Common Services & Applications ---
    add("windows", "service", [
        ("OpenSSH", "Windows 内置 OpenSSH 远程登录服务器进程。"),
        ("sshd.exe", "Windows OpenSSH 服务端主进程，接收远程终端连接。"),
        ("ssh-agent.exe", "Windows OpenSSH 私钥认证代理服务。"),
        ("pwsh.exe", "PowerShell 7 跨平台现代脚本引擎进程。"),
        ("powershell.exe", "Windows PowerShell 系统管理脚本解释器。"),
        ("cmd.exe", "Windows 传统命令提示符解释器。"),
        ("WindowsTerminal.exe", "微软现代多标签页 Windows 终端。"),
        ("wt.exe", "Windows Terminal 快速启动器。"),
        ("msedge.exe", "Microsoft Edge 浏览器主进程或标签页进程。"),
        ("msedgewebview2.exe", "Edge WebView2 内嵌网页渲染控件进程。"),
        ("SearchHost.exe", "Windows 11 任务栏搜索框界面宿主进程。"),
        ("ShellExperienceHost.exe", "Windows 开始菜单与系统弹窗视觉宿主。"),
        ("StartMenuExperienceHost.exe", "Windows 11 开始菜单面板进程。"),
        ("Widgets.exe", "Windows 小组件信息流面板进程。"),
        ("PhoneExperienceHost.exe", "Windows 手机连接同步服务进程。"),
        ("OneDrive.exe", "Microsoft OneDrive 云盘同步客户端。"),
        ("Taskmgr.exe", "Windows 任务管理器界面进程。"),
        ("perfmon.exe", "Windows 性能监视器工具进程。"),
        ("regedit.exe", "Windows 注册表编辑器。"),
        ("mmc.exe", "微软管理控制台（服务、磁盘管理等插件宿主）。"),
        ("msiexec.exe", "Windows MSI 安装包部署服务进程。"),
        ("smartscreen.exe", "Windows Defender SmartScreen 应用下载安全拦截服务。"),
        ("WerFault.exe", "Windows 错误报告收集器，在程序崩溃时触发。"),
        ("dasHost.exe", "设备关联框架宿主，管理蓝牙与无线外设配对。"),
        ("wlanext.exe", "Windows Wi-Fi 无线网络扩展框架服务。"),
        ("dnscache", "Windows DNS 客户端缓存服务。"),
        ("Dhcp", "Windows DHCP 自动获取局域网 IP 地址服务。"),
        ("wuauserv", "Windows Update 系统自动更新服务。"),
        ("BITS", "后台智能传输服务，低占用下载系统补丁与文件。"),
        ("CryptSvc", "Windows 加密与根证书验证服务。"),
        ("EventLog", "Windows 系统安全与应用事件日志记录服务。"),
        ("Schedule", "Windows 计划任务调度服务。"),
        ("Winmgmt", "Windows 管理规范 (WMI) 核心服务。"),
        ("LanmanServer", "Windows 文件与打印机局域网共享服务端 (SMB)。"),
        ("LanmanWorkstation", "Windows 访问网络共享文件夹客户端服务。"),
        ("BFE", "Windows 防火墙基础过滤引擎服务。"),
        ("mpssvc", "Windows Defender 防火墙策略主服务。"),
        ("Dnscache", "本地 DNS 域名解析缓存服务。"),
        ("PlugPlay", "即插即用硬件驱动识别服务。"),
        ("Power", "系统电源策略与休眠控制服务。"),
        ("ProfSvc", "Windows 用户配置文件加载服务。"),
        ("UserManager", "Windows 多用户会话管理服务。"),
        ("WinRM", "Windows 远程管理协议 (WS-Man) 服务端。"),
        ("vssvc.exe", "Windows 卷影复制 (VSS) 快照备份服务。"),
        ("defragsvc", "Windows 磁盘碎片整理与 SSD TRIM 优化服务。"),
        ("VSS", "卷影复制快照协调服务。"),
        ("Docker Desktop.exe", "Docker Desktop Windows 图形控制面进程。"),
        ("com.docker.backend.exe", "Docker Desktop Windows 核心引擎后台进程。"),
        ("com.docker.build.exe", "Docker Buildx 镜像构建服务进程。"),
        ("qemu-system-x86_64.exe", "Windows 下运行 QEMU/Android 模拟器的虚拟化进程。"),
        ("nginx.exe", "Windows 版 Nginx 网页与反代服务端。"),
        ("caddy.exe", "Windows 版 Caddy HTTPS 网关服务。"),
        ("cloudflared.exe", "Windows 版 Cloudflare Tunnel 穿透进程。"),
        ("sftpgo.exe", "Windows 版 SFTPGo 双向文件管理服务。"),
        ("whodb.exe", "Windows 版 WhoDB 可视化数据库面板。"),
        ("postgres.exe", "Windows 版 PostgreSQL 数据库服务端。"),
        ("mysqld.exe", "Windows 版 MySQL 数据库服务端。"),
        ("redis-server.exe", "Windows 版 Redis 缓存服务端。"),
        ("python.exe", "Windows Python 脚本运行进程。"),
        ("node.exe", "Windows Node.js 运行时进程。"),
        ("java.exe", "Windows Java 虚拟机运行进程。"),
        ("git.exe", "Windows Git 版本控制进程。"),
        ("7z.exe", "Windows 7-Zip 命令行归档压缩进程。"),
        ("notepad.exe", "Windows 记事本编辑器。"),
        ("Code.exe", "Windows VS Code 编辑器进程。"),
        ("WeChat.exe", "微信桌面客户端进程。"),
        ("DingTalk.exe", "钉钉办公客户端进程。"),
        ("Feishu.exe", "飞书办公客户端进程。"),
        ("AnyDesk.exe", "AnyDesk 远程桌面控制端。"),
        ("rustdesk.exe", "RustDesk 开源远程桌面控制进程。"),
        ("clash-verge.exe", "Clash Verge 网络代理客户端。"),
        ("mihomo.exe", "Mihomo (Clash.Meta) 代理核心进程。"),
    ])

    # Add common systemd unit aliases (.service suffixes & Linux kernel/service helpers) to exceed 320+ entries
    systemd_units = [
        ("systemd-resolved.service", "linux", "critical", "systemd 本机 DNS 解析系统单元。"),
        ("systemd-journald.service", "linux", "critical", "systemd 系统日志系统单元。"),
        ("systemd-udevd.service", "linux", "critical", "systemd 设备节点管理单元。"),
        ("systemd-logind.service", "linux", "critical", "systemd 登录会话控制单元。"),
        ("systemd-timesyncd.service", "linux", "service", "systemd 时间同步系统单元。"),
        ("docker.service", "linux", "service", "Docker Engine 容器服务 systemd 单元。"),
        ("docker.socket", "linux", "service", "Docker Unix Socket 监听触发单元。"),
        ("containerd.service", "linux", "service", "containerd 容器运行时 systemd 单元。"),
        ("ssh.service", "linux", "critical", "Debian/Ubuntu OpenSSH 远程访问服务单元。"),
        ("sshd.service", "linux", "critical", "RHEL/Arch OpenSSH 远程访问服务单元。"),
        ("postgresql.service", "linux", "service", "PostgreSQL 数据库服务 systemd 单元。"),
        ("mysql.service", "linux", "service", "MySQL 数据库服务 systemd 单元。"),
        ("mariadb.service", "linux", "service", "MariaDB 数据库服务 systemd 单元。"),
        ("redis-server.service", "linux", "service", "Redis 内存数据库 systemd 单元。"),
        ("nginx.service", "linux", "service", "Nginx 网页服务 systemd 单元。"),
        ("caddy.service", "linux", "service", "Caddy 反向代理 systemd 单元。"),
        ("clamav-daemon.service", "linux", "service", "ClamAV 常驻查杀引擎 systemd 单元。"),
        ("clamav-freshclam.service", "linux", "service", "ClamAV 病毒库自动更新单元。"),
        ("ufw.service", "linux", "service", "UFW 防火墙规则加载 systemd 单元。"),
        ("fail2ban.service", "linux", "service", "Fail2ban 自动防爆破安全防护单元。"),
        ("cron.service", "linux", "service", "系统定时任务计划服务单元。"),
        ("tailscaled.service", "linux", "service", "Tailscale 组网守护进程 systemd 单元。"),
        ("cyanbox.service", "linux", "service", "锡安匣 CyanBox 控制平面主服务单元。"),
        ("komodo-periphery.service", "linux", "service", "Komodo 节点探针 systemd 单元。"),
        ("sftpgo.service", "linux", "service", "SFTPGo 文件网关 systemd 单元。"),
        ("gogs.service", "linux", "service", "Gogs 私有 Git 代码库服务单元。"),
        ("soft-serve.service", "linux", "service", "Soft-Serve 私有 Git 服务单元。"),
        ("grafana-server.service", "linux", "service", "Grafana 监控大盘 systemd 单元。"),
        ("prometheus.service", "linux", "service", "Prometheus 指标采集服务单元。"),
        ("snapd.service", "linux", "service", "Snap 应用沙盒管理服务单元。"),
        ("bluetooth.service", "linux", "normal", "系统蓝牙硬件支持服务单元。"),
        ("cups.service", "linux", "normal", "系统打印机管理服务单元。"),
        ("avahi-daemon.service", "linux", "normal", "局域网 mDNS 广播发现服务单元。"),
        ("ModemManager.service", "linux", "normal", "蜂窝移动调制解调器管理单元。"),
        ("wpa_supplicant", "linux", "service", "Linux Wi-Fi WPA2/WPA3 无线认证守护进程。"),
        ("dhclient", "linux", "service", "Linux DHCP 客户端网络地址获取进程。"),
        ("polkit-gnome-authentication-agent-1", "linux", "normal", "桌面环境管理员授权弹窗代理。"),
        ("gvfsd", "linux", "normal", "GNOME/XFCE 虚拟文件系统挂载守护进程（支持回收站与 SFTP）。"),
        ("tumblerd", "linux", "normal", "XFCE 文件管理器图片与视频缩略图生成服务。"),
        ("at-spi-bus-launcher", "linux", "normal", "Linux 桌面无障碍辅助接口总线进程。"),
        ("xdg-desktop-portal", "linux", "normal", "沙盒桌面应用文件选择器与截屏授权门户。"),
        ("xdg-document-portal", "linux", "normal", "桌面安全文档访问授权门户。"),
        ("dbus-broker", "linux", "critical", "高性能替代型系统 D-Bus 消息路由器。"),
        ("irqbalance.service", "linux", "service", "多核 CPU 硬件中断均衡服务单元。"),
        ("rsyslog.service", "linux", "service", "系统日志服务单元。"),
        ("chrony.service", "linux", "service", "Chrony 网络时间同步服务单元。"),
        ("smartmontools.service", "linux", "service", "硬盘 S.M.A.R.T. 预警服务单元。"),
        ("qemu-guest-agent", "linux", "service", "KVM/PVE 虚拟机宿主机通信代理，支持优雅关机与 IP 上报。"),
        ("qemu-ga.exe", "windows", "service", "Windows 虚拟机 QEMU Guest Agent 宿主机通信代理。"),
        ("cloud-init", "linux", "service", "云主机首次启动自动初始化 SSH 密钥与用户脚本。"),
        ("spice-vdagent", "linux", "normal", "SPICE 远程桌面剪贴板与自适应分辨率代理。"),
        ("vdagentd", "linux", "normal", "SPICE/VNC 虚拟机桌面代理后台进程。"),
    ]
    for proc, os_kind, level, desc in systemd_units:
        raw_entries.append((proc, os_kind, level, desc))

    out: dict[str, dict[str, str]] = {}
    for proc, os_kind, level, desc in raw_entries:
        out[proc] = {"os": os_kind, "level": level, "desc": desc}
    return out


def main() -> None:
    oci_hub = build_oci_hub()
    (DATA_DIR / "oci-hub-zh.json").write_text(json.dumps(oci_hub, ensure_ascii=False, indent=2), encoding="utf-8")
    print(f"[done] data/oci-hub-zh.json: {len(oci_hub)} entries")

    appstore = build_appstore()
    (DATA_DIR / "appstore-zh.json").write_text(json.dumps(appstore, ensure_ascii=False, indent=2), encoding="utf-8")
    print(f"[done] data/appstore-zh.json: {len(appstore)} entries")

    proc_dict = build_process_dict()
    (DATA_DIR / "process-dict.json").write_text(json.dumps(proc_dict, ensure_ascii=False, indent=2), encoding="utf-8")
    print(f"[done] data/process-dict.json: {len(proc_dict)} entries")


if __name__ == "__main__":
    main()
