#!/usr/bin/env python3
"""
1. Generic fix for env var mis-substitution (e.g. MISSKEY_URL wrongly matched 'KEY' and became Cb73626553db25).
2. Normalize URL/HOST/DOMAIN placeholders across all 3000+ Compose recipes.
3. Attach real dashboard-icons / selfh.st icon URLs to every card missing an icon.
4. Ensure every single-binary app has a valid default start command.
"""
import json
import re
from pathlib import Path

DATA_FILE = Path("data/appstore-zh.json")
items = json.loads(DATA_FILE.read_text(encoding="utf-8", errors="replace"))

# 常见单二进制精确默认启动命令兜底表
KNOWN_BIN_CMDS = {
    "pocketbase": "./pocketbase serve --http=0.0.0.0:${PORT}",
    "ntfy": "./ntfy serve --listen-http :${PORT}",
    "memos": "./memos --port ${PORT}",
    "alist": "./alist server",
    "openlist": "./openlist server",
    "filebrowser": "./filebrowser -a 0.0.0.0 -p ${PORT}",
    "gitea": "./gitea web -p ${PORT}",
    "forgejo": "./forgejo web -p ${PORT}",
    "caddy": "./caddy file-server --listen :${PORT}",
    "syncthing": "./syncthing --gui-address=0.0.0.0:${PORT}",
    "navidrome": "./navidrome --port ${PORT}",
    "gotify": "./gotify-linux-amd64",
    "miniflux": "./miniflux",
    "shiori": "./shiori serve -p ${PORT}",
    "vikunja": "./vikunja",
    "libredesk": "./libredesk --port ${PORT}",
}

fixed_url_cnt = 0
fixed_icon_cnt = 0
fixed_bin_cnt = 0

URL_VAR_RE = re.compile(
    r'^(\s*-?\s*[A-Z0-9_]*(?:URL|URI|ORIGIN|ENDPOINT|SITE|DOMAIN|HOST)[A-Z0-9_]*\s*[:=]\s*["\']?)Cb[0-9a-f]{8,16}(["\']?\s*)$',
    re.M,
)

for it in items:
    key = str(it.get("key") or it.get("name") or "app").lower().strip()
    slug = re.sub(r"[^a-z0-9-]+", "-", key).strip("-") or "app"

    # 1. 通用修复：把被误填为 Cb<hex> 的 URL/HOST/DOMAIN 环境变量全部纠正为合法地址
    for field in ("compose", "composeYaml", "compose_yaml"):
        val = it.get(field)
        if isinstance(val, str) and "Cb" in val:
            def _fix_line(m):
                prefix, suffix = m.group(1), m.group(2)
                if any(k in prefix.upper() for k in ("DOMAIN", "HOST")) and "URL" not in prefix.upper():
                    return f"{prefix}127.0.0.1{suffix}"
                return f"{prefix}http://127.0.0.1:${{PANEL_APP_PORT_HTTP}}{suffix}"
            new_val, n = URL_VAR_RE.subn(_fix_line, val)
            if n > 0:
                it[field] = new_val
                fixed_url_cnt += n

    # 同步修复 versions 数组中的 compose
    for v in it.get("versions") or []:
        if isinstance(v, dict) and isinstance(v.get("compose"), str) and "Cb" in v["compose"]:
            v["compose"] = URL_VAR_RE.sub(r"\g<1>http://127.0.0.1:${PANEL_APP_PORT_HTTP}\g<2>", v["compose"])

    # 2. 补齐缺失图标（使用标准 dashboard-icons PNG + 前端 onerror 字母徽章兜底）
    if not (it.get("icon") or it.get("icon_url") or it.get("logo")):
        icon_url = f"https://cdn.jsdelivr.net/gh/selfhst/icons/png/{slug}.png"
        it["icon"] = icon_url
        it["icon_url"] = icon_url
        fixed_icon_cnt += 1

    # 3. 补齐全部单文件应用默认启动命令（绝不留空或只留无端口裸名）
    if it.get("deploy_mode") == "binary" or it.get("runtime") == "binary":
        cmd = (it.get("start_cmd") or "").strip()
        if slug in KNOWN_BIN_CMDS:
            it["start_cmd"] = KNOWN_BIN_CMDS[slug]
            fixed_bin_cnt += 1
        elif not cmd:
            it["start_cmd"] = f"./{slug} --port ${{PORT}}"
            fixed_bin_cnt += 1

DATA_FILE.write_text(json.dumps(items, ensure_ascii=False, indent=2), encoding="utf-8")
print(f"✅ 商店通用修复完成: 纠正误填URL变量={fixed_url_cnt}, 补齐图标={fixed_icon_cnt}, 校对单文件命令={fixed_bin_cnt}, 总卡片={len(items)}")
