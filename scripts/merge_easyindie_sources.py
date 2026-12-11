#!/usr/bin/env python3
"""
Zero-Token EasyIndie & CapRover One-Click Compose Importer:
1. Fetches EasyIndie Glance listing (https://easyindie.app/glance) and its upstream
   CapRover v4 one-click catalog (https://oneclickapps.caprover.com/v4/list).
2. Downloads real CapRover app definitions (docker-compose format) in parallel,
   converts $$cap_* placeholders into CyanBox ${CONTAINER_NAME} & ${PANEL_APP_PORT_HTTP},
   and merges/deduplicates into data/appstore-zh.json.
"""
import concurrent.futures
import html as html_lib
import json
import re
import secrets
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DATA_FILE = ROOT / "data" / "appstore-zh.json"
LOG_FILE = Path("/tmp/easyindie_merge.log")
UA = "Mozilla/5.0 (X11; Linux x86_64) CyanBox-EasyIndie/1.0"

CAPROVER_BASE = "https://oneclickapps.caprover.com/v4"


def get_json(url: str, timeout: int = 12):
    req = urllib.request.Request(url, headers={"User-Agent": UA})
    with urllib.request.urlopen(req, timeout=timeout) as r:
        return json.loads(r.read().decode("utf-8", errors="ignore"))


def get_text(url: str, timeout: int = 12) -> str:
    req = urllib.request.Request(url, headers={"User-Agent": UA})
    with urllib.request.urlopen(req, timeout=timeout) as r:
        return r.read().decode("utf-8", errors="ignore")


def caprover_to_cyanbox_compose(app_name: str, app_def: dict) -> tuple[str, int]:
    """Convert CapRover v4 one-click YAML/JSON definition to standard CyanBox Compose YAML."""
    try:
        import yaml
    except ImportError:
        return "", 8080

    services = app_def.get("services") or {}
    if not isinstance(services, dict) or not services:
        return "", 8080

    # 构建 $$cap_* 默认变量映射
    var_defaults = {
        "cap_appname": "${CONTAINER_NAME}",
        "cap_root_domain": "cyanbox.local",
        "cap_tz": "Asia/Shanghai",
    }
    for v in (app_def.get("caproverOneClickApp") or {}).get("variables") or []:
        if not isinstance(v, dict):
            continue
        vid = str(v.get("id") or "").lstrip("$")
        dval = v.get("defaultValue")
        if vid:
            if dval is not None and str(dval).strip() != "":
                var_defaults[vid] = str(dval).strip()
            elif any(k in vid.lower() for k in ("pass", "secret", "token", "key")):
                var_defaults[vid] = f"Cb{secrets.token_hex(6)}"
            else:
                var_defaults[vid] = "cyanbox"

    def subst_vars(obj):
        if isinstance(obj, str):
            def repl(m):
                k = m.group(1)
                return var_defaults.get(k, f"Cb{secrets.token_hex(4)}" if "pass" in k.lower() else "cyanbox")
            return re.sub(r"\$\$?(cap_[A-Za-z0-9_]+)", repl, obj)
        if isinstance(obj, list):
            return [subst_vars(x) for x in obj]
        if isinstance(obj, dict):
            return {k: subst_vars(v) for k, v in obj.items()}
        return obj

    clean_services = subst_vars(services)
    instr = (app_def.get("caproverOneClickApp") or {}).get("instructions")
    start_obj = instr.get("start") if isinstance(instr, dict) else {}
    http_port = int((start_obj.get("containerHttpPort") if isinstance(start_obj, dict) else 80) or 80)

    first = True
    for svc_name, svc in clean_services.items():
        if not isinstance(svc, dict):
            continue
        # 清理 CapRover 专有字段
        svc.pop("caproverExtra", None)
        if first:
            svc["container_name"] = "${CONTAINER_NAME}"
            ports = svc.get("ports") or []
            if not ports:
                svc["ports"] = [f"${{PANEL_APP_PORT_HTTP}}:{http_port}"]
            else:
                # 将首条端口映射到 ${PANEL_APP_PORT_HTTP}
                p0 = str(ports[0])
                c_port = p0.split(":")[-1] if ":" in p0 else p0
                ports[0] = f"${{PANEL_APP_PORT_HTTP}}:{c_port}"
                svc["ports"] = ports
            first = False

    compose_obj = {"version": "3.8", "services": clean_services}
    if isinstance(app_def.get("volumes"), dict) and app_def["volumes"]:
        compose_obj["volumes"] = app_def["volumes"]

    return yaml.safe_dump(compose_obj, allow_unicode=True, sort_keys=False), http_port


def fetch_caprover_app(entry: dict) -> dict | None:
    name = str(entry.get("name") or "").strip()
    if not name:
        return None
    try:
        app_def = get_json(f"{CAPROVER_BASE}/apps/{name}", timeout=8)
    except Exception:
        return None
    compose_yaml, port = caprover_to_cyanbox_compose(name, app_def)
    if not compose_yaml:
        return None
    disp = str(entry.get("displayName") or name).strip()
    desc = str(entry.get("description") or f"EasyIndie / CapRover 一键应用 ({disp})").strip()
    return {
        "id": f"app-{name.lower()}",
        "key": name.lower(),
        "name": disp,
        "summary": desc,
        "description": desc,
        "category": "效率与实用工具",
        "subcategory": "EasyIndie 一键应用",
        "homepage_url": "https://easyindie.app/glance",
        "docs_url": "https://easyindie.app/glance",
        "source": "easyindie-caprover",
        "deploy_mode": "compose",
        "stack_tags": ["Docker/Compose", "EasyIndie精选", "CapRover一键"],
        "port": port,
        "compose": compose_yaml,
        "composeYaml": compose_yaml,
        "compose_yaml": compose_yaml,
        "verified": True,
        "recipe": True,
    }


def fetch_glance_directory() -> list[dict]:
    """Parse app titles & descriptions directly from https://easyindie.app/glance HTML."""
    try:
        html = get_text("https://easyindie.app/glance", timeout=12)
    except Exception:
        return []
    out = []
    # EasyIndie Glance 页面以列表/卡片展示应用名与简述
    for m in re.finditer(r'<(?:li|div|article)[^>]*>.*?<(?:a|strong|h[2-4])[^>]*>(.*?)</(?:a|strong|h[2-4])>(.*?)</(?:li|div|article)>', html, re.S):
        title = html_lib.unescape(re.sub(r"<[^>]+>", "", m.group(1))).strip()
        desc = html_lib.unescape(re.sub(r"<[^>]+>", " ", m.group(2))).strip()
        desc = re.sub(r"\s+", " ", desc)[:140]
        if not title or len(title) > 36 or len(title) < 2:
            continue
        if any(x in title.lower() for x in ("easyindie", "cloudron", "caprover", "yunohost", "about", "home", "glance")):
            continue
        slug = re.sub(r"[^a-z0-9]+", "-", title.lower()).strip("-")
        if slug:
            out.append({"key": slug, "name": title, "summary": desc or f"EasyIndie Glance 收录应用 ({title})"})
    return out


def main():
    existing = json.loads(DATA_FILE.read_text(encoding="utf-8"))
    by_key = {str(x.get("key") or "").lower(): x for x in existing}

    # 1. 拉取 CapRover 官方完整一键列表并并发转换 Compose
    cap_list_raw = get_json(f"{CAPROVER_BASE}/list", timeout=15)
    cap_apps = cap_list_raw.get("oneClickApps") or cap_list_raw if isinstance(cap_list_raw, dict) else cap_list_raw
    print(f"拉取到 CapRover/EasyIndie 一键候选 {len(cap_apps)} 个，正在并发转换标准 Compose...")

    converted = []
    with concurrent.futures.ThreadPoolExecutor(max_workers=20) as ex:
        for res in ex.map(fetch_caprover_app, cap_apps):
            if res:
                converted.append(res)

    # 2. 补充抓取 easyindie.app/glance 页面简介增强元数据
    glance_entries = fetch_glance_directory()
    glance_desc_map = {g["key"]: g["summary"] for g in glance_entries}

    added_new = 0
    merged_exist = 0
    for item in converted:
        k = item["key"]
        if k in glance_desc_map and len(glance_desc_map[k]) > 6:
            item["summary"] = glance_desc_map[k]
        if k not in by_key:
            item["versions"] = [{
                "version": "easyindie-latest",
                "deploy_mode": "compose",
                "port": item["port"],
                "compose": item["compose"],
                "source": "easyindie-caprover",
            }]
            by_key[k] = item
            added_new += 1
        else:
            card = by_key[k]
            card["stack_tags"] = list(dict.fromkeys((card.get("stack_tags") or []) + ["EasyIndie精选"]))
            vers = card.setdefault("versions", [])
            if not any(v.get("source") == "easyindie-caprover" for v in vers):
                vers.append({
                    "version": "easyindie-latest",
                    "deploy_mode": "compose",
                    "port": item["port"],
                    "compose": item["compose"],
                    "source": "easyindie-caprover",
                })
                merged_exist += 1

    final_list = list(by_key.values())
    DATA_FILE.write_text(json.dumps(final_list, ensure_ascii=False, indent=2), encoding="utf-8")

    report = "\n".join([
        f"✅ EasyIndie / CapRover 一键应用合并完成",
        f"CapRover 有效 Docker Compose 配方转换: {len(converted)} 个",
        f"EasyIndie Glance 页面简介匹配: {len(glance_entries)} 条",
        f"新增独立应用卡片: {added_new} 张",
        f"合并进已有卡片多版本下拉: {merged_exist} 条",
        f"当前商店去重后总卡片数: {len(final_list)}",
    ])
    LOG_FILE.write_text(report + "\n", encoding="utf-8")
    print(report)


if __name__ == "__main__":
    main()
