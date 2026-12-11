#!/usr/bin/env python3
"""
Zero-Token App Store Catalog Rebuilder:
1. Fetches & merges apps from https://easyindie.app/glance + PocketBase star single-binary app.
2. Removes redundant infrastructure/meta entries (docker, docker-compose, docker-ce, etc.).
3. Deduplicates multi-version / multi-source apps into ONE card with a `versions` dropdown array.
4. Normalizes all 1Panel Compose YAMLs (no external 1panel-network, no empty ${DATA_PATH}).
5. Strips false '单文件/单二进制' tags from script languages & Docker-only items.
6. Classifies every app into beginner-friendly full-scenario categories & subcategories.
"""
import html as html_lib
import json
import re
import secrets
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DATA_FILE = ROOT / "data" / "appstore-zh.json"
LOG_FILE = Path("/tmp/appstore_rebuild.log")
UA = "Mozilla/5.0 (X11; Linux x86_64) CyanBox-Catalog/2.0"

# 基础设施已内置，直接剔除的冗余条目（精确/正则匹配）
INFRA_DROP_PATTERNS = [
    r"^docker[-_ ]?(compose|ce|ee|engine|cli|daemon|swarm|buildx|dind)?$",
    r"^compose[-_ ]?v?\d*",
    r"^portainer[-_ ]?agent$",
    r"^1panel[-_ ]?(agent|core)?$",
    r"^komodo[-_ ]?(core|periphery)?$",
]
SCRIPT_LANGS = {"Python", "Node.js", "PHP"}

# 全场景小白分类规则：(大类, 子类, 关键词)
SCENARIO_RULES = [
    ("AI 工作流", "大模型与对话", ["ollama", "open-webui", "lobechat", "chatgpt", "nextchat", "one-api", "new-api", "litellm", "vllm", "anythingllm", "dify", "fastgpt", "ragflow", "comfyui", "stable-diffusion", "facefusion", "whisper", "mcp", "agent", "ai", "llm"]),
    ("AI 工作流", "自动化与爬虫", ["n8n", "activepieces", "windmill", "huginn", "changedetection", "crawlab", "firecrawl", "browserless"]),
    ("生活影音", "影视与音乐", ["jellyfin", "emby", "plex", "navidrome", "audiobookshelf", "moviepilot", "nastool", "sonarr", "radarr", "bazarr", "jackett", "prowlarr", "qbittorrent", "transmission", "aria2", "metube", "yt-dlp", "iptv", "tv", "music", "video", "cinema", "bililive"]),
    ("生活影音", "相册与网盘", ["immich", "photoprism", "mt-photos", "alist", "openlist", "cloudreve", "nextcloud", "owncloud", "seafile", "kodbox", "filebrowser", "syncthing", "copyparty", "pan", "drive", "cloud", "photo"]),
    ("生活影音", "阅读与家居", ["calibre", "kavita", "komga", "freshrss", "miniflux", "ttrss", "homeassistant", "home-assistant", "mosquitto", "zigbee", "rss", "book", "manga", "comic", "reader"]),
    ("个人知识库", "笔记与文档", ["siyuan", "memos", "blinko", "trilium", "joplin", "outline", "bookstack", "wiki", "docmost", "affine", "appflowy", "logseq", "hedgedoc", "etherpad", "note", "knowledge", "markdown"]),
    ("个人知识库", "书签与密码", ["karakeep", "hoarder", "linkding", "linkwarden", "wallabag", "shiori", "vaultwarden", "bitwarden", "passbolt", "bookmark", "password", "vault"]),
    ("个人知识库", "导航与仪表盘", ["glance", "homepage", "homarr", "heimdall", "dashy", "sun-panel", "onelist", "flare", "nav", "dashboard", "startpage"]),
    ("全栈开发", "代码与 CI/CD", ["gitea", "forgejo", "gitlab", "soft-serve", "drone", "woodpecker", "jenkins", "act", "harbor", "registry", "verdaccio", "gogs", "git"]),
    ("全栈开发", "BaaS 与低代码", ["pocketbase", "supabase", "appwrite", "nocodb", "baserow", "directus", "strapi", "appsmith", "tooljet", "budibase", "lowcode", "headless"]),
    ("全栈开发", "开发工具与接口", ["code-server", "vscode", "hoppscotch", "swagger", "it-tools", "cyberchef", "excalidraw", "drawio", "penpot", "plantuml", "jupyter", "dev", "api", "json"]),
    ("建站运维", "博客与建站", ["wordpress", "halo", "ghost", "typecho", "hugo", "hexo", "drupal", "joomla", "flarum", "discourse", "misskey", "mastodon", "pleroma", "umami", "plausible", "matomo", "blog", "cms", "forum", "shop", "mail", "webmail"]),
    ("建站运维", "网关与内网穿透", ["nginx", "caddy", "traefik", "haproxy", "frp", "nps", "wireguard", "tailscale", "headscale", "easytier", "cloudflared", "adguard", "pihole", "coredns", "dns", "proxy", "vpn", "tunnel"]),
    ("建站运维", "监控与运维", ["uptime-kuma", "grafana", "prometheus", "beszel", "dozzle", "netdata", "nezha", "komari", "watchtower", "portainer", "dockge", "backup", "monitor", "log", "status"]),
    ("数据库与中间件", "关系与文档数据库", ["postgres", "postgresql", "mysql", "mariadb", "mongodb", "sqlite", "clickhouse", "tidb", "cockroach", "influxdb", "timescale", "whodb", "adminer", "phpmyadmin", "pgadmin"]),
    ("数据库与中间件", "缓存与消息队列", ["redis", "valkey", "dragonfly", "memcached", "rabbitmq", "kafka", "emqx", "nats", "minio", "rustfs", "s3", "elasticsearch", "meilisearch", "typesense", "qdrant", "milvus"]),
]


def fetch_easyindie_glance() -> list[dict]:
    """Best-effort parser for https://easyindie.app/glance (extracts deployable apps/widgets/links)."""
    url = "https://easyindie.app/glance"
    items = []
    try:
        req = urllib.request.Request(url, headers={"User-Agent": UA})
        with urllib.request.urlopen(req, timeout=12) as r:
            body = r.read().decode("utf-8", errors="ignore")
    except Exception as e:
        return [{"_fetch_err": str(e)}]

    # 1. 尝试提取嵌入的 Next.js / JSON 应用数据
    seen_slugs = set()
    for m in re.finditer(r'https://github\.com/([A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+)', body):
        repo = m.group(1).rstrip(".")
        slug = repo.split("/")[-1].lower()
        if slug in seen_slugs or len(slug) < 2:
            continue
        seen_slugs.add(slug)
        items.append({
            "id": f"easyindie-{slug}",
            "key": slug,
            "name": repo.split("/")[-1],
            "summary": f"来自 EasyIndie Glance 一键精选 ({repo})",
            "description": f"EasyIndie Glance 收录自托管项目：https://github.com/{repo}",
            "repo_url": f"https://github.com/{repo}",
            "homepage_url": url,
            "docs_url": f"https://github.com/{repo}#readme",
            "source": "easyindie-glance",
            "deploy_mode": "compose",
            "stack_tags": ["Docker/Compose", "EasyIndie精选"],
            "port": 8080,
            "compose": "",
            "verified": True,
        })

    # 2. 尝试解析页面中的卡片标题/链接（覆盖非 GitHub 链接项）
    for m in re.finditer(r'<a[^>]+href="(https?://[^"]+)"[^>]*>(.*?)</a>', body, re.S):
        href, raw_txt = m.group(1), re.sub(r"<[^>]+>", "", m.group(2))
        txt = html_lib.unescape(raw_txt).strip()
        if not txt or len(txt) > 40 or "easyindie" in href or "twitter" in href or "x.com" in href:
            continue
        slug = re.sub(r"[^a-z0-9]+", "-", txt.lower()).strip("-")
        if not slug or slug in seen_slugs or len(slug) < 2:
            continue
        seen_slugs.add(slug)
        items.append({
            "id": f"easyindie-{slug}",
            "key": slug,
            "name": txt,
            "summary": f"来自 EasyIndie Glance 一键推荐 ({txt})",
            "description": f"EasyIndie Glance 推荐应用：{href}",
            "homepage_url": href,
            "docs_url": href,
            "repo_url": href if "github.com" in href else "",
            "source": "easyindie-glance",
            "deploy_mode": "compose",
            "stack_tags": ["EasyIndie精选"],
            "port": 8080,
            "compose": "",
            "verified": True,
        })
    return items


def pocketbase_star_item() -> dict:
    return {
        "id": "singlebin-pocketbase",
        "key": "pocketbase",
        "name": "PocketBase",
        "summary": "Go 单文件全栈 BaaS（内置 SQLite、实时订阅、认证与可视化后台）",
        "description": "开箱即用的单二进制后端服务，无需 Docker 即可在 CyanBox 原生秒启。",
        "category": "全栈开发",
        "subcategory": "BaaS 与低代码",
        "homepage_url": "https://pocketbase.io",
        "docs_url": "https://pocketbase.io/docs/",
        "repo_url": "https://github.com/pocketbase/pocketbase",
        "source": "cyanbox-curated",
        "deploy_mode": "binary",
        "runtime": "binary",
        "stack_tags": ["单文件/单二进制", "Go", "明星推荐"],
        "port": 8091,
        "binary_assets": {
            "linux_amd64": "https://github.com/pocketbase/pocketbase/releases/latest",
            "linux_arm64": "https://github.com/pocketbase/pocketbase/releases/latest",
            "windows_amd64": "https://github.com/pocketbase/pocketbase/releases/latest",
        },
        "start_cmd": "./pocketbase serve --http=0.0.0.0:${PORT}",
        "cli_source": "official-docs",
        "verified": True,
        "recipe": True,
        "compose": "",
    }


def is_redundant_infra(key: str, name: str) -> bool:
    for s in (key.lower().strip(), name.lower().strip()):
        for pat in INFRA_DROP_PATTERNS:
            if re.match(pat, s):
                return True
    return False


def split_base_and_version(key: str, name: str, compose: str) -> tuple[str, str]:
    """Extract canonical app key and version tag (e.g. mysql-8.0 -> ('mysql', '8.0'))."""
    raw_k = re.sub(r"^(okxlin|1panel|casaos|runtipi|singlebin|easyindie)-", "", (key or name or "").lower().strip())
    # 提取末尾版本号如 -v2, -8.0, -16, -7.4, -lts, -alpine
    m = re.match(r"^([a-z][a-z0-9_-]{1,}?)[-_ ]?(v?\d+(?:\.\d+){0,2}(?:[-_](?:lts|alpine|slim|rc\d+))?)$", raw_k)
    base_key = m.group(1).rstrip("-_") if m else raw_k
    ver = m.group(2) if m else ""
    if not ver and compose:
        im = re.search(r"image:\s*[^\s:]+:([^\s\"']+)", compose)
        if im:
            ver = im.group(1)
    return (base_key or raw_k or "app", ver or "latest")


def clean_compose(raw: str, app_key: str, port: int) -> str:
    if not raw or not raw.strip():
        return ""
    txt = raw.replace("\r\n", "\n")
    txt = re.sub(r"(1panel-network:\s*\n)(?:\s+name:\s*1panel-network\s*\n)?\s+external:\s*true", r"\1    driver: bridge", txt)
    defaults = {
        "DATA_PATH": f"./data/{app_key}", "APP_DATA_DIR": f"./data/{app_key}",
        "PUID": "1000", "PGID": "1000", "TZ": "Asia/Shanghai", "HOST_IP": "127.0.0.1",
    }
    def repl(m):
        full, var, dflt = m.group(0), m.group(1), m.group(2)
        if var in ("CONTAINER_NAME", "PANEL_APP_PORT_HTTP"):
            return full
        if var in defaults:
            return defaults[var]
        if dflt:
            return dflt
        up = var.upper()
        if any(k in up for k in ("PASSWORD", "PASSWD", "SECRET", "TOKEN", "KEY")):
            return f"Cb{secrets.token_hex(6)}"
        if any(k in up for k in ("DIR", "PATH", "VOLUME")):
            return f"./data/{app_key}/{var.lower()}"
        if "PORT" in up:
            return str(port + 10000 if port < 50000 else port - 1000)
        return "cyanbox"
    return re.sub(r"\$\{([A-Za-z_][A-Za-z0-9_]*)(?::-([^}]*))?\}", repl, txt)


def classify_app(item: dict) -> tuple[str, str]:
    blob = " ".join([
        str(item.get("key", "")), str(item.get("name", "")),
        str(item.get("summary", "")), str(item.get("description", "")),
        str(item.get("category", "")), " ".join(item.get("stack_tags") or []),
    ]).lower()
    for cat, sub, kws in SCENARIO_RULES:
        if any(k in blob for k in kws):
            return cat, sub
    return "效率与实用工具", "综合应用"


def main():
    backup = Path("/tmp/appstore-zh.json.pre-rebuild.bak")
    backup.write_text(DATA_FILE.read_text(encoding="utf-8"), encoding="utf-8")

    raw_items = json.loads(DATA_FILE.read_text(encoding="utf-8"))
    glance_items = fetch_easyindie_glance()
    glance_err = ""
    if glance_items and "_fetch_err" in glance_items[0]:
        glance_err = glance_items[0]["_fetch_err"]
        glance_items = []

    all_items = [pocketbase_star_item()] + raw_items + glance_items

    dropped_infra = 0
    merged_dups = 0
    grouped: dict[str, dict] = {}

    for it in all_items:
        key = str(it.get("key") or it.get("id") or "").strip()
        name = str(it.get("name") or key).strip()
        if is_redundant_infra(key, name):
            dropped_infra += 1
            continue

        port = int(it.get("port") or 8080)
        raw_c = it.get("compose") or it.get("composeYaml") or ""
        norm_c = clean_compose(raw_c, re.sub(r"[^a-zA-Z0-9_-]+", "-", key) or "app", port) if raw_c.strip() else ""

        # 去伪单文件标签
        tags = list(it.get("stack_tags") or [])
        is_binary = (it.get("deploy_mode") == "binary" or it.get("runtime") == "binary")
        if not is_binary or any(t in SCRIPT_LANGS for t in tags):
            tags = [t for t in tags if t != "单文件/单二进制"]
            if norm_c and "Docker/Compose" not in tags:
                tags.insert(0, "Docker/Compose")
            it["deploy_mode"] = "binary" if is_binary else "compose"
        it["stack_tags"] = list(dict.fromkeys(tags))
        it["compose"] = it["composeYaml"] = it["compose_yaml"] = norm_c

        base_key, ver_tag = split_base_and_version(key, name, norm_c)
        ver_entry = {
            "version": ver_tag,
            "deploy_mode": it.get("deploy_mode", "compose"),
            "port": port,
            "compose": norm_c,
            "start_cmd": it.get("start_cmd", ""),
            "binary_assets": it.get("binary_assets") or {},
            "source": it.get("source") or "catalog",
        }

        if base_key not in grouped:
            cat, sub = classify_app(it)
            card = dict(it)
            card["id"] = f"app-{base_key}" if not is_binary else f"singlebin-{base_key}"
            card["key"] = base_key
            card["category"] = cat
            card["subcategory"] = sub
            card["versions"] = [ver_entry]
            grouped[base_key] = card
        else:
            merged_dups += 1
            card = grouped[base_key]
            # 若新条目带有效 compose 或 binary 而旧卡片没有，提升为主卡片内容
            if (is_binary and card.get("deploy_mode") != "binary") or (norm_c and not card.get("compose")):
                card["deploy_mode"] = it.get("deploy_mode", card.get("deploy_mode"))
                if norm_c:
                    card["compose"] = card["composeYaml"] = card["compose_yaml"] = norm_c
                if it.get("start_cmd"):
                    card["start_cmd"] = it["start_cmd"]
                    card["binary_assets"] = it.get("binary_assets") or {}
            # 合并标签
            card["stack_tags"] = list(dict.fromkeys((card.get("stack_tags") or []) + it["stack_tags"]))
            # 合并不同版本选项（同版本号且同模式去重）
            exists_v = any(v["version"] == ver_tag and v["deploy_mode"] == ver_entry["deploy_mode"] for v in card["versions"])
            if not exists_v:
                card["versions"].append(ver_entry)

    # 将明星推荐 & 单文件应用排在前列，其余按分类排序
    final_list = list(grouped.values())
    final_list.sort(key=lambda x: (0 if "明星推荐" in (x.get("stack_tags") or []) else (1 if x.get("deploy_mode") == "binary" else 2), x.get("category", ""), x.get("name", "").lower()))

    DATA_FILE.write_text(json.dumps(final_list, ensure_ascii=False, indent=2), encoding="utf-8")

    # 分类统计
    cat_counts: dict[str, int] = {}
    multi_ver_cnt = 0
    for c in final_list:
        cat_counts[c["category"]] = cat_counts.get(c["category"], 0) + 1
        if len(c.get("versions") or []) > 1:
            multi_ver_cnt += 1

    report = [
        f"✅ 应用商店全量清洗完成 (备份: {backup})",
        f"EasyIndie Glance 抓取: {len(glance_items)} 条" + (f" (提示: {glance_err})" if glance_err else ""),
        f"剔除 Docker/基础设施冗余条目: {dropped_infra}",
        f"多版本/多源重复合并入单卡片: {merged_dups} 条（含多版本下拉卡片 {multi_ver_cnt} 张）",
        f"最终去重后卡片总数: {len(final_list)}",
        "--- 全场景大类分布 ---",
    ] + [f"  {k}: {v}" for k, v in sorted(cat_counts.items(), key=lambda kv: -kv[1])]

    out = "\n".join(report)
    LOG_FILE.write_text(out + "\n", encoding="utf-8")
    print(out)
    print(f"详细日志: {LOG_FILE}")


if __name__ == "__main__":
    main()
