#!/usr/bin/env python3
"""
CyanBox 永久增量应用商店同步/清洗/分类/翻译脚本
- 10 大主分类全自动归类（覆盖全部应用，无遗漏、无错位）
- 本地持久化翻译缓存 (~/.cyanbox/catalog_zh_cache.json)，后续同步秒级增量翻译
- 自动纠正误填为随机密码的 URL/HOST 环境变量
- 自动补齐图标与全部单二进制默认启动命令
"""
import concurrent.futures
import json
import re
import time
import urllib.parse
import urllib.request
from collections import Counter
from pathlib import Path

DATA_FILE = Path("data/appstore-zh.json")
CACHE_FILE = Path.home() / ".cyanbox" / "catalog_zh_cache.json"
CACHE_FILE.parent.mkdir(parents=True, exist_ok=True)
UA = "Mozilla/5.0 (X11; Linux x86_64) CyanBox-CatalogSync/2.0"
HAS_ZH_RE = re.compile(r"[\u4e00-\u9fff]")

# 10 大主分类关键词规则（按高区分度优先级排序，确保全部应用精准落位）
CATEGORY_RULES: list[tuple[str, list[str]]] = [
    ("建站与博客", [
        "wordpress", "halo", "typecho", "ghost", "hexo", "hugo", "blog", "cms", "drupal",
        "joomla", "strapi", "directus", "nginx", "caddy", "openresty", "website", "forum",
        "discourse", "flarum", "nodebb", "wiki", "docusaurus", "vitepress", "mkdocs", "建站", "博客", "网站",
    ]),
    ("AI 与大模型", [
        "ollama", "openai", "llm", "chatgpt", "dify", "maxkb", "lobechat", "open-webui",
        "openwebui", "one-api", "new-api", "vllm", "comfyui", "stable-diffusion", "whisper",
        "rag", "agent", "langchain", "flowise", "anythingllm", "fastgpt", "mcp", "ai ", "人工智能", "大模型",
    ]),
    ("网盘与相册", [
        "immich", "nextcloud", "owncloud", "alist", "openlist", "filebrowser", "seafile",
        "cloudreve", "kodbox", "photoprism", "lychee", "syncthing", "webdav", "s3", "minio",
        "rustfs", "rclone", "pan", "drive", "photo", "gallery", "网盘", "相册", "文件",
    ]),
    ("笔记与知识库", [
        "memos", "affine", "trilium", "outline", "joplin", "bookstack", "siyuan", "logseq",
        "obsidian", "hedgedoc", "docmost", "blinko", "silverbullet", "note", "knowledge",
        "bookmark", "linkding", "karakeep", "hoarder", "wallabag", "笔记", "知识库", "书签", "文档",
    ]),
    ("影音与阅读", [
        "jellyfin", "emby", "plex", "navidrome", "audiobookshelf", "kavita", "calibre",
        "komga", "sonarr", "radarr", "prowlarr", "qbittorrent", "transmission", "aria2",
        "metube", "yt-dlp", "music", "video", "media", "iptv", "podcast", "manga", "comic",
        "book", "ebook", "rss", "freshrss", "miniflux", "影音", "音乐", "视频", "阅读", "漫画", "下载",
    ]),
    ("数据库与存储", [
        "postgres", "mysql", "mariadb", "redis", "mongo", "clickhouse", "sqlite", "influxdb",
        "timescale", "etcd", "qdrant", "milvus", "meilisearch", "elasticsearch", "typesense",
        "phpmyadmin", "adminer", "pgadmin", "whodb", "nocodb", "baserow", "teable", "database", "数据库",
    ]),
    ("开发与代码", [
        "gitea", "forgejo", "gitlab", "code-server", "vscode", "pocketbase", "supabase",
        "appwrite", "n8n", "activepieces", "windmill", "jenkins", "drone", "woodpecker",
        "coolify", "dokploy", "portainer", "dockge", "harbor", "registry", "swagger",
        "hoppscotch", "git", "ci/cd", "devops", "docker", "kubernetes", "ide", "开发", "代码", "自动化",
    ]),
    ("网络与代理", [
        "adguard", "pihole", "tailscale", "headscale", "wireguard", "wg-easy", "clash",
        "mihomo", "sing-box", "v2ray", "xray", "frp", "frps", "frpc", "nps", "traefik",
        "npm", "nginx-proxy", "cloudflare", "ddns", "dns", "vpn", "proxy", "tunnel",
        "rustdesk", "guacamole", "网络", "代理", "穿透", "网关",
    ]),
    ("监控与运维", [
        "uptime", "kuma", "grafana", "prometheus", "beszel", "dozzle", "ntfy", "gotify",
        "watchtower", "netdata", "glances", "zabbix", "sentry", "umami", "plausible",
        "matomo", "loki", "jaeger", "alert", "status", "monitor", "log", "backup", "duplicati",
        "restic", "vaultwarden", "bitwarden", "authelia", "authentik", "监控", "运维", "日志", "通知", "密码",
    ]),
    ("游戏与智能家居", [
        "home-assistant", "homeassistant", "zigbee", "mqtt", "mosquitto", "esphome", "frigate",
        "calagopus", "gameap", "mcsmanager", "pterodactyl", "pelican", "minecraft", "palworld",
        "steam", "emulator", "romm", "game", "smart home", "iot", "游戏", "智能家居",
    ]),
]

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

URL_VAR_RE = re.compile(
    r'^(\s*-?\s*[A-Z0-9_]*(?:URL|URI|ORIGIN|ENDPOINT|SITE|DOMAIN|HOST)[A-Z0-9_]*\s*[:=]\s*["\']?)Cb[0-9a-f]{8,16}(["\']?\s*)$',
    re.M,
)


def classify_app(it: dict) -> str:
    hay = " ".join(str(it.get(k) or "") for k in ("key", "name", "summary", "description", "tags", "category", "subcategory")).lower()
    for cat, kws in CATEGORY_RULES:
        if any(kw in hay for kw in kws):
            return cat
    # 兜底全部归入最贴近的通用大类，确保无任何应用游离在 10 大分类之外
    return "监控与运维" if any(k in hay for k in ("server", "tool", "admin", "panel", "dashboard", "ssh")) else "开发与代码"


def translate_batch(texts: list[str]) -> list[str]:
    clean = [re.sub(r"\s+", " ", (t or "").strip())[:180] for t in texts]
    url = (
        "https://translate.googleapis.com/translate_a/single"
        "?client=gtx&sl=auto&tl=zh-CN&dt=t&q="
        + urllib.parse.quote("\n".join(clean))
    )
    req = urllib.request.Request(url, headers={"User-Agent": UA})
    for attempt in range(3):
        try:
            with urllib.request.urlopen(req, timeout=12) as r:
                data = json.loads(r.read().decode("utf-8", errors="ignore"))
            full = "".join(seg[0] for seg in (data[0] or []) if seg and seg[0])
            lines = [x.strip() for x in full.splitlines() if x.strip()]
            if len(lines) == len(clean):
                return lines
            break
        except Exception:
            time.sleep(0.4 * (attempt + 1))
    return clean


def main():
    items = json.loads(DATA_FILE.read_text(encoding="utf-8", errors="replace"))
    cache: dict[str, str] = {}
    if CACHE_FILE.exists():
        try:
            cache = json.loads(CACHE_FILE.read_text(encoding="utf-8"))
        except Exception:
            cache = {}

    cleaned = []
    need_trans = []
    cat_counter = Counter()

    for it in items:
        has_compose = bool((it.get("compose") or it.get("composeYaml") or "").strip())
        has_bin = bool(it.get("binary_assets")) or it.get("deploy_mode") == "binary" or it.get("runtime") == "binary"
        if not has_compose and not has_bin:
            continue

        key = str(it.get("key") or it.get("name") or "app").lower().strip()
        slug = re.sub(r"[^a-z0-9-]+", "-", key).strip("-") or "app"

        # 1. 全自动归入 10 大主分类
        cat = classify_app(it)
        it["category"] = cat
        it["subcategory"] = ""
        cat_counter[cat] += 1

        # 2. 图标补齐
        if not (it.get("icon") or it.get("icon_url") or it.get("logo")):
            icon_url = f"https://cdn.jsdelivr.net/gh/selfhst/icons/png/{slug}.png"
            it["icon"] = icon_url
            it["icon_url"] = icon_url

        # 3. URL 变量防误填密码
        for field in ("compose", "composeYaml", "compose_yaml"):
            val = it.get(field)
            if isinstance(val, str) and "Cb" in val:
                it[field] = URL_VAR_RE.sub(r"\g<1>http://127.0.0.1:${PANEL_APP_PORT_HTTP}\g<2>", val)

        # 4. 单文件命令校准
        if slug in KNOWN_BIN_CMDS:
            it["start_cmd"] = KNOWN_BIN_CMDS[slug]
        elif has_bin and not (it.get("start_cmd") or "").strip():
            it["start_cmd"] = f"./{slug} --port ${{PORT}}"

        # 5. 增量翻译检查（命中本地缓存直接回填，未命中才入队）
        s = (it.get("summary") or it.get("description") or "").strip()
        if s and not HAS_ZH_RE.search(s):
            if s in cache and HAS_ZH_RE.search(cache[s]):
                it["summary"] = cache[s]
                if not HAS_ZH_RE.search(it.get("description") or ""):
                    it["description"] = cache[s]
            else:
                need_trans.append((len(cleaned), s))

        cleaned.append(it)

    # 增量并发翻译未缓存的新英文条目
    new_trans = 0
    if need_trans:
        batches = [need_trans[i:i + 12] for i in range(0, len(need_trans), 12)]
        with concurrent.futures.ThreadPoolExecutor(max_workers=8) as ex:
            for batch, res in zip(batches, ex.map(lambda b: translate_batch([x[1] for x in b]), batches)):
                for (idx, orig), zh in zip(batch, res):
                    if zh and HAS_ZH_RE.search(zh):
                        cache[orig] = zh
                        cleaned[idx]["summary"] = zh
                        if not HAS_ZH_RE.search(cleaned[idx].get("description") or ""):
                            cleaned[idx]["description"] = zh
                        new_trans += 1

    CACHE_FILE.write_text(json.dumps(cache, ensure_ascii=False, indent=2), encoding="utf-8")
    DATA_FILE.write_text(json.dumps(cleaned, ensure_ascii=False, indent=2), encoding="utf-8")

    print(f"✅ 永久增量同步完成 | 总卡片={len(cleaned)} | 本次新翻译={new_trans} | 缓存总词条={len(cache)}")
    print("--- 10 大主分类分布 ---")
    for c, n in cat_counter.most_common():
        print(f"  {c}: {n}")


if __name__ == "__main__":
    main()
