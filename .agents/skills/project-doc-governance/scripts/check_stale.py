"""G 过期文档与规模检查（只读，不删除任何文件）。

用法：
  python check_stale.py                  过期线索 + 规模预算 + 清理建议摘要
  python check_stale.py --refs <文件>     检索某文件在全仓库的引用（删除或移动前使用）
  python check_stale.py --budget         只看规模预算

只读：只读取文件与只读 git 命令（log），不修改、不删除。线索只供用户判断，不是结论。
"""
import importlib.util as _ilu
import os
import re
import subprocess
import sys
import time

_spec = _ilu.spec_from_file_location("_common", os.path.join(os.path.dirname(os.path.abspath(__file__)), "_common.py"))
_c = _ilu.module_from_spec(_spec)
_spec.loader.exec_module(_c)
bootstrap, emit, walk_files, rel, is_doc = _c.bootstrap, _c.emit, _c.walk_files, _c.rel, _c.is_doc

DEFAULTS = {"max_docs_per_feature": 8, "max_required_reading_chars": 30000, "max_docs_total": 0, "max_total_chars": 0}
KEEP_NAMES = {"readme.md", "_template.md"}
KEEP_DIRS = {"constitution", "adr", "templates"}
DEPRECATED = ("废弃", "已废止", "已废弃", "deprecated")   # 状态值整体等于其一才算，不做子串匹配
PROCESS_ARTIFACTS = {"特性清单.md", "需求与原型唯一依据索引.md", "iteration.md"}   # 流程产物，按约定读取，不按引用判孤儿


def is_deprecated(status):
    return status.strip().lower() in DEPRECATED
TEXT_EXT = (".md", ".yml", ".yaml", ".json", ".xml", ".sh", ".py", ".java", ".js", ".ts", ".vue", ".tsx", ".jsx", ".sql", ".properties", ".txt")


def read(p):
    return open(p, encoding="utf-8", errors="replace").read()


def run_git(root, *args):
    """只读 git：仅允许 log。"""
    if not args or args[0] != "log":
        raise ValueError(f"禁止的 git 子命令：{args[:1]}")
    try:
        p = subprocess.run(["git", "-C", root, *args], capture_output=True, text=True, timeout=30, encoding="utf-8", errors="replace")
        return p.returncode, p.stdout
    except Exception:
        return 127, ""


def header_status(text):
    head = "\n".join(text.splitlines()[:20])
    m = re.search(r"\|\s*状态\s*\|\s*([^|\n]*?)\s*\|", head)
    return m.group(1) if m else ""


def collect(root, cfg):
    exempt = set((cfg.get("docs") or {}).get("exempt_dirs", []))
    docs = []
    for path in walk_files(root, exts=(".md",), exempt=exempt):
        if is_doc(root, path, cfg):
            docs.append(path)
    return docs


def is_protected(root, path):
    r = rel(root, path)
    parts = r.split("/")
    return os.path.basename(path).lower() in KEEP_NAMES or bool(KEEP_DIRS & set(parts[:-1]))


def reference_index(root, cfg, targets):
    """在全仓库文本文件里找对目标文件的显式引用（文件名或相对路径出现）。返回 {目标: [引用方]}。"""
    names = {t: (os.path.basename(t), rel(root, t)) for t in targets}
    found = {t: set() for t in targets}
    exempt = set((cfg.get("docs") or {}).get("exempt_dirs", [])) - {"sql"}
    for path in walk_files(root, exts=TEXT_EXT, exempt=set()):
        try:
            if os.path.getsize(path) > 2_000_000:
                continue
            text = read(path)
        except Exception:
            continue
        for t, (bn, rp) in names.items():
            if os.path.abspath(path) == os.path.abspath(t):
                continue
            if bn in text or rp in text:
                found[t].add(rel(root, path))
    return found


def feature_of(root, path, cfg):
    sdd = cfg.get("sdd") or {}
    pat = sdd.get("spec_dir_pattern") or (cfg.get("docs") or {}).get("spec_dir_pattern") or ""
    if not pat:
        return None
    import fnmatch
    parts = rel(root, path).split("/")
    n = len(pat.split("/"))
    for i in range(1, len(parts)):
        cand = "/".join(parts[:i])
        if len(cand.split("/")) == n and fnmatch.fnmatch(cand, pat):
            return cand
    return None


def sig(text):
    heads = [re.sub(r"\s+", "", l) for l in text.splitlines() if l.startswith("#")]
    return tuple(heads)


def main():
    argv = sys.argv[1:]
    root, cfg = bootstrap()
    st = cfg.get("stale") or {}
    bd = dict(DEFAULTS); bd.update(cfg.get("budget") or {})
    docs = collect(root, cfg)

    # ---- --refs ----
    if "--refs" in argv:
        t = argv[argv.index("--refs") + 1]
        t = t if os.path.isabs(t) else os.path.join(root, t)
        if not os.path.exists(t):
            print(f"文件不存在：{t}"); return 2
        found = reference_index(root, cfg, [t])[t]
        print(f"{rel(root, t)} 的显式引用（文件名或相对路径出现）：{len(found)} 处")
        for f in sorted(found): print("  -", f)
        print("注意：脚本只能找显式链接与路径文本；文字描述式引用（如「见架构文档第 3 节」）找不到，删除前请人工核对。")
        return 0

    n = 0
    suggestions = []

    if "--budget" not in argv:
        protected = {d for d in docs if is_protected(root, d)}
        cand = [d for d in docs if d not in protected]
        refs = reference_index(root, cfg, cand) if cand else {}

        # 1 孤儿（特性目录内的核心文档靠目录约定读取，不按引用判定；已废止的由第 2 项报告）
        core = {"spec.md", "plan.md", "tasks.md", "cases.md"}
        req_idx_rel = ((cfg.get("sdd") or {}).get("requirements_index") or "").strip().replace("\\", "/")
        for d in cand:
            if os.path.basename(d) in core and feature_of(root, d, cfg):
                continue
            if is_deprecated(header_status(read(d))):
                continue
            if os.path.basename(d) in PROCESS_ARTIFACTS or os.path.basename(d).endswith("唯一依据索引.md") or (req_idx_rel and rel(root, d) == req_idx_rel):
                continue
            if not refs.get(d):
                emit("提示", rel(root, d), "疑似孤儿：全仓库零引用（入口、索引、ADR、模板已排除）；请确认是否仍有人读取", "references/cleanup.md")
                suggestions.append(("孤儿", rel(root, d))); n += 1
        # 2 已被取代
        for d in docs:
            if is_protected(root, d) and "templates" in rel(root, d).split("/"):
                continue
            s = header_status(read(d))
            if s and is_deprecated(s):
                emit("警告", rel(root, d), f"状态为「{s}」仍留在仓库：请确认后清理，有效内容先回写", "references/cleanup.md")
                suggestions.append(("已废弃", rel(root, d))); n += 1
        # 3 关闭特性残留：特性内所有任务已关闭，却仍有过程性文档
        process_kw = re.compile(r"评审|review|澄清记录|验证报告|整改|核查|会议纪要", re.I)
        by_feature = {}
        for d in docs:
            f = feature_of(root, d, cfg)
            if f: by_feature.setdefault(f, []).append(d)
        for f, ds in by_feature.items():
            tp = next((d for d in ds if os.path.basename(d) == "tasks.md"), None)
            if not tp: continue
            stat = []
            for l in read(tp).splitlines():
                if l.strip().startswith("|"):
                    cells = [x.strip() for x in l.strip().strip("|").split("|")]
                    if cells and cells[-1] in ("待开始", "开发中", "已验证", "已合入", "已复验", "已关闭", "阻塞"):
                        stat.append(cells[-1])
            if stat and all(s == "已关闭" for s in stat):
                for d in ds:
                    if process_kw.search(os.path.basename(d)):
                        emit("提示", rel(root, d), f"特性 {os.path.basename(f)} 的任务已全部关闭，仍保留过程性文档：有效结论应已回写 spec/plan，请确认后清理", "references/cleanup.md")
                        suggestions.append(("关闭残留", rel(root, d))); n += 1
        # 4 重复或近重复
        seen = {}
        for d in docs:
            if is_protected(root, d): continue
            t = read(d); key = (sig(t), len(t.splitlines()))
            if len(key[0]) >= 3:
                seen.setdefault(key, []).append(d)
        for key, ds in seen.items():
            if len(ds) > 1:
                emit("警告", " ↔ ".join(rel(root, x) for x in ds), f"标题结构与行数相同（{key[1]} 行），疑似重复：请确认保留哪一份，另一份回写后清理", "references/cleanup.md")
                suggestions.append(("重复", " ↔ ".join(rel(root, x) for x in ds))); n += 1
        # 5 长期未动（弱线索）
        days = int(st.get("unchanged_days", 180))
        if days > 0:
            rc, _ = run_git(root, "log", "-1", "--format=%ct")
            if rc == 0:
                now = time.time(); stale = []
                for d in cand:
                    rc, out = run_git(root, "log", "-1", "--format=%ct", "--", rel(root, d))
                    if rc == 0 and out.strip().isdigit() and (now - int(out.strip())) / 86400 > days:
                        stale.append(d)
                for d in stale:
                    core_doc = os.path.basename(d) in {"spec.md", "plan.md", "tasks.md", "cases.md"} and feature_of(root, d, cfg)
                    if core_doc:
                        continue
                    rs = [r for r in refs.get(d, []) if r.endswith(".md")]
                    if not rs or all(os.path.join(root, r) in stale for r in rs):
                        why = "且没有任何文档引用它" if not rs else "且引用它的文档也都未动"
                        emit("提示", rel(root, d), f"超过 {days} 天未修改，{why}（弱线索，不单独作为删除依据）", "references/cleanup.md")
        # 6 悬空引用：文档里的相对链接目标不存在
        for d in docs:
            base = os.path.dirname(d)
            for m in re.finditer(r"\]\(([^)#\s]+)(?:#[^)]*)?\)", read(d)):
                link = m.group(1)
                if re.match(r"^[a-z]+://|^mailto:", link): continue
                if not os.path.exists(os.path.normpath(os.path.join(base, link))):
                    emit("警告", rel(root, d), f"引用的文件不存在：{link}（文档与现状脱节）", "references/cleanup.md"); n += 1

    # ---- 规模预算 ----
    sizes = {d: len(read(d)) for d in docs}
    total_chars = sum(sizes.values())
    feat = {}
    for d in docs:
        f = feature_of(root, d, cfg)
        if f: feat.setdefault(f, []).append(d)
    mx = bd.get("max_docs_per_feature") or 0
    if mx:
        for f, ds in feat.items():
            if len(ds) > mx:
                emit("警告", f, f"特性目录有 {len(ds)} 份文档，超过预算 {mx}：请合并或清理", "references/cleanup.md"); n += 1
    mdocs = bd.get("max_docs_total") or 0
    if mdocs and len(docs) > mdocs:
        emit("警告", "文档总数", f"{len(docs)} 份，超过预算 {mdocs}", "references/cleanup.md"); n += 1
    mchars = bd.get("max_total_chars") or 0
    if mchars and total_chars > mchars:
        top = sorted(sizes.items(), key=lambda x: -x[1])[:5]
        emit("警告", "文档总字符数", f"{total_chars} 字符，超过预算 {mchars}；最大 5 份：" + "；".join(f"{rel(root, p)}({s})" for p, s in top), "references/cleanup.md"); n += 1
    mreq = bd.get("max_required_reading_chars") or 0
    if mreq:
        req = set()
        req_idx_cfg = ((cfg.get("sdd") or {}).get("requirements_index") or "").strip()
        for e in (cfg.get("entry_files") or []) + [(cfg.get("gates") or {}).get("rules_source", ""), req_idx_cfg] + list(bd.get("required_reading") or []):
            if e and os.path.isfile(os.path.join(root, e)): req.add(os.path.join(root, e))
        dcfg = cfg.get("docs") or {}
        for key in ("constitution_dir", "sdd_dir"):          # 宪法目录 + 七步流程目录（阶段文档路由写在这里，每步必读）
            dd = dcfg.get(key)
            if dd and os.path.isdir(os.path.join(root, dd)):
                for p in walk_files(os.path.join(root, dd), exts=(".md",)):
                    if "templates" not in rel(root, p).split("/"):   # 模板按需读取，不计入必读
                        req.add(p)
        rs = {p: len(read(p)) for p in req}
        tot = sum(rs.values())
        if tot > mreq:
            top = sorted(rs.items(), key=lambda x: -x[1])[:3]
            emit("警告", "AI 必读集合", f"{tot} 字符，超过预算 {mreq}（每次开发都会读，直接占用上下文）；最大：" + "；".join(f"{rel(root, p)}({s})" for p, s in top), "references/cleanup.md"); n += 1

    if suggestions:
        print("\n清理建议摘要（只是线索，逐项由用户确认；删除前先 --refs 检索引用、先回写有效内容）：")
        cnt = {}
        for k, v in suggestions: cnt.setdefault(k, []).append(v)
        for k, vs in cnt.items():
            print(f"  {k} {len(vs)} 项：" + "；".join(vs[:3]) + (" …" if len(vs) > 3 else ""))
    print(f"-- 完成，共 {n} 项需处理（提示项未计入）；文档 {len(docs)} 份，{total_chars} 字符")
    return 0


if __name__ == "__main__":
    sys.exit(main())
