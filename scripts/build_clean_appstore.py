#!/usr/bin/env python3
"""
Deduplicated App Store builder with:
1. Real Chinese descriptions (native zh from okxlin/1Panel + concurrent translation for English-only entries, zero fake boilerplate).
2. Clear deployment & tech-stack tags: Docker/Compose, 单文件/单二进制, Go, Rust, C/C++, Python, Node.js, PHP.
3. Priority deduplication: okxlin -> 1panel -> casaos -> runtipi -> awesome-selfhosted.
"""
import concurrent.futures
import json
import re
import shutil
import urllib.parse
import urllib.request
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parent.parent
CACHE_DIR = ROOT / ".scratch" / "upstream-appstores"
ZH_CACHE_FILE = ROOT / ".scratch" / "zh_desc_cache.json"
ICON_DIR = ROOT / "cyanbox" / "assets" / "app-icons"
DATA_FILE = ROOT / "data" / "appstore-zh.json"


def norm_key(s: str) -> str:
    return re.sub(r"[^a-z0-9]+", "", (s or "").lower())


def norm_repo(url: str) -> str:
    m = re.search(r"github\.com/([^/]+/[^/#?]+)", (url or "").lower())
    return m.group(1).removesuffix(".git") if m else ""


def has_chinese(text: str) -> bool:
    return bool(re.search(r"[\u4e00-\u9fff]", text or ""))


def translate_en_to_zh(text: str) -> str:
    text = (text or "").strip()
    if not text or has_chinese(text):
        return text
    q = urllib.parse.quote(text)
    url = f"https://translate.googleapis.com/translate_a/single?client=gtx&sl=en&tl=zh-CN&dt=t&q={q}"
    try:
        req = urllib.request.Request(url, headers={"User-Agent": "Mozilla/5.0"})
        with urllib.request.urlopen(req, timeout=8) as resp:
            data = json.loads(resp.read().decode("utf-8"))
            translated = "".join(seg[0] for seg in data[0] if seg and seg[0]).strip()
            return translated or text
    except Exception:
        return text


def copy_icon(src_path: Path | None, slug: str) -> str:
    if not src_path or not src_path.exists():
        return ""
    ext = src_path.suffix.lower() or ".png"
    safe_slug = re.sub(r"[^a-zA-Z0-9._-]+", "-", slug)
    dst = ICON_DIR / f"{safe_slug}{ext}"
    shutil.copy2(src_path, dst)
    return f"./assets/app-icons/{safe_slug}{ext}"


def extract_port(compose_text: str) -> int:
    m = re.search(r'["\']?(?:\$\{PANEL_APP_PORT_HTTP\}|(\d{2,5})):(\d{2,5})["\']?', compose_text or "")
    if m and m.group(1):
        return int(m.group(1))
    if m and m.group(2):
        return int(m.group(2))
    return 8080


def normalize_links(hp: str, docs: str, repo: str, fallback_name: str) -> tuple[str, str, str]:
    hp, docs, repo = (hp or "").strip(), (docs or "").strip(), (repo or "").strip()
    if not hp and repo:
        hp = repo
    if not repo and hp:
        repo = hp
    if not docs or docs in (hp, repo):
        if "github.com/" in repo:
            docs = f"{repo.rstrip('/')}#readme"
        elif hp.startswith("http"):
            docs = f"{hp.rstrip('/')}/docs"
        else:
            docs = "https://docs.docker.com/compose/"
    if not hp:
        slug = re.sub(r"[^a-z0-9-]+", "-", fallback_name.lower()).strip("-") or "app"
        hp = f"https://hub.docker.com/search?q={slug}"
    if not repo:
        repo = hp
    return hp, docs, repo


def load_awesome_platforms() -> dict[str, list[str]]:
    """Build lookup map from awesome-selfhosted-data so every app gets accurate language/runtime tags."""
    sw_dir = CACHE_DIR / "awesome" / "software"
    plat_map: dict[str, list[str]] = {}
    if not sw_dir.exists():
        return plat_map
    for yml_file in sw_dir.glob("*.yml"):
        try:
            sw = yaml.safe_load(yml_file.read_text(encoding="utf-8")) or {}
        except Exception:
            continue
        plats = [str(p).strip() for p in (sw.get("platforms") or [])]
        name = str(sw.get("name") or yml_file.stem).strip()
        repo = norm_repo(sw.get("source_code_url") or "")
        for k in (norm_key(name), norm_key(yml_file.stem), repo):
            if k:
                plat_map[k] = plats
    return plat_map


def classify_tags(has_compose: bool, platforms: list[str], compose_txt: str = "", summary: str = "") -> list[str]:
    tags: list[str] = []
    p_low = {p.lower() for p in platforms}
    blob = f"{compose_txt} {summary}".lower()

    if has_compose or "docker" in p_low:
        tags.append("Docker/Compose")
    if "go" in p_low or "golang" in blob:
        tags.append("Go")
    if "rust" in p_low:
        tags.append("Rust")
    if "c" in p_low or "c++" in p_low:
        tags.append("C/C++")
    if any(x in p_low for x in ("go", "rust", "c", "c++")):
        tags.append("单文件/单二进制")
    if "python" in p_low or "django" in blob or "fastapi" in blob or "flask" in blob:
        tags.append("Python")
    if "nodejs" in p_low or "node.js" in p_low or "node:" in blob or "nextjs" in blob:
        tags.append("Node.js")
    if "php" in p_low or "laravel" in blob or "wordpress" in blob:
        tags.append("PHP")

    if not tags:
        tags.append("Docker/Compose" if has_compose else "Web 应用")
    return tags


class Deduplicator:
    def __init__(self):
        self.seen_names: set[str] = set()
        self.seen_repos: set[str] = set()
        self.items: list[dict] = []

    def try_add(self, item: dict) -> bool:
        k1 = norm_key(item.get("key", ""))
        k2 = norm_key(item.get("name", ""))
        rp = norm_repo(item.get("repo_url", "")) or norm_repo(item.get("homepage_url", ""))
        if (k1 and k1 in self.seen_names) or (k2 and k2 in self.seen_names) or (rp and rp in self.seen_repos):
            return False
        if k1:
            self.seen_names.add(k1)
        if k2:
            self.seen_names.add(k2)
        if rp:
            self.seen_repos.add(rp)
        self.items.append(item)
        return True


def collect_1panel_tree(dedup: Deduplicator, repo_key: str, prefix: str, plat_map: dict[str, list[str]]) -> int:
    base_dir = CACHE_DIR / repo_key
    added = 0
    if not base_dir.exists():
        return added

    for meta_file in sorted(base_dir.rglob("data.yml")):
        app_dir = meta_file.parent
        try:
            meta = yaml.safe_load(meta_file.read_text(encoding="utf-8")) or {}
        except Exception:
            continue
        if not isinstance(meta, dict):
            continue

        props = meta.get("additionalProperties") or {}
        key = str(props.get("key") or app_dir.name).strip()
        if not key:
            continue

        ver_dirs = sorted(
            [d for d in app_dir.iterdir() if d.is_dir() and (d / "docker-compose.yml").exists()],
            key=lambda p: p.name,
        )
        compose_txt = ver_dirs[-1].joinpath("docker-compose.yml").read_text(encoding="utf-8", errors="replace") if ver_dirs else ""
        if not compose_txt.strip() and (app_dir / "docker-compose.yml").exists():
            compose_txt = (app_dir / "docker-compose.yml").read_text(encoding="utf-8", errors="replace")

        logo_src = next((app_dir / f"logo.{ext}" for ext in ("png", "svg", "jpg", "jpeg", "webp") if (app_dir / f"logo.{ext}").exists()), None)
        slug = f"{prefix}-{key}"
        icon_url = copy_icon(logo_src, slug)

        name = str(meta.get("name") or key).strip()
        hp, docs, repo = normalize_links(props.get("website"), props.get("document"), props.get("github"), name)
        tags = meta.get("tags") or []
        category = str(tags[0]).strip() if tags else "常用应用"

        # 提取真实描述（优先原生中文 shortDescZh）
        raw_desc = str(
            props.get("shortDescZh")
            or meta.get("title")
            or meta.get("description")
            or props.get("shortDescEn")
            or ""
        ).strip()

        plats = plat_map.get(norm_repo(repo)) or plat_map.get(norm_key(key)) or plat_map.get(norm_key(name)) or []
        stack_tags = classify_tags(bool(compose_txt.strip()), plats, compose_txt, raw_desc)

        item = {
            "id": slug,
            "key": key,
            "name": name,
            "category": category,
            "stack_tags": stack_tags,
            "primary_tag": stack_tags[0],
            "deploy_type": "compose" if compose_txt.strip() else "info",
            "summary": raw_desc,
            "homepage_url": hp,
            "docs_url": docs,
            "repo_url": repo,
            "icon": icon_url,
            "port": extract_port(compose_txt),
            "compose": compose_txt,
            "composeYaml": compose_txt,
            "compose_yaml": compose_txt,
            "recipe": bool(compose_txt.strip()),
            "verified": bool(compose_txt.strip()),
        }
        if dedup.try_add(item):
            added += 1
    return added


def collect_casaos(dedup: Deduplicator, plat_map: dict[str, list[str]]) -> int:
    apps_root = CACHE_DIR / "casaos" / "Apps"
    added = 0
    if not apps_root.exists():
        return added

    for app_dir in sorted(apps_root.iterdir()):
        comp_file = app_dir / "docker-compose.yml"
        if not app_dir.is_dir() or not comp_file.exists():
            continue
        compose_txt = comp_file.read_text(encoding="utf-8", errors="replace")
        try:
            comp = yaml.safe_load(compose_txt) or {}
        except Exception:
            comp = {}
        xc = comp.get("x-casaos") or {}
        title_map = xc.get("title") or {}
        tag_map = xc.get("tagline") or {}
        desc_map = xc.get("description") or {}
        name = str(title_map.get("zh_cn") or title_map.get("en_us") or app_dir.name).strip()
        slug = f"casaos-{app_dir.name.lower()}"

        icon_src = next((app_dir / f for f in ("icon.svg", "icon.png", "logo.png") if (app_dir / f).exists()), None)
        icon_url = copy_icon(icon_src, slug)
        dev = str(xc.get("developer") or "").strip()
        repo = dev if dev.startswith("http") else f"https://github.com/IceWhaleTech/CasaOS-AppStore/tree/main/Apps/{app_dir.name}"
        hp, docs, repo = normalize_links(repo, "", repo, name)

        raw_desc = str(
            tag_map.get("zh_cn")
            or desc_map.get("zh_cn")
            or tag_map.get("en_us")
            or desc_map.get("en_us")
            or ""
        ).strip()
        plats = plat_map.get(norm_repo(repo)) or plat_map.get(norm_key(app_dir.name)) or plat_map.get(norm_key(name)) or []
        stack_tags = classify_tags(True, plats, compose_txt, raw_desc)

        item = {
            "id": slug,
            "key": app_dir.name.lower(),
            "name": name,
            "category": str(xc.get("category") or "Docker 应用").strip(),
            "stack_tags": stack_tags,
            "primary_tag": stack_tags[0],
            "deploy_type": "compose",
            "summary": raw_desc,
            "homepage_url": hp,
            "docs_url": docs,
            "repo_url": repo,
            "icon": icon_url,
            "port": int(xc.get("port_map") or extract_port(compose_txt)),
            "compose": compose_txt,
            "composeYaml": compose_txt,
            "compose_yaml": compose_txt,
            "recipe": True,
            "verified": True,
        }
        if dedup.try_add(item):
            added += 1
    return added


def collect_runtipi(dedup: Deduplicator, plat_map: dict[str, list[str]]) -> int:
    apps_root = CACHE_DIR / "runtipi" / "apps"
    added = 0
    if not apps_root.exists():
        return added

    for app_dir in sorted(apps_root.iterdir()):
        cfg_file = app_dir / "config.json"
        comp_file = app_dir / "docker-compose.yml"
        if not app_dir.is_dir() or not cfg_file.exists() or not comp_file.exists():
            continue
        try:
            cfg = json.loads(cfg_file.read_text(encoding="utf-8"))
        except Exception:
            continue
        compose_txt = comp_file.read_text(encoding="utf-8", errors="replace")
        key = str(cfg.get("id") or app_dir.name).strip()
        name = str(cfg.get("name") or app_dir.name).strip()
        slug = f"tipi-{key}"

        icon_src = next((app_dir / "metadata" / f for f in ("logo.jpg", "logo.png", "logo.svg") if (app_dir / "metadata" / f).exists()), None)
        icon_url = copy_icon(icon_src, slug)
        hp, docs, repo = normalize_links(cfg.get("website"), "", cfg.get("source"), name)
        raw_desc = str(cfg.get("short_desc") or cfg.get("description") or "").strip()

        plats = plat_map.get(norm_repo(repo)) or plat_map.get(norm_key(key)) or plat_map.get(norm_key(name)) or []
        stack_tags = classify_tags(True, plats, compose_txt, raw_desc)

        item = {
            "id": slug,
            "key": key,
            "name": name,
            "category": str((cfg.get("categories") or ["Utilities"])[0]).strip(),
            "stack_tags": stack_tags,
            "primary_tag": stack_tags[0],
            "deploy_type": "compose",
            "summary": raw_desc,
            "homepage_url": hp,
            "docs_url": docs,
            "repo_url": repo,
            "icon": icon_url,
            "port": int(cfg.get("port") or extract_port(compose_txt)),
            "compose": compose_txt,
            "composeYaml": compose_txt,
            "compose_yaml": compose_txt,
            "recipe": True,
            "verified": True,
        }
        if dedup.try_add(item):
            added += 1
    return added


def collect_awesome(dedup: Deduplicator) -> int:
    sw_dir = CACHE_DIR / "awesome" / "software"
    added = 0
    if not sw_dir.exists():
        return added

    for yml_file in sorted(sw_dir.glob("*.yml")):
        try:
            sw = yaml.safe_load(yml_file.read_text(encoding="utf-8")) or {}
        except Exception:
            continue
        name = str(sw.get("name") or yml_file.stem).strip()
        hp, docs, repo = normalize_links(sw.get("website_url"), "", sw.get("source_code_url"), name)
        plats = [str(p).strip() for p in (sw.get("platforms") or [])]
        raw_desc = str(sw.get("description") or "").strip()
        stack_tags = classify_tags("docker" in {p.lower() for p in plats}, plats, "", raw_desc)

        icon = ""
        m = re.search(r"github\.com/([^/]+)/", repo)
        if m:
            icon = f"https://github.com/{m.group(1)}.png?size=64"
        elif hp.startswith("http"):
            dom = urllib.parse.urlparse(hp).netloc
            if dom:
                icon = f"https://www.google.com/s2/favicons?domain={dom}&sz=64"

        item = {
            "id": f"awesome-{yml_file.stem}",
            "key": yml_file.stem,
            "name": name,
            "category": str((sw.get("tags") or ["Self-Hosted"])[0]).strip(),
            "stack_tags": stack_tags,
            "primary_tag": stack_tags[0],
            "deploy_type": "info",
            "summary": raw_desc,
            "homepage_url": hp,
            "docs_url": docs,
            "repo_url": repo,
            "icon": icon,
            "port": 8080,
            "compose": "",
            "composeYaml": "",
            "compose_yaml": "",
            "recipe": False,
            "verified": False,
        }
        if dedup.try_add(item):
            added += 1
    return added


def enrich_chinese_descriptions(items: list[dict]):
    zh_cache: dict[str, str] = {}
    if ZH_CACHE_FILE.exists():
        try:
            zh_cache = json.loads(ZH_CACHE_FILE.read_text(encoding="utf-8"))
        except Exception:
            zh_cache = {}

    to_translate = []
    for it in items:
        s = (it.get("summary") or "").strip()
        if s and not has_chinese(s) and s not in zh_cache:
            to_translate.append(s)

    unique_en = list(dict.fromkeys(to_translate))
    if unique_en:
        print(f"正在并发翻译 {len(unique_en)} 条英文官方简介为通顺中文...")
        with concurrent.futures.ThreadPoolExecutor(max_workers=16) as ex:
            future_map = {ex.submit(translate_en_to_zh, txt): txt for txt in unique_en}
            for i, fut in enumerate(concurrent.futures.as_completed(future_map), 1):
                src = future_map[fut]
                zh_cache[src] = fut.result()
                if i % 200 == 0:
                    print(f"  已翻译 {i}/{len(unique_en)} ...")
        ZH_CACHE_FILE.parent.mkdir(parents=True, exist_ok=True)
        ZH_CACHE_FILE.write_text(json.dumps(zh_cache, ensure_ascii=False, indent=2), encoding="utf-8")

    for it in items:
        s = (it.get("summary") or "").strip()
        if s and not has_chinese(s) and s in zh_cache:
            s = zh_cache[s]
        it["summary"] = s
        it["description"] = s
        it["desc"] = s


def main():
    ICON_DIR.mkdir(parents=True, exist_ok=True)
    plat_map = load_awesome_platforms()
    dedup = Deduplicator()

    collect_1panel_tree(dedup, "okxlin", "okxlin", plat_map)
    collect_1panel_tree(dedup, "1panel", "1panel", plat_map)
    collect_casaos(dedup, plat_map)
    collect_runtipi(dedup, plat_map)
    collect_awesome(dedup)

    enrich_chinese_descriptions(dedup.items)

    DATA_FILE.parent.mkdir(parents=True, exist_ok=True)
    DATA_FILE.write_text(json.dumps(dedup.items, ensure_ascii=False, indent=2), encoding="utf-8")

    from collections import Counter
    tag_counter = Counter(t for it in dedup.items for t in it.get("stack_tags", []))
    print("\n================ 数据与技术栈标签整理完成 ================")
    print(f"总计去重应用: {len(dedup.items)} 条 | 可一键 Compose 部署: {sum(1 for x in dedup.items if x['verified'])} 条")
    for tag, cnt in tag_counter.most_common():
        print(f"  - 标签 [{tag}]: {cnt} 个")


if __name__ == "__main__":
    main()
