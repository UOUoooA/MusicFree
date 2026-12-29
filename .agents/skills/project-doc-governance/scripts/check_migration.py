"""M 迁移检查（只读，不修改任何文件）。

用法：
  python check_migration.py                 对照当前 skill，列出项目里缺什么
  python check_migration.py --feature F01   只检查某个特性目录（名称包含该字符串）

做什么：把项目的配置与文档，对照当前 skill 的要求，列出「缺什么」，供用户按需迁移。
不做什么：不改任何文件；不判断文档内容是否正确；不要求整库一次迁完。
原则：只迁移**被改动的特性**。未触及的旧文档保持原样，下次修改时再跟上（见 references/upgrade.md）。
"""
import importlib.util as _ilu
import os
import re
import sys

_spec = _ilu.spec_from_file_location("_common", os.path.join(os.path.dirname(os.path.abspath(__file__)), "_common.py"))
_c = _ilu.module_from_spec(_spec)
_spec.loader.exec_module(_c)
find_root, load_config, emit, walk_files, rel = _c.find_root, _c.load_config, _c.emit, _c.walk_files, _c.rel
skill_version, compat = _c.skill_version, _c.compat

# 配置段 → 引入它的 skill 版本（0.1.0 为起始版本，之后新增的段在此登记）。
# 这里的「引入版本」是迁移提示的依据，每次新增配置段时同步更新，并写进 references/upgrade.md。
CONFIG_SECTIONS = {
    "adoption": ("0.1.0", "接入阶段（A 从零 / B 中途 / C 仅文档）"),
    "trace": ("0.1.0", "追溯检查（AC 编号格式）"),
    "git": ("0.1.0", "工作区与 git 检查（集成分支等）；不使用 git 流程可不配"),
    "budget": ("0.1.0", "规模预算"),
    "stale": ("0.1.0", "过期文档检查阈值"),
    "collab": ("0.1.0", "多人协作（spec 负责人、提交说明检查）"),
}
DOC_KEYS = {
    "constitution_dir": ("0.1.0", "宪法目录，计入 AI 必读集合"),
    "sdd_dir": ("0.1.0", "SDD 流程目录，计入 AI 必读集合"),
}
SDD_KEYS = {
    "requirements_index": ("0.2.0", "固定需求索引路径（已有 PRD/SRS 时配置；无独立 PRD 可留空并由用户判断）"),
    "requirements_mode": ("0.2.0", "需求来源模式（auto / index / interactive）"),
}
GATE_KEYS = {
    "scoped_checks": ("0.2.0", "按改动路径触发的受影响范围分层门禁（避免纯前端改动冷编译后端）"),
}
# 文档要求：(文件, 必须出现的元信息行或章节关键词, 说明)
HEADER_FP = {
    "cases.md": [("依据 spec 指纹", "用例依据 spec 的指纹（用 check_trace.py --fingerprint 生成）")],
    "plan.md": [("依据 spec 指纹", "plan 依据 spec 的指纹")],
    "tasks.md": [("依据 plan 指纹", "tasks 依据 plan 的指纹"), ("依据用例指纹", "tasks 依据用例的指纹")],
}
SECTIONS = {
    "spec.md": [("需求章节引用", "spec 必须引用已确认的需求章节"), ("需要确认", "spec 的「需要确认」表（Clarify 清零用）")],
    "plan.md": [("约束声明", "plan 必须声明适用红线（无则写「已核对，无适用红线」）"), ("实施分解", "tasks 的直接输入"), ("验证方式", "与用例对应")],
}
AC_RE = re.compile(r"\bAC-\d+\b")
RANGE_RE = re.compile(r"TC-[\w\-]+\s*[~～至到]\s*(?:TC-)?[\w\-]+")

# 缺口类别（与 references/upgrade.md 第 4 节「是否需用户确认」一致）
KIND_CONFIRM = "需用户确认"      # 会改变含义、绑定关系，或需要用户提供事实
KIND_DIRECT = "可直接补"          # 结构性缺失，补骨架不改变含义
KIND_GENERATE = "须脚本生成"      # 不得手写（指纹）
KIND_ORDER = (KIND_CONFIRM, KIND_GENERATE, KIND_DIRECT)


def read(p):
    return open(p, encoding="utf-8", errors="replace").read()


def header(text):
    return "\n".join(text.splitlines()[:25])


def has_heading(text, kw):
    """kw 是否出现在某个二/三级标题里（而不是正文随口提到）。"""
    return any(re.match(r"^#{2,3}\s", l) and kw in l for l in text.splitlines())


def meta_rows(text):
    """文档开头元信息表的「项」列（只看开头 25 行内的表格行）。"""
    out = []
    for l in text.splitlines()[:25]:
        if l.strip().startswith("|"):
            cells = [x.strip() for x in l.strip().strip("|").split("|")]
            if cells:
                out.append(cells[0])
    return out


def has_meta(text, kw):
    return any(kw in r for r in meta_rows(text))


def table_header_cols(text, must):
    """text 里是否存在一张表，表头同时含 must 里的所有列名。返回该表头的列列表，没有返回 None。"""
    for l in text.splitlines():
        if l.strip().startswith("|"):
            cells = [x.strip() for x in l.strip().strip("|").split("|")]
            if all(any(m in c for c in cells) for m in must):
                return cells
    return None


def classify_section(fname, kw):
    """章节缺口分类：约束声明需用户给出适用红线（事实），其余是结构骨架。"""
    if fname == "plan.md" and kw == "约束声明":
        return KIND_CONFIRM
    return KIND_DIRECT


def main():
    argv = sys.argv[1:]
    root = find_root()
    if not root:
        print("[错误] 未找到 .agents/doc-governance.yml；新项目请先走「新建」流程（references/bootstrap.md）")
        return 2
    cfg = load_config(root)
    cur = skill_version()
    n = 0

    # ---- 1 配置版本与结构 ----
    level, msg = compat(cfg.get("skill_version"), cur)
    if level == "unknown" and cfg.get("skill_version") is None:
        emit("提示", ".agents/doc-governance.yml", f"未记录 skill_version：请先读 references/release-notes.md 了解各版本变更，确认配置已按当前 skill 对齐后，再在配置顶部写入 `skill_version: {cur}`（写入即声明「已对齐」）", "references/upgrade.md")
        n += 1
    elif level in ("error", "warn", "info"):
        emit({"error": "错误", "warn": "警告", "info": "提示"}[level], ".agents/doc-governance.yml", msg, "references/upgrade.md")
        n += 1 if level != "info" else 0
    if "version" in cfg and "skill_version" not in cfg:
        emit("提示", ".agents/doc-governance.yml", "配置里的 `version` 是旧的占位字段，未被任何脚本使用；兼容性以 `skill_version` 为准", "references/upgrade.md")

    for sec, (since, why) in CONFIG_SECTIONS.items():
        if sec not in cfg:
            emit("提示", ".agents/doc-governance.yml", f"缺少配置段 `{sec}`（{why}，自 {since} 引入）：不需要可忽略，需要请参考 assets/doc-governance.example.yml", "references/upgrade.md")
    d = cfg.get("docs") or {}
    for k, (since, why) in DOC_KEYS.items():
        if k not in d:
            emit("提示", ".agents/doc-governance.yml", f"docs 段缺少 `{k}`（{why}，自 {since} 引入）：缺失时 AI 必读集合统计会偏小", "references/upgrade.md")
    sdd_cfg0 = cfg.get("sdd") or {}
    if sdd_cfg0:
        for k, (since, why) in SDD_KEYS.items():
            if k not in sdd_cfg0:
                emit("提示", ".agents/doc-governance.yml", f"sdd 段可选新字段 `{k}`（{why}，自 {since} 引入）：不需要可忽略", "references/upgrade.md")
    g_cfg0 = cfg.get("gates") or {}
    if g_cfg0:
        for k, (since, why) in GATE_KEYS.items():
            if k not in g_cfg0:
                emit("提示", ".agents/doc-governance.yml", f"gates 段可选新字段 `{k}`（{why}，自 {since} 引入）：多模块或跨栈项目建议按需配置", "references/upgrade.md")
    if (cfg.get("git") is not None) and not (cfg.get("git") or {}).get("integration_branch"):
        emit("警告", ".agents/doc-governance.yml", "git 段缺少 integration_branch：check_worktree.py 无法运行（集成分支名各项目不同，本 skill 不假设默认值）", "references/workspace-git.md"); n += 1

    # ---- 1b 内置 Rigour 规则（项目规则源必须逐字包含）----
    gcfg = cfg.get("gates") or {}
    if gcfg and gcfg.get("require_builtin_rules", True):
        try:
            src_p = os.path.join(root, gcfg.get("rules_source", "AGENTS.md"))
            _txt = read(src_p) if os.path.exists(src_p) else ""
            _lines = {mm.group(1).strip() for ln in _txt.splitlines() if (mm := re.match(r"^- ((?:Never|Always|Every|Must)\b.*)$", ln.strip()))}
            _miss = []
            for _r in _c.builtin_rules():
                _t, _m2 = _c.expand_rule(_r, cfg)
                if not _m2 and _t not in _lines:
                    _miss.append(_r["id"])
            if _miss:
                emit("警告", gcfg.get("rules_source", "AGENTS.md"), f"规则源缺少内置 Rigour 规则 {', '.join(_miss)}（需逐字写入，措辞不得改；写入后运行 `rigour rules` 登记）。这是需用户确认的项：规则会约束开发行为", "references/rigour-gates.md"); n += 1
        except Exception as _e:   # 不得静默：内置规则检查失效时必须让用户看到，否则「必加」形同虚设
            emit("警告", gcfg.get("rules_source", "AGENTS.md"), f"内置 Rigour 规则检查未能执行（{type(_e).__name__}: {_e}）：请检查 assets/builtin-rules.yml 与 PyYAML 是否可用", "references/rigour-gates.md"); n += 1

    # ---- 2 文档按特性迁移 ----
    sdd = cfg.get("sdd") or {}
    pat = sdd.get("spec_dir_pattern") or d.get("spec_dir_pattern") or ""
    only = argv[argv.index("--feature") + 1] if "--feature" in argv else None
    feats = []
    for path in walk_files(root, exts=("spec.md",), exempt=set(d.get("exempt_dirs", []))):
        if os.path.basename(path) != "spec.md" or "templates" in rel(root, path).split("/"):
            continue
        fd = os.path.dirname(path)
        if only and only not in rel(root, fd):
            continue
        feats.append(fd)
    ad = cfg.get("adoption") or {}
    mode = (ad.get("mode") or "A").upper()
    if mode == "B":
        adopted = set(ad.get("adopted_features") or [])
        feats = [f for f in feats if os.path.basename(f) in adopted or any(os.path.basename(f).startswith(a) for a in adopted)]
    if mode == "C":
        print("-- 接入阶段 C 仅文档：不做特性迁移检查")
        feats = []

    gaps = {}
    for fd in sorted(feats):
        loc = rel(root, fd)
        miss = []
        for fname, items in SECTIONS.items():
            p = os.path.join(fd, fname)
            if os.path.exists(p):
                t = read(p)
                for kw, why in items:
                    if not has_heading(t, kw):
                        miss.append((fname, f"缺章节「{kw}」：{why}", classify_section(fname, kw)))
        spec_p = os.path.join(fd, "spec.md")
        if os.path.exists(spec_p) and not AC_RE.search(read(spec_p)):
            miss.append(("spec.md", "验收标准没有 `AC-n` 编号：下游无法精确关联（改编号属 C2 级变更，会改变绑定关系，见 change-mechanism.md）", KIND_CONFIRM))
        for fname, items in HEADER_FP.items():
            p = os.path.join(fd, fname)
            if os.path.exists(p):
                tx = read(p)
                for kw, why in items:
                    if not has_meta(tx, kw):
                        miss.append((fname, f"头部缺「{kw}」：{why}；用 check_trace.py --fingerprint 生成，不得手写", KIND_GENERATE))
        for fname in ("cases.md",):
            if not os.path.exists(os.path.join(fd, fname)) and os.path.exists(os.path.join(fd, "plan.md")):
                miss.append((fname, "缺少测试用例表：每条 AC 至少一条用例（references/test-cases.md）；用例由模型派生，用户抽查", KIND_CONFIRM))
        # (0) 元信息不设手工版本号：多人修改同一文档时版本号必然冲突，版本与修订历史由 git 承担
        for fname in ("spec.md", "plan.md", "tasks.md", "cases.md"):
            fp0 = os.path.join(fd, fname)
            if os.path.exists(fp0) and has_meta(read(fp0), "版本"):
                miss.append((fname, "元信息含手工版本号「版本」：已不再使用，删除该行（版本与修订历史由 git 承担）", KIND_DIRECT))
        # 负责人：spec 元信息「负责人」须非空（collab.require_owner）
        sp0 = os.path.join(fd, "spec.md")
        if os.path.exists(sp0) and (cfg.get("collab") or {}).get("require_owner", True):
            owner = None
            for ln in read(sp0).splitlines()[:25]:
                mo = re.match(r"^\|\s*负责人\s*\|\s*([^|]*?)\s*\|", ln)
                if mo: owner = mo.group(1); break
            if not owner or owner.startswith("{{"):
                miss.append(("spec.md", "元信息缺少「负责人」或为空：spec 只由特性负责人修改（需向用户确认负责人是谁，不要猜）", KIND_CONFIRM))
        # (h) 文档里已有变更记录：不能直接删，先迁移到 git（识别规则在 check_history.py，保持单一实现）
        try:
            _hs = _ilu.spec_from_file_location("_hist", os.path.join(os.path.dirname(os.path.abspath(__file__)), "check_history.py"))
            _hm = _ilu.module_from_spec(_hs); _hs.loader.exec_module(_hm)
            for fname in ("spec.md", "plan.md", "tasks.md", "cases.md"):
                fph = os.path.join(fd, fname)
                if os.path.exists(fph):
                    hits = _hm.scan(read(fph))
                    if hits:
                        cnt = sum(len(h["entries"]) for h in hits)
                        todos = sum(1 for h in hits for e in h["entries"] if _hm.classify(e) == "待办/未决")
                        kinds = "、".join(sorted({h["kind"] for h in hits}))
                        extra = f"，其中 {todos} 条待办/未决须先落到 spec/tasks 再删，否则随小节丢失" if todos else ""
                        miss.append((fname, f"含变更记录（{kinds}，{len(hits)} 处，约 {cnt} 条{extra}）：先按 history-migration.md 按去向迁移，用户确认后再删，不要直接删", KIND_CONFIRM))
        except Exception as _e:   # 可选增强，失效不影响其他检查，但不静默：让用户知道变更记录识别没有执行
            emit("提示", rel(root, fd), f"变更记录识别未能执行（{type(_e).__name__}: {_e}）：请检查 scripts/check_history.py 是否存在", "references/history-migration.md")
        # --- 以下为已有日常检查在升级时提前提示（同一规则，不新增要求）---
        spec_p = os.path.join(fd, "spec.md")
        # (a) spec「需要确认」表头应为 编号/问题/影响/状态，Clarify 清零检查依赖「状态」列
        if os.path.exists(spec_p):
            st = read(spec_p)
            if has_heading(st, "需要确认") and table_header_cols(st, ["问题", "状态"]) is None:
                miss.append(("spec.md", "「需要确认」不是带「状态」列的表：Clarify 清零检查无法判断未决项（模板表头：编号/问题/影响/状态）", KIND_DIRECT))
        # (b) tasks 表头需含「编号」「状态」「分支」；关联用例列逐个列编号，不用范围写法
        tp = os.path.join(fd, "tasks.md")
        if os.path.exists(tp):
            tt = read(tp)
            cols = table_header_cols(tt, ["编号", "状态"])
            if cols is None:
                miss.append(("tasks.md", "没有含「编号」「状态」列的任务表：任务与迭代、git 一致性检查都依赖它", KIND_DIRECT))
            else:
                if not any("分支" in c for c in cols):
                    miss.append(("tasks.md", "任务表缺「分支」列：工作区与 git 检查无法核对任务分支", KIND_DIRECT))
                if not any("用例" in c or "验收" in c for c in cols):
                    miss.append(("tasks.md", "任务表缺「验收（关联用例）」列：任务与用例无法绑定，变更传导会漏任务", KIND_CONFIRM))
            rng = RANGE_RE.search(tt)
            if rng:
                miss.append(("tasks.md", f"关联用例用了范围写法（{rng.group(0)}）：范围会让绑定模糊，请改为逐个列出编号（会影响任务与用例的绑定，须确认）", KIND_CONFIRM))
        # (c) cases.md：用例表须含「关联验收」列；执行记录须含「分支」「提交」「用例指纹」
        cp = os.path.join(fd, "cases.md")
        if os.path.exists(cp):
            ct = read(cp)
            if table_header_cols(ct, ["用例编号", "关联验收"]) is None:
                miss.append(("cases.md", "用例表缺「用例编号」「关联验收」列：用例无法绑定验收标准", KIND_CONFIRM))
            if has_heading(ct, "执行记录"):
                ex = table_header_cols(ct, ["轮次", "分支"])
                if ex is None:
                    miss.append(("cases.md", "「执行记录」缺含「轮次」「分支」的表：没有分支与提交的验证不作数", KIND_DIRECT))
                else:
                    for need in ("提交", "用例指纹"):
                        if not any(need in c for c in ex):
                            miss.append(("cases.md", f"执行记录表缺「{need}」列：" + ("无法定位验证对象" if need == "提交" else "用例变更后无法判断旧结果是否失效") , KIND_DIRECT))
            else:
                miss.append(("cases.md", "缺「执行记录」章节：验证结果需要记录分支、提交与用例指纹", KIND_DIRECT))
        # (d) plan.md 的「目标与范围」引用的 AC 必须存在于 spec
        pp = os.path.join(fd, "plan.md")
        if os.path.exists(pp) and os.path.exists(spec_p):
            ptxt, stxt = read(pp), read(spec_p)
            m = re.search(r"^#{2,3}\s*[\d\.]*\s*目标与范围\s*$(.*?)(?=^#{2,3}\s|\Z)", ptxt, re.M | re.S)
            if m:
                bad = sorted(set(AC_RE.findall(m.group(1))) - set(AC_RE.findall(stxt)))
                if bad:
                    miss.append(("plan.md", f"「目标与范围」引用了 spec 中不存在的 {', '.join(bad)}", KIND_CONFIRM))
        if miss:
            gaps[loc] = miss
    totals = {k: 0 for k in KIND_ORDER}
    for loc, miss in gaps.items():
        cnt = {k: sum(1 for m in miss if m[2] == k) for k in KIND_ORDER}
        for k in KIND_ORDER:
            totals[k] += cnt[k]
        summary = "，".join(f"{k} {cnt[k]}" for k in KIND_ORDER if cnt[k])
        emit("提示", loc, f"相对当前 skill 有 {len(miss)} 项缺口（{summary}）；仅在该特性被修改时迁移，未触及不必改", "references/upgrade.md")
        for k in KIND_ORDER:
            for fname, why, kind in miss:
                if kind == k:
                    print(f"      [{k}] {fname}：{why}")
        n += 1

    tot = "，".join(f"{k} {totals[k]}" for k in KIND_ORDER)
    print(f"-- 完成：skill {cur}，配置记录 {cfg.get('skill_version') or '未记录'}；检查特性 {len(feats)} 个，{len(gaps)} 个有缺口（{tot or '无'}）。本脚本只读，迁移由用户确认后按特性进行。")
    return 0


if __name__ == "__main__":
    sys.exit(main())
