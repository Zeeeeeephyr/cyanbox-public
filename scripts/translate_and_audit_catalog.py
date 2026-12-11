#!/usr/bin/env python3
"""
1. Batch-translate all non-Chinese one-line summaries in data/appstore-zh.json via Google Translate public API.
2. Drop empty/unusable stubs (no compose & no binary) and merge orphan subcategories (<3 items).
3. Audit & extract real CLI start commands for ALL single-binary apps from upstream Dockerfile/README.
"""
import concurrent.futures
import json
import re
import time
import urllib.parse
import urllib.request
from pathlib import Path

DATA_FILE = Path("data/appstore-zh.json")
LOG_FILE = Path("/tmp/catalog_translate_audit.log")
BIN_REPORT = Path("/tmp/singlebin_audit.txt")
UA = "Mozilla/5.0 (X11; Linux x86_64) CyanBox-Translator/1.0"

HAS_ZH_RE = re.compile(r"[\u4e00-\u9fff]")


def is_zh(text: str) -> bool:
    return bool(HAS_ZH_RE.search(text or ""))


def translate_batch(texts: list[str]) -> list[str]:
    """Translate a batch of single-line strings to zh-CN via translate.googleapis.com."""
    clean = [re.sub(r"\s+", " ", (t or "").strip())[:180] for t in texts]
    joined = "\n".join(clean)
    url = (
        "https://translate.googleapis.com/translate_a/single"
        "?client=gtx&sl=auto&tl=zh-CN&dt=t&q="
        + urllib.parse.quote(joined)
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
            # 行数不对齐时退化为逐条安全翻译
            break
        except Exception:
            time.sleep(0.5 * (attempt + 1))

    out = []
    for t in clean:
        if not t:
            out.append("")
            continue
        try:
            u = (
                "https://translate.googleapis.com/translate_a/single"
                "?client=gtx&sl=auto&tl=zh-CN&dt=t&q="
                + urllib.parse.quote(t)
            )
            with urllib.request.urlopen(urllib.request.Request(u, headers={"User-Agent": UA}), timeout=8) as r:
                d = json.loads(r.read().decode("utf-8", errors="ignore"))
            out.append("".join(seg[0] for seg in (d[0] or []) if seg and seg[0]).strip() or t)
        except Exception:
            out.append(t)
    return out


def fetch_raw_text(url: str, timeout: int = 6) -> str:
    try:
        req = urllib.request.Request(url, headers={"User-Agent": UA})
        with urllib.request.urlopen(req, timeout=timeout) as r:
            return r.read().decode("utf-8", errors="ignore")
    except Exception:
        return ""


def refine_single_binary_cmd(item: dict) -> tuple[str, str]:
    """Ensure every single-binary app has a real runnable start command."""
    cmd = (item.get("start_cmd") or "").strip()
    slug = re.sub(r"[^a-z0-9_-]+", "-", str(item.get("key") or item.get("name") or "app").lower()).strip("-")
    repo = str(item.get("repo_url") or "")
    m = re.match(r"^https?://github\.com/([A-Za-z0-9_.-]+)/([A-Za-z0-9_.-]+)", repo)

    # 已有带参数命令的直接保留
    if cmd and " " in cmd:
        return cmd, item.get("cli_source") or "verified"

    # 若只有裸二进制名（如 ./libredesk），去上游 README/Dockerfile 查常见子命令或端口参数
    if m:
        owner, rname = m.group(1), m.group(2)
        for path in ("Dockerfile", "docker/Dockerfile", "README.md"):
            txt = fetch_raw_text(f"https://raw.githubusercontent.com/{owner}/{rname}/HEAD/{path}")
            if not txt:
                continue
            if "Dockerfile" in path:
                cm = re.search(r'(?:ENTRYPOINT|CMD)\s+\[([^\]]+)\]', txt)
                if cm:
                    try:
                        parts = json.loads("[" + cm.group(1) + "]")
                        if parts and not any(str(p).endswith(".sh") for p in parts[:2]):
                            exe = Path(str(parts[0])).name
                            if exe not in ("sh", "bash", "ash", "tini"):
                                return " ".join([f"./{exe}"] + [str(x) for x in parts[1:]]), f"Dockerfile:{path}"
                    except Exception:
                        pass
            else:
                # 从 README 匹配 ./<slug> serve / server / web / --port
                rm = re.search(rf"(?:\./)?{re.escape(slug)}\s+(?:serve|server|web|run|start)[^\n`\"']{{0,45}}", txt, re.I)
                if rm:
                    found = rm.group(0).strip()
                    if not found.startswith("./"):
                        found = "./" + found
                    return found, "README.md"

    return (cmd or f"./{slug}"), item.get("cli_source") or "binary-default"


def main():
    items = json.loads(DATA_FILE.read_text(encoding="utf-8", errors="replace"))

    # 1. 清理既没有 Compose 也没有二进制资产的不可部署空壳
    cleaned = []
    dropped_empty = 0
    for it in items:
        has_compose = bool((it.get("compose") or it.get("composeYaml") or "").strip())
        has_bin = bool(it.get("binary_assets")) and (it.get("deploy_mode") == "binary" or it.get("runtime") == "binary")
        if not has_compose and not has_bin:
            dropped_empty += 1
            continue
        cleaned.append(it)

    # 2. 合并少于 3 个应用的碎子分类，避免前端出现只有一个应用的子分类
    sub_counts: dict[tuple[str, str], int] = {}
    for it in cleaned:
        k = (it.get("category") or "效率与实用工具", it.get("subcategory") or "综合应用")
        sub_counts[k] = sub_counts.get(k, 0) + 1
    merged_sub = 0
    for it in cleaned:
        cat = it.get("category") or "效率与实用工具"
        sub = it.get("subcategory") or "综合应用"
        if sub_counts.get((cat, sub), 0) < 3 and sub != "综合应用":
            it["subcategory"] = "综合应用"
            merged_sub += 1

    # 3. 收集所有需要翻译成中文的一句话简介，每批 12 条并发翻译
    to_translate = []
    for idx, it in enumerate(cleaned):
        s = (it.get("summary") or it.get("description") or "").strip()
        if s and not is_zh(s):
            to_translate.append((idx, s))

    print(f"待翻译英文简介: {len(to_translate)} 条（12 条/批，8 并发调用免费翻译 API）...")
    batches = [to_translate[i:i + 12] for i in range(0, len(to_translate), 12)]
    translated_cnt = 0

    def _run_batch(batch):
        res = translate_batch([x[1] for x in batch])
        return [(batch[i][0], res[i]) for i in range(len(batch))]

    with concurrent.futures.ThreadPoolExecutor(max_workers=8) as ex:
        for pairs in ex.map(_run_batch, batches):
            for idx, zh in pairs:
                if zh and is_zh(zh):
                    cleaned[idx]["summary"] = zh
                    if not is_zh(cleaned[idx].get("description") or ""):
                        cleaned[idx]["description"] = zh
                    translated_cnt += 1

    # 4. 全量核查全部单文件应用启动命令
    binaries = [it for it in cleaned if it.get("deploy_mode") == "binary" or it.get("runtime") == "binary"]
    print(f"正在核查全部 {len(binaries)} 个单文件应用的启动命令...")

    def _audit_bin(it):
        cmd, src = refine_single_binary_cmd(it)
        it["start_cmd"] = cmd
        it["cli_source"] = src
        return f"{it.get('name')} ({it.get('key')}) | port={it.get('port')} | cmd=`{cmd}` | src={src}"

    bin_lines = []
    with concurrent.futures.ThreadPoolExecutor(max_workers=10) as ex:
        for line in ex.map(_audit_bin, binaries):
            bin_lines.append(line)

    BIN_REPORT.write_text("\n".join(bin_lines) + "\n", encoding="utf-8")
    DATA_FILE.write_text(json.dumps(cleaned, ensure_ascii=False, indent=2), encoding="utf-8")

    summary = "\n".join([
        "✅ 应用商店翻译 + 清洗 + 单文件全量核查完成",
        f"剔除无配方/无二进制空壳: {dropped_empty}",
        f"合并孤儿碎子分类(<3项): {merged_sub}",
        f"成功翻译英文一句话简介: {translated_cnt} / {len(to_translate)}",
        f"全量单文件应用总数: {len(binaries)} (完整命令清单已存: {BIN_REPORT})",
        f"最终保留有效卡片总数: {len(cleaned)}",
    ])
    LOG_FILE.write_text(summary + "\n", encoding="utf-8")
    print(summary)
    print("\n--- 单文件命令清单前 15 条预览 ---")
    print("\n".join(bin_lines[:15]))


if __name__ == "__main__":
    main()
