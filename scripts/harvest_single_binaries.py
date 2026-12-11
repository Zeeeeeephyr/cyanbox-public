#!/usr/bin/env python3
"""
Zero-Token Single-Binary App Harvester & CLI Extractor:
1. Strips false '单文件/单二进制' tags from Python/Node.js/PHP & Docker-only 1Panel apps.
2. Clones awesome-selfhosted/awesome-selfhosted-data, filters true compiled languages (Go/Rust/C/C++).
3. Verifies actual GitHub Release Linux/Windows binary assets (no API rate-limit hit).
4. Deterministically extracts real CLI start commands & ports from upstream Dockerfile (ENTRYPOINT/CMD/EXPOSE)
   or systemd (*.service ExecStart=). Zero guessing, zero LLM tokens.
"""
import concurrent.futures
import json
import os
import re
import subprocess
import sys
import urllib.request
from pathlib import Path

try:
    import yaml
except ImportError:
    print("❌ 缺少 PyYAML，请先安装或使用带 pyyaml 的 python3")
    sys.exit(1)

ROOT = Path(__file__).resolve().parent.parent
DATA_FILE = ROOT / "data" / "appstore-zh.json"
AS_DIR = ROOT / ".scratch" / "awesome-selfhosted-data"
LOG_FILE = Path("/tmp/harvest_single_bin.log")

COMPILED_LANGS = {"Go", "Rust", "C", "C++"}
SCRIPT_LANGS = {"Python", "Node.js", "PHP"}
MAX_WORKERS = 16
MAX_REPOS = int(os.environ.get("MAX_SINGLE_BIN_REPOS", "260"))

UA = "Mozilla/5.0 (X11; Linux x86_64) CyanBox-Harvester/1.0"


def http_get(url: str, timeout: int = 8) -> tuple[str, str]:
    """Return (final_url, body_text) or ('', '')."""
    req = urllib.request.Request(url, headers={"User-Agent": UA})
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            return r.geturl(), r.read().decode("utf-8", errors="ignore")
    except Exception:
        return "", ""


def extract_github_repo(url: str) -> tuple[str, str] | None:
    m = re.match(r"^https?://github\.com/([A-Za-z0-9_.-]+)/([A-Za-z0-9_.-]+?)(?:\.git|/.*)?$", (url or "").strip())
    return (m.group(1), m.group(2)) if m else None


def find_release_binaries(owner: str, repo: str) -> dict[str, str]:
    """Use GitHub releases/latest redirect + expanded_assets HTML (zero API rate limit)."""
    final_url, _ = http_get(f"https://github.com/{owner}/{repo}/releases/latest", timeout=8)
    if "/releases/tag/" not in final_url:
        return {}
    tag = final_url.split("/releases/tag/", 1)[1].split("?", 1)[0].split("#", 1)[0]
    _, html = http_get(f"https://github.com/{owner}/{repo}/releases/expanded_assets/{tag}", timeout=8)
    if not html:
        return {}

    hrefs = re.findall(r'href="(/[^"]+/releases/download/[^"]+)"', html)
    assets: dict[str, str] = {"tag": tag}
    bad_ext = (".deb", ".rpm", ".apk", ".msi", ".dmg", ".pkg", ".sha256", ".sha512", ".sig", ".asc", ".txt", ".sbom", ".json", ".appimage")

    for h in hrefs:
        fname = h.rsplit("/", 1)[-1].lower()
        if any(fname.endswith(x) for x in bad_ext) or "checksum" in fname or "source" in fname:
            continue
        full = f"https://github.com{h}"
        if "linux" in fname and any(a in fname for a in ("amd64", "x86_64", "x64")):
            assets.setdefault("linux_amd64", full)
        elif "linux" in fname and any(a in fname for a in ("arm64", "aarch64")):
            assets.setdefault("linux_arm64", full)
        elif ("windows" in fname or "win64" in fname or fname.endswith(".exe")) and any(a in fname for a in ("amd64", "x86_64", "x64", "win64")):
            assets.setdefault("windows_amd64", full)

    return assets if "linux_amd64" in assets else {}


def parse_dockerfile_cli(content: str) -> tuple[str, int | None, str]:
    """Parse final stage ENTRYPOINT, CMD, EXPOSE from upstream Dockerfile."""
    if not content:
        return "", None, ""
    # 合并反斜杠换行
    joined = re.sub(r"\\\r?\n\s*", " ", content)
    entrypoint: list[str] = []
    cmd: list[str] = []
    port: int | None = None

    def parse_args(expr: str) -> list[str]:
        expr = expr.strip()
        if expr.startswith("["):
            try:
                arr = json.loads(expr)
                if isinstance(arr, list):
                    return [str(x) for x in arr]
            except Exception:
                pass
        return expr.split()

    for line in joined.splitlines():
        s = line.strip()
        if not s or s.startswith("#"):
            continue
        up = s.upper()
        if up.startswith("FROM "):
            entrypoint, cmd = [], []
        elif up.startswith("ENTRYPOINT "):
            entrypoint = parse_args(s[11:])
        elif up.startswith("CMD "):
            cmd = parse_args(s[4:])
        elif up.startswith("EXPOSE "):
            m = re.search(r"\b(\d{2,5})\b", s[7:])
            if m and port is None:
                p = int(m.group(1))
                if 80 <= p <= 65535:
                    port = p

    parts = entrypoint + cmd
    # 过滤纯壳封装脚本（如 /bin/sh -c /entrypoint.sh）
    if not parts:
        return "", port, ""
    if any(p.endswith(".sh") for p in parts[:2]):
        return "", port, ""

    # 归一化可执行文件绝对路径为 ./<bin>
    exe = Path(parts[0]).name
    if exe in ("sh", "bash", "ash", "tini", "dumb-init", "supervisord", "s6-overlay-suexec"):
        return "", port, ""
    norm_cmd = " ".join([f"./{exe}"] + parts[1:])
    src = "Dockerfile(ENTRYPOINT+CMD)" if (entrypoint and cmd) else ("Dockerfile(ENTRYPOINT)" if entrypoint else "Dockerfile(CMD)")
    return norm_cmd, port, src


def extract_upstream_cli(owner: str, repo: str) -> tuple[str, int | None, str]:
    """Fetch upstream Dockerfile / systemd service via raw.githubusercontent.com (0 API quota)."""
    for path in ("Dockerfile", "Containerfile", "docker/Dockerfile", "build/Dockerfile"):
        _, text = http_get(f"https://raw.githubusercontent.com/{owner}/{repo}/HEAD/{path}", timeout=6)
        if text and "FROM " in text.upper():
            cmd, port, src = parse_dockerfile_cli(text)
            if cmd:
                return cmd, port, f"{src}:{path}"

    # 备选：检查常见 systemd 单元文件
    for path in (f"{repo}.service", f"contrib/{repo}.service", f"systemd/{repo}.service", f"packaging/{repo}.service"):
        _, text = http_get(f"https://raw.githubusercontent.com/{owner}/{repo}/HEAD/{path}", timeout=6)
        if text and "ExecStart=" in text:
            m = re.search(r"^ExecStart=(.+)$", text, re.M)
            if m:
                raw_cmd = m.group(1).strip().lstrip("-+")
                parts = raw_cmd.split()
                if parts:
                    exe = Path(parts[0]).name
                    pm = re.search(r"(?:--port|-p|--listen|--addr|--http)[=\s]+(?:[\d.]+:)?(\d{2,5})", raw_cmd)
                    port = int(pm.group(1)) if pm else None
                    return " ".join([f"./{exe}"] + parts[1:]), port, f"systemd:{path}"

    return "", None, ""


def probe_item(yml_path: Path) -> dict | None:
    try:
        meta = yaml.safe_load(yml_path.read_text(encoding="utf-8")) or {}
    except Exception:
        return None
    if not isinstance(meta, dict):
        return None
    platforms = [str(p) for p in (meta.get("platforms") or [])]
    matched_langs = [p for p in platforms if p in COMPILED_LANGS]
    if not matched_langs:
        return None
    repo_info = extract_github_repo(meta.get("source_code_url") or "")
    if not repo_info:
        return None
    owner, repo = repo_info
    assets = find_release_binaries(owner, repo)
    if not assets:
        return None

    start_cmd, port, cli_src = extract_upstream_cli(owner, repo)
    if not start_cmd:
        # 严格零盲猜：没提取到明确启动命令则不强行拼凑，标记需查看 --help 或跳过
        return None

    lang_tag = "C/C++" if any(l in ("C", "C++") for l in matched_langs) else matched_langs[0]
    slug = yml_path.stem
    port_val = port or 8080
    # 若启动命令中出现默认端口号，替换为 ${PORT} 供安装弹窗绑定空闲端口
    if port and re.search(rf"([:= ]){port}\b", start_cmd):
        start_cmd_tpl = re.sub(rf"([:= ]){port}\b", r"\g<1>${PORT}", start_cmd)
    else:
        start_cmd_tpl = start_cmd

    return {
        "id": f"singlebin-{slug}",
        "key": slug,
        "name": meta.get("name") or slug,
        "summary": (meta.get("description") or "").strip(),
        "description": (meta.get("description") or "").strip(),
        "category": (meta.get("tags") or ["工具"])[0],
        "homepage_url": meta.get("website_url") or f"https://github.com/{owner}/{repo}",
        "docs_url": meta.get("website_url") or f"https://github.com/{owner}/{repo}#readme",
        "repo_url": f"https://github.com/{owner}/{repo}",
        "deploy_mode": "binary",
        "runtime": "binary",
        "stack_tags": ["单文件/单二进制", lang_tag],
        "port": port_val,
        "binary_assets": assets,
        "start_cmd": start_cmd_tpl,
        "cli_source": cli_src,
        "verified": True,
        "recipe": True,
        "compose": "",
    }


def main():
    # 1. 浅克隆或更新 awesome-selfhosted-data
    AS_DIR.parent.mkdir(parents=True, exist_ok=True)
    if not (AS_DIR / "software").exists():
        print("拉取 awesome-selfhosted-data 结构化仓库...")
        subprocess.run(
            ["git", "clone", "--depth", "1", "https://github.com/awesome-selfhosted/awesome-selfhosted-data.git", str(AS_DIR)],
            check=True,
        )

    # 2. 先清洗现有 appstore-zh.json：移除所有 Docker-only 与 Python/Node.js/PHP 条目的伪「单文件/单二进制」标签
    existing = json.loads(DATA_FILE.read_text(encoding="utf-8"))
    stripped_cnt = 0
    cleaned_existing = []
    for it in existing:
        if str(it.get("id", "")).startswith("singlebin-"):
            continue  # 每次重新生成真单文件列表
        tags = list(it.get("stack_tags") or [])
        has_compose = bool((it.get("compose") or "").strip())
        is_script = any(t in SCRIPT_LANGS for t in tags)
        if "单文件/单二进制" in tags and (has_compose or is_script or it.get("deploy_mode") != "binary"):
            tags = [t for t in tags if t != "单文件/单二进制"]
            if has_compose and "Docker/Compose" not in tags:
                tags.insert(0, "Docker/Compose")
            it["stack_tags"] = tags
            it["deploy_mode"] = "compose"
            stripped_cnt += 1
        cleaned_existing.append(it)

    # 3. 筛选 Go/Rust/C/C++ 候选并按仓库并发抓取真实 Release 二进制 + 上游 CLI 命令
    yml_files = sorted((AS_DIR / "software").glob("*.yml"))
    candidates = []
    for f in yml_files:
        try:
            txt = f.read_text(encoding="utf-8")
            if any(f"- {l}" in txt for l in COMPILED_LANGS) and "github.com/" in txt:
                candidates.append(f)
        except Exception:
            continue

    candidates = candidates[:MAX_REPOS]
    print(f"扫描 awesome-selfhosted 编译型候选 {len(candidates)} 个（并发 {MAX_WORKERS}，零 Token 提取 Release 与真实 CLI）...")

    verified_bins = []
    with concurrent.futures.ThreadPoolExecutor(max_workers=MAX_WORKERS) as ex:
        for res in ex.map(probe_item, candidates):
            if res:
                verified_bins.append(res)

    merged = verified_bins + cleaned_existing
    DATA_FILE.write_text(json.dumps(merged, ensure_ascii=False, indent=2), encoding="utf-8")

    # 写简要验收日志
    lines = [
        f"已摘除伪单文件标签条目: {stripped_cnt}",
        f"新采集真单文件应用（已验 Linux 二进制 + 已提上游真实 CLI）: {len(verified_bins)}",
        f"合并后应用商店总条目: {len(merged)}",
        "--- 真单文件样本（前 10 条）---",
    ]
    for b in verified_bins[:10]:
        lines.append(f"  {b['name']} [{b['stack_tags'][1]}] port={b['port']} | cmd=`{b['start_cmd']}` | src={b['cli_source']}")
    report = "\n".join(lines)
    LOG_FILE.write_text(report + "\n", encoding="utf-8")
    print(report)
    print(f"详细日志: {LOG_FILE}")


if __name__ == "__main__":
    main()
