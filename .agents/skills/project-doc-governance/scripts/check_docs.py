"""F1/F3/F6 文档架构体检。用法：python check_docs.py [--path 子路径]"""
import os
import re
import sys

import importlib.util as _ilu

_spec = _ilu.spec_from_file_location("_common", os.path.join(os.path.dirname(os.path.abspath(__file__)), "_common.py"))
_c = _ilu.module_from_spec(_spec)
_spec.loader.exec_module(_c)
bootstrap = _c.bootstrap
walk_files = _c.walk_files
rel = _c.rel
match_any = _c.match_any
is_doc = _c.is_doc
emit = _c.emit

def meta_items(text, limit=25):
    """文档开头元信息表的「项」列。只认表格行，标题和正文里随口提到的字样不算。"""
    out = []
    for l in text.splitlines()[:limit]:
        if l.strip().startswith("|"):
            cells = [x.strip() for x in l.strip().strip("|").split("|")]
            if cells:
                out.append(cells[0])
    return out


root, cfg = bootstrap()
d = cfg.get("docs") or {}
if not d.get("roots"):
    print("[错误] 配置缺少 docs.roots，无法确定文档目录")
    raise SystemExit(2)
sdd = cfg.get("sdd", {})
only = None
if "--path" in sys.argv:
    only = sys.argv[sys.argv.index("--path") + 1].replace("\\", "/")

basis = d.get("doc_standard_file", "文档规范")
count = 0
exempt = set(d.get("exempt_dirs", []))

for path in walk_files(root, exts=(".md",), exempt=exempt):
    r = rel(root, path)
    if only and not r.startswith(only):
        continue
    name = os.path.basename(path)
    parts = r.split("/")
    in_docs = is_doc(root, path, cfg)

    # D5 禁止命名/目录（全仓 docs 范围内）
    if in_docs:
        for fd in d.get("forbidden_dirs", []):
            if fd in parts[:-1]:
                emit("错误", r, f"出现禁止目录 {fd}/，历史归 git，有效结论应回写正文", basis); count += 1
        if match_any(name, d.get("forbidden_name_patterns", [])) and "templates" not in parts and name != "_TEMPLATE.md":
            emit("错误", r, "文件名含版本号/日期或属评审/变更类报告", basis); count += 1

    if not in_docs or name.lower() == "readme.md":
        continue

    # D1 目录类型
    allowed = set(d.get("allowed_subdirs", []))
    if allowed and not (set(parts[:-1]) & allowed):
        emit("警告", r, f"不在允许的文档目录类型内 {sorted(allowed)}", basis); count += 1

    try:
        text = open(path, encoding="utf-8").read()
    except UnicodeDecodeError:
        emit("警告", r, "非 UTF-8 编码"); count += 1
        continue
    head = "\n".join(text.splitlines()[:15])

    # C1 合并冲突标记：行首的 <<<<<<< / >>>>>>> 一定是冲突；=======（恰好 7 个）仅在已出现前两者时才算
    cf = [i + 1 for i, l in enumerate(text.splitlines()) if re.match(r"^(<{7}|>{7})( |$)", l)]
    if cf:
        emit("错误", r, f"含合并冲突标记（第 {cf[0]} 行起，共 {len(cf)} 处）：冲突标记不得提交，由特性负责人解决后重新取指纹", "references/collaboration.md"); count += 1

    # D4 元信息
    if name != "_TEMPLATE.md" and "templates" not in parts:
        fields = d.get("meta_header_fields", [])
        for seg, seg_fields in (d.get("meta_header_overrides") or {}).items():
            if seg in parts[:-1]:
                fields = seg_fields
                break
        items = meta_items(text)
        missing = [f for f in fields if not any(f in it for it in items)]
        if missing:
            emit("警告", r, f"开头缺元信息字段 {missing}", basis); count += 1

    # P1 残留占位符（模板目录豁免）
    if "templates" not in parts:
        ph = sorted(set(re.findall(r"\{\{[^}\n]+\}\}", text)))
        if ph:
            emit("警告", r, f"残留 {len(ph)} 个占位符未填写：{ph[:3]}，请填写或改为「需要确认」", "建立流程"); count += 1

    # D6 历史残留
    for pat in d.get("residue_patterns", []):
        m = re.search(pat, text)
        if m:
            emit("警告", r, f"疑似历史叙述「{m.group(0)}」，只保留当前事实", basis); count += 1
            break

    # D9 相对链接
    base = os.path.dirname(path)
    for m in re.finditer(r"\]\(([^)#\s]+)(?:#[^)]*)?\)", text):
        link = m.group(1)
        if re.match(r"^[a-z]+://|^mailto:", link):
            continue
        target = os.path.normpath(os.path.join(base, link))
        if not os.path.exists(target):
            emit("警告", r, f"链接目标不存在：{link}", "导航与溯源"); count += 1

def extract_links(block):
    """提取章节正文里的 Markdown 链接或路径/URL。"""
    refs = re.findall(r"\]\(([^)\s]+)\)|((?:https?://|\./|\.\./|[\w\-/\u4e00-\u9fa5]+/)[^\s)，。；;|]+)", block or "")
    return list(dict.fromkeys(a or b for a, b in refs if (a or b)))


def load_requirements_index_targets(root, idx_fp):
    """读取固定需求索引文件，提取其自身与其中登记的所有本地路径与外部 URL 前缀。"""
    local_paths = {os.path.abspath(idx_fp)}
    url_prefixes = set()
    idx_dir = os.path.dirname(idx_fp)
    text = open(idx_fp, encoding="utf-8", errors="replace").read()
    for link in extract_links(text):
        target = link.split("#")[0].rstrip("/")
        if not target:
            continue
        if re.match(r"^https?://", target):
            url_prefixes.add(target)
            continue
        for cand in (os.path.normpath(os.path.join(idx_dir, target)), os.path.normpath(os.path.join(root, target))):
            local_paths.add(os.path.abspath(cand))
    return local_paths, url_prefixes


# D8 特性目录与 SDD 级别：至少要 spec；L2 以上要 plan/tasks
levels = sdd.get("levels", {})
spec_glob = sdd.get("spec_dir_pattern") or d.get("spec_dir_pattern", "")
req_index = (sdd.get("requirements_index") or "").strip()
req_mode = (sdd.get("requirements_mode") or "auto").strip().lower()
ok_status = set(sdd.get("confirmed_status", ["现行"]))
idx_fp, idx_local_targets, idx_url_targets = None, set(), set()

# Q0a 固定需求索引检查（配置了 sdd.requirements_index 时校验存在性与现行状态；未配置时按模式温和提示）
if req_index:
    cand_idx = os.path.normpath(os.path.join(root, req_index))
    if not os.path.isfile(cand_idx):
        emit("错误", req_index, "配置的 sdd.requirements_index 不存在：请按 assets/requirements-index.template.md 建立唯一需求索引", "references/requirements.md"); count += 1
    else:
        idx_fp = cand_idx
        idx_head = "\n".join(open(idx_fp, encoding="utf-8", errors="replace").read().splitlines()[:20])
        idx_sm = re.search(r"\|\s*状态\s*\|\s*([^|\n]+?)\s*\|", idx_head)
        if not idx_sm:
            emit("警告", req_index, "固定需求索引缺少「状态」元信息，无法确认是否已生效", "references/requirements.md"); count += 1
        elif idx_sm.group(1) not in ok_status:
            emit("警告", req_index, f"固定需求索引状态为「{idx_sm.group(1)}」，不是已确认状态{sorted(ok_status)}：确认前不得作为唯一需求依据", "references/requirements.md"); count += 1
        idx_local_targets, idx_url_targets = load_requirements_index_targets(root, idx_fp)
elif req_mode == "index":
    emit("警告", ".agents/doc-governance.yml", "sdd.requirements_mode 为 index 但未配置 sdd.requirements_index：请填写需求索引路径，或改为 auto / interactive", "references/requirements.md"); count += 1
elif sdd and req_mode == "auto" and not only:
    emit("提示", ".agents/doc-governance.yml", "未配置 sdd.requirements_index：若项目已有固定 PRD/SRS 请登记索引；若无独立 PRD 请提示用户自行判断（先拟草稿 / 直接澄清进 spec），可设 requirements_mode: interactive", "references/requirements.md")

if spec_glob:
    import fnmatch
    for base, dirs, files in os.walk(root):
        dirs[:] = [x for x in dirs if x not in (".git", "node_modules", "target") and not os.path.isfile(os.path.join(base, x, "SKILL.md"))]
        r = rel(root, base)
        if r != "." and fnmatch.fnmatch(r, spec_glob) and len(r.split("/")) == len(spec_glob.split("/")):
            have = set(files)
            if "spec.md" not in have:
                emit("错误", r + "/", "特性目录缺 spec.md", "SDD 工作流"); count += 1
                continue
            has_plan, has_tasks = "plan.md" in have, "tasks.md" in have
            if has_plan != has_tasks:
                emit("警告", r + "/", "plan.md 与 tasks.md 应同时存在（L2 及以上）", "SDD 分级"); count += 1
            # F3 章节检查
            def sect(fn, keys):
                if fn not in have:
                    return
                t = open(os.path.join(base, fn), encoding="utf-8").read()
                for k in keys:
                    if k not in t:
                        emit("提示", f"{r}/{fn}", f"未见「{k}」相关内容，请补全或在「需要确认」中说明", "SDD 必备章节")
            sect("spec.md", sdd.get("spec_required_sections", []))
            st = open(os.path.join(base, "spec.md"), encoding="utf-8").read()
            # O1 特性负责人：spec 元信息「负责人」必须非空（collab.require_owner，默认开）
            if (cfg.get("collab") or {}).get("require_owner", True):
                owner = None
                for ln in st.splitlines()[:25]:
                    mo = re.match(r"^\|\s*负责人\s*\|\s*([^|]*?)\s*\|", ln)
                    if mo:
                        owner = mo.group(1); break
                if owner is None or not owner or owner.startswith("{{"):
                    emit("警告", f"{r}/spec.md", "spec 元信息缺少「负责人」或为空：spec 只由特性负责人修改，其他人通过 PR 评论或「需要确认」提意见", "references/collaboration.md"); count += 1
            # Q1 需求章节引用：必须存在且非空（只检查引用是否存在，不要求编号体系）
            m = re.search(r"^#{2,3}\s*[\d\.]*\s*需求章节引用\s*$(.*?)(?=^#{2,3}\s|\Z)", st, re.M | re.S)
            if sdd.get("require_requirement_ref", True):
                if not m:
                    emit("警告", f"{r}/spec.md", "缺少「需求章节引用」章节：spec 必须引用已确认的需求章节", "references/spec-breakdown.md"); count += 1
                else:
                    body = re.sub(r"<!--.*?-->", "", m.group(1), flags=re.S)
                    body = "\n".join(l for l in body.splitlines() if not l.lstrip().startswith(">"))
                    body = re.sub(r"\{\{[^}]*\}\}", "", body).strip()
                    if not re.sub(r"[\s\-\*：:]+", "", body):
                        emit("警告", f"{r}/spec.md", "「需求章节引用」为空：请填写已确认的需求章节号与链接，没有需求依据时先走需求流程", "references/requirements.md"); count += 1
            # Q2 需求依据状态：引用的本仓库文档状态必须是「现行」；外部链接无法判断，提示人工确认
            # Q0b 固定需求索引对齐：若项目配置了 sdd.requirements_index，spec 须引用该索引或索引内登记过的来源
            if m:
                links = extract_links(m.group(1))
                matched_index = False
                if sdd.get("require_confirmed_requirement", True):
                    for link in links:
                        target = link.split("#")[0].rstrip("/")
                        if re.match(r"^https?://", target):
                            emit("提示", f"{r}/spec.md", f"需求依据为外部链接，无法自动判断是否已确认，请人工确认：{target}", "references/requirements.md")
                            if idx_url_targets and any(target == reg or target.startswith(reg) for reg in idx_url_targets):
                                matched_index = True
                            continue
                        cands = [os.path.normpath(os.path.join(base, target)), os.path.normpath(os.path.join(root, target))]
                        fp = next((c for c in cands if os.path.isfile(c)), None)
                        if not fp:
                            emit("警告", f"{r}/spec.md", f"需求引用指向的文件不存在：{target}", "references/requirements.md"); count += 1
                            continue
                        if idx_local_targets and os.path.abspath(fp) in idx_local_targets:
                            matched_index = True
                        head = "\n".join(open(fp, encoding="utf-8", errors="replace").read().splitlines()[:15])
                        sm = re.search(r"\|\s*状态\s*\|\s*([^|\n]+?)\s*\|", head)
                        if not sm:
                            emit("提示", f"{r}/spec.md", f"需求依据 {target} 没有「状态」元信息，无法判断是否已确认", "references/requirements.md")
                        elif sm.group(1) not in ok_status:
                            emit("警告", f"{r}/spec.md", f"需求依据 {target} 状态为「{sm.group(1)}」，不是已确认状态{sorted(ok_status)}：需求确认前不得作为 spec 依据", "references/requirements.md"); count += 1
                elif idx_fp:
                    for link in links:
                        target = link.split("#")[0].rstrip("/")
                        if re.match(r"^https?://", target):
                            if any(target == reg or target.startswith(reg) for reg in idx_url_targets):
                                matched_index = True
                        else:
                            for c in (os.path.normpath(os.path.join(base, target)), os.path.normpath(os.path.join(root, target))):
                                if os.path.abspath(c) in idx_local_targets:
                                    matched_index = True
                if idx_fp and not matched_index:
                    idx_name = os.path.basename(idx_fp)
                    if idx_name not in m.group(1) and req_index not in m.group(1):
                        emit("警告", f"{r}/spec.md", f"「需求章节引用」未指向项目固定需求索引 {req_index} 或其中登记的来源：请从唯一需求索引引用，不绕开固定 PRD 自建需求", "references/requirements.md"); count += 1
            # Q3 Clarify：spec「需要确认」不得有未决条目（待确认）；豁免须写原因
            if sdd.get("require_clarified", True):
                cm = re.search(r"^#{2,3}\s*[\d\.]*\s*需要确认\s*$(.*?)(?=^#{2,3}\s|\Z)", st, re.M | re.S)
                if cm:
                    pending, waive_no_reason = [], []
                    hdr = None
                    for ln in cm.group(1).splitlines():
                        if not ln.strip().startswith("|"):
                            continue
                        cells = [x.strip() for x in ln.strip().strip("|").split("|")]
                        if hdr is None:
                            hdr = cells
                            continue
                        if set("".join(cells)) <= set("-: "):
                            continue
                        row = dict(zip(hdr, cells))
                        status = row.get("状态", "")
                        if status == "待确认":
                            pending.append(row.get("编号", "") or row.get("问题", "")[:12])
                        elif status == "豁免" and not re.search(r"原因|批准", " ".join(row.values())):
                            waive_no_reason.append(row.get("编号", ""))
                    if pending:
                        emit("警告", f"{r}/spec.md", f"仍有 {len(pending)} 条未决问题（{', '.join(pending[:5])}）：Clarify 未完成，不得进入 Plan", "references/clarify.md"); count += 1
                    if waive_no_reason:
                        emit("警告", f"{r}/spec.md", f"豁免条目缺少原因或批准人：{', '.join(waive_no_reason)}", "references/clarify.md"); count += 1
            # Q4 Plan：必须有红线声明；声明的 AC 必须存在于 spec
            if has_plan and sdd.get("require_plan_redline_statement", True):
                pt = open(os.path.join(base, "plan.md"), encoding="utf-8").read()
                cs = re.search(r"^#{2,3}\s*[\d\.]*\s*约束声明\s*$(.*?)(?=^#{2,3}\s|\Z)", pt, re.M | re.S)
                if not cs:
                    emit("警告", f"{r}/plan.md", "缺少「约束声明」章节：plan 必须声明适用红线（无则写「已核对，无适用红线」）", "references/plan.md"); count += 1
                else:
                    body = re.sub(r"<!--.*?-->", "", cs.group(1), flags=re.S)
                    body = "\n".join(l for l in body.splitlines() if not l.lstrip().startswith(">"))
                    rows = [l for l in body.splitlines() if l.strip().startswith("|") and not set(l.replace("|", "").strip()) <= set("-: ")]
                    data_rows = [l for l in rows[1:] if any(c.strip() for c in l.strip().strip("|").split("|"))]
                    declared_none = "无适用红线" in body
                    if not data_rows and not declared_none:
                        emit("警告", f"{r}/plan.md", "「约束声明」为空：请逐条列适用红线，或写「已核对，无适用红线」", "references/plan.md"); count += 1
                # plan 覆盖的 AC 必须存在于 spec
                ac_re = (cfg.get("trace") or {}).get("ac_pattern") or r"AC-\d+"
                spec_acs = set(re.findall(ac_re, st))
                scope = re.search(r"^#{2,3}\s*[\d\.]*\s*目标与范围\s*$(.*?)(?=^#{2,3}\s|\Z)", pt, re.M | re.S)
                if scope:
                    for a in sorted(set(re.findall(ac_re, scope.group(1)))):
                        if a not in spec_acs:
                            emit("警告", f"{r}/plan.md", f"「目标与范围」引用了 spec 中不存在的 {a}", "references/plan.md"); count += 1
            sect("plan.md", sdd.get("plan_required_sections", []))
            sect("tasks.md", sdd.get("tasks_required_fields", []))

# P2 入口文件占位符（不在文档根下，如 AGENTS.md、配置文件）
for entry in dict.fromkeys(cfg.get("entry_files", []) + [(cfg.get("gates") or {}).get("rules_source", "")]):
    if not entry:
        continue
    fp = os.path.join(root, entry)
    if os.path.isfile(fp):
        try:
            tx = open(fp, encoding="utf-8").read()
        except UnicodeDecodeError:
            continue
        cfl = [i + 1 for i, l in enumerate(tx.splitlines()) if re.match(r"^(<{7}|>{7})( |$)", l)]
        if cfl:
            emit("错误", entry, f"含合并冲突标记（第 {cfl[0]} 行起，共 {len(cfl)} 处）：冲突标记不得提交", "references/collaboration.md"); count += 1
        ph = sorted(set(re.findall(r"\{\{[^}\n]+\}\}", tx)))
        if ph:
            emit("警告", entry, f"残留 {len(ph)} 个占位符未填写：{ph[:3]}", "建立流程"); count += 1

print(f"-- 完成，共 {count} 项需处理（提示项未计入）")
