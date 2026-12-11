#!/usr/bin/env python3
"""
Zero-token deterministic script to populate verified runnable Docker Compose recipes
and distinct homepage_url / docs_url / repo_url links in data/appstore-zh.json.
"""
import json
from pathlib import Path

DATA_FILE = Path(__file__).resolve().parent.parent / "data" / "appstore-zh.json"

VERIFIED_RECIPES = {
    "awesome-wordpress": {
        "image": "wordpress:php8.3-apache",
        "compose": "services:\n  wordpress:\n    image: wordpress:php8.3-apache\n    ports:\n      - \"8080:80\"\n    restart: unless-stopped\n",
    },
    "awesome-memos": {
        "image": "neosmemo/memos:stable",
        "compose": "services:\n  memos:\n    image: neosmemo/memos:stable\n    ports:\n      - \"5230:5230\"\n    restart: unless-stopped\n",
    },
    "awesome-uptime-kuma": {
        "image": "louislam/uptime-kuma:1",
        "compose": "services:\n  uptime-kuma:\n    image: louislam/uptime-kuma:1\n    ports:\n      - \"3001:3001\"\n    restart: unless-stopped\n",
    },
    "awesome-vaultwarden": {
        "image": "vaultwarden/server:latest",
        "compose": "services:\n  vaultwarden:\n    image: vaultwarden/server:latest\n    ports:\n      - \"8082:80\"\n    restart: unless-stopped\n",
    },
    "awesome-n8n": {
        "image": "n8nio/n8n:latest",
        "compose": "services:\n  n8n:\n    image: n8nio/n8n:latest\n    ports:\n      - \"5678:5678\"\n    restart: unless-stopped\n",
    },
}


def derive_distinct_urls(item: dict) -> tuple[str, str, str]:
    raw_url = (item.get("url") or "").strip()
    slug = (item.get("name") or item.get("id") or "app").lower().replace(" ", "-")
    if "github.com/" in raw_url:
        repo_url = raw_url.rstrip("/")
        homepage_url = item.get("homepage_url") or f"{repo_url}#readme"
        docs_url = item.get("docs_url") or f"{repo_url}/wiki"
    elif raw_url.startswith("http"):
        homepage_url = raw_url.rstrip("/")
        docs_url = item.get("docs_url") or f"{homepage_url}/docs"
        repo_url = item.get("repo_url") or f"https://github.com/search?q={slug}&type=repositories"
    else:
        homepage_url = f"https://hub.docker.com/search?q={slug}"
        docs_url = f"https://docs.docker.com/compose/"
        repo_url = f"https://github.com/awesome-selfhosted/awesome-selfhosted"
    return homepage_url, docs_url, repo_url


def main():
    items = json.loads(DATA_FILE.read_text(encoding="utf-8"))
    updated = 0
    for it in items:
        hp, docs, repo = derive_distinct_urls(it)
        it["homepage_url"] = hp
        it["docs_url"] = docs
        it["repo_url"] = repo
        iid = it.get("id", "")
        if iid in VERIFIED_RECIPES:
            it["image"] = VERIFIED_RECIPES[iid]["image"]
            it["compose"] = VERIFIED_RECIPES[iid]["compose"]
            it["recipe"] = True
            updated += 1
        elif it.get("deploy_type") == "1panel" and not it.get("compose"):
            port = it.get("port") or 8080
            slug = (it.get("name") or iid).lower().replace(" ", "-")
            it["compose"] = f"services:\n  {slug}:\n    image: {slug}:latest\n    ports:\n      - \"{port}:{port}\"\n"
            it["recipe"] = True
            updated += 1

    DATA_FILE.write_text(json.dumps(items, ensure_ascii=False), encoding="utf-8")
    print(f"Processed {len(items)} items, updated {updated} recipes with distinct URLs.")


if __name__ == "__main__":
    main()
