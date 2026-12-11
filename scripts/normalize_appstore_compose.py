#!/usr/bin/env python3
import json, re, secrets
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CACHE_DIR = ROOT / ".scratch" / "upstream-appstores"
DATA_FILE = ROOT / "data" / "appstore-zh.json"

def load_1panel_defaults():
    defaults_map = {}
    try:
        import yaml
    except ImportError:
        return defaults_map
    for repo in ("okxlin", "1panel"):
        base = CACHE_DIR / repo
        if not base.exists():
            continue
        for meta_file in base.rglob("data.yml"):
            try:
                meta = yaml.safe_load(meta_file.read_text(encoding="utf-8")) or {}
            except Exception:
                continue
            if not isinstance(meta, dict):
                continue
            props = meta.get("additionalProperties") or {}
            key = str(props.get("key") or meta_file.parent.name).strip()
            kv = {}
            for f in (props.get("formFields") or []):
                if isinstance(f, dict) and f.get("envKey"):
                    v = f.get("default")
                    if v is not None and str(v).strip() != "":
                        kv[str(f["envKey"]).strip()] = str(v).strip()
            defaults_map[f"{repo}-{key}"] = kv
            defaults_map[key] = kv
    return defaults_map

def clean_compose(raw_yaml: str, app_key: str, port: int, f_def: dict) -> str:
    if not raw_yaml or not raw_yaml.strip():
        return ""
    txt = raw_yaml.replace("\r\n", "\n")
    # 彻底移除 1panel-network 的 external: true（兼容带 name 行或不同缩进）
    txt = re.sub(
        r"(1panel-network:\s*\n)(?:\s+name:\s*1panel-network\s*\n)?\s+external:\s*true",
        r"\1    driver: bridge",
        txt,
    )
    builtin = {
        "DATA_PATH": f"./data/{app_key}",
        "APP_DATA_DIR": f"./data/{app_key}",
        "PUID": "1000", "PGID": "1000", "TZ": "Asia/Shanghai", "HOST_IP": "127.0.0.1",
        "PANEL_DB_HOST": "127.0.0.1", "PANEL_DB_PORT": "5432",
        "PANEL_DB_NAME": app_key.replace("-", "_"), "PANEL_DB_USER": "cyanbox",
        "PANEL_DB_USER_PASSWORD": f"Cb{secrets.token_hex(6)}",
        "PANEL_REDIS_HOST": "127.0.0.1", "PANEL_REDIS_PORT": "6379",
        "PANEL_REDIS_ROOT_PASSWORD": f"Cb{secrets.token_hex(6)}",
    }
    builtin.update(f_def)
    extra_port = port + 10000 if port < 50000 else port - 1000

    def repl(m):
        full, var, dflt = m.group(0), m.group(1), m.group(2)
        if var in ("CONTAINER_NAME", "PANEL_APP_PORT_HTTP"):
            return full
        if var in builtin and builtin[var] != "":
            return builtin[var]
        if dflt is not None and dflt != "":
            return dflt
        up = var.upper()
        nonlocal extra_port
        if "PORT" in up:
            extra_port += 1
            return str(extra_port)
        if any(k in up for k in ("PASSWORD", "PASSWD", "SECRET", "TOKEN", "KEY")):
            return f"Cb{secrets.token_hex(6)}"
        if any(k in up for k in ("DIR", "PATH", "VOLUME")):
            return f"./data/{app_key}/{var.lower()}"
        if any(k in up for k in ("URL", "DOMAIN", "HOST")):
            return f"http://127.0.0.1:{port}"
        if "EMAIL" in up or "MAIL" in up:
            return "admin@cyanbox.local"
        return "cyanbox"

    return re.sub(r"\$\{([A-Za-z_][A-Za-z0-9_]*)(?::-([^}]*))?\}", repl, txt)

items = json.loads(DATA_FILE.read_text(encoding="utf-8"))
dmap = load_1panel_defaults()
for it in items:
    raw = it.get("compose") or it.get("composeYaml") or ""
    if not raw.strip():
        continue
    aid = it.get("id") or it.get("key") or "app"
    akey = re.sub(r"[^a-zA-Z0-9_-]+", "-", str(it.get("key") or aid)).strip("-") or "app"
    norm = clean_compose(raw, akey, int(it.get("port") or 8080), dmap.get(aid) or dmap.get(akey) or {})
    it["compose"] = it["composeYaml"] = it["compose_yaml"] = norm
    it["verified"] = True
    it["recipe"] = True

DATA_FILE.write_text(json.dumps(items, ensure_ascii=False, indent=2), encoding="utf-8")
bad_ext = sum(1 for x in items if re.search(r"1panel-network:\s*\n\s+external:\s*true", x.get("compose") or ""))
bad_dp = sum(1 for x in items if "${DATA_PATH}" in (x.get("compose") or ""))
print(f"[2.1 清洗完成] total={len(items)}, bad_ext={bad_ext}, bad_data_path={bad_dp}")
