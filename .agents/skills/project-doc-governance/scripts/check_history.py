"""H 已有变更记录识别与归档提交说明草稿（只读，不改文件、不执行 git）。

用法：
  python check_history.py                    列出文档里疑似变更记录（位置、形态、条目数、建议分类）
  python check_history.py --draft <文件>      为某文档生成「归档提交说明」草稿文本（只打印，不写文件、不执行 git）
  python check_history.py --path <子路径>     只检查某目录

识别只给线索：是否真有价值、迁到哪、能否删除，由用户判断。流程见 references/history-migration.md。
"""
import importlib.util as _ilu
import os
import re
import sys

_spec = _ilu.spec_from_file_location("_common", os.path.join(os.path.dirname(os.path.abspath(__file__)), "_common.py"))
_c = _ilu.module_from_spec(_spec)
_spec.loader.exec_module(_c)
bootstrap, emit, walk_files, rel, is_doc = _c.bootstrap, _c.emit, _c.walk_files, _c.rel, _c.is_doc

# 章节标题：变更记录类
HEAD_RE = re.compile(r"^(#{1,4})\s*[\d\.]*\s*(变更记录|修订记录|修订历史|变更历史|变更日志|更新日志|版本历史|Change ?log|Revision History)\s*$", re.I)
# 修订表表头：同时含「日期/版本」类列与「说明/内容/原因」类列
TABLE_DATE_KEYS = ("日期", "时间", "版本", "date", "version")
TABLE_DESC_KEYS = ("说明", "内容", "原因", "修改", "变更", "描述", "备注", "description", "change")
# 行内：「v1.2：…」「2026-12-01 修改…」
INLINE_RE = re.compile(r"^\s*[-*]\s*(?:v\d+(?:\.\d+)+|\d{4}-\d{2}-\d{2})\s*[:：\-—]?\s*\S+")
VERSION_RE = re.compile(r"\bv?(\d+\.\d+(?:\.\d+)?)\b")
# 决策 = 有「为什么」：原因、取舍、选型。只说「改为 X」只是事实变化，不是决策。
REASON_KW = re.compile(r"因为|由于|原因|取舍|避免|否则|以免|为了|导致|所以|因此|选型|权衡|对比|优于|不如|代价|风险在于")
CHANGE_KW = re.compile(r"改为|改用|替代|不再|弃用|废弃|迁移至|采用|切到|调整为|统一为")
DECISION_KW = REASON_KW   # 兼容旧名
NOISE_KW = re.compile(r"^(无|-|—|修订|修改|更新|初稿|创建|新增文档|整理)\s*$")
# 日期小节：二/三级标题以日期开头，如「## 2026-12-24 修正线上二期业务路径」
DATED_HEAD_RE = re.compile(r"^(#{2,3})\s*(\d{4})[-/.年](\d{1,2})[-/.月](\d{1,2})日?\s*(.*)$")
TODO_KW = re.compile(r"尚未|未完成|未进行|未验证|未做|待验证|待确认|待补|需核对|需重制|需验证|需确认|需要确认|后续需|仍需|暂未|还没")
EVIDENCE_KW = re.compile(r"返回\s*(?:HTTP|JSON|HTML|\d)|HTTP\s*\d{3}|业务码|通过(?:了)?$|可编译|已编译|编译并链接|脚本通过|TLS 校验成功|校验成功|测试通过|构建成功")



# 分类 → 建议去向。只是建议；落到哪份 SDD 文档、是否回写，由用户确认
DESTINATION = {
    "待办/未决": "spec 的「需要确认」表 / tasks / 验证记录（最不能丢，须先落地再删）",
    "决策": "ADR（docs/adr/NNNN-标题.md，只增不改）",
    "当前事实": "改写成不带日期的现行描述，留在本文或对应 SDD 文档（改写须经用户确认，按变更机制判级）",
    "验证流水": "不留文档，归归档提交说明",
    "版本节点": "带说明的 git 标签",
    "修订说明": "归档提交说明",
    "可删": "用户确认后删除",
}
DEST_ORDER = ("待办/未决", "决策", "当前事实", "版本节点", "验证流水", "修订说明", "可删")


def read(p):
    return open(p, encoding="utf-8", errors="replace").read()


def table_rows(lines):
    """从若干行里解析 Markdown 表；返回 (表头, 行字典列表)。"""
    header, rows = None, []
    for l in lines:
        if not l.strip().startswith("|"):
            continue
        cells = [x.strip() for x in l.strip().strip("|").split("|")]
        if header is None:
            header = cells
            continue
        if set("".join(cells)) <= set("-: "):
            continue
        rows.append(dict(zip(header, cells)))
    return header or [], rows


DATE_CELL = re.compile(r"^\d{4}[-/.年]\d{1,2}([-/.月]\d{1,2}日?)?$")
VER_CELL = re.compile(r"^v?\d+\.\d+(\.\d+)?$", re.I)


def description_of(entry_text):
    """取条目里真正描述修改的那段文字。
    表格条目用 ' | ' 拼接，最后一个非空单元格是说明（前面是版本、日期、修改人）；
    其余条目整体作为说明，并去掉开头的版本号或日期。"""
    t = entry_text.strip()
    if " | " in t:
        cells = [c.strip() for c in t.split(" | ") if c.strip()]
        # 去掉纯版本号、纯日期的单元格后，取最后一格
        cells = [c for c in cells if not (DATE_CELL.match(c) or VER_CELL.match(c))]
        return cells[-1] if cells else ""
    return re.sub(r"^\s*(?:v?\d+(?:\.\d+)+|\d{4}[-/.]\d{1,2}(?:[-/.]\d{1,2})?)\s*[:：\-—]?\s*", "", t)


def classify(entry_text):
    """条目分类建议（按去向）：待办/未决 / 决策 / 版本节点 / 验证流水 / 当前事实 / 修订说明 / 可删。只是建议，以用户确认为准。
    优先级：待办/未决 > 决策 > 版本节点 > 验证流水 > 当前事实 > 修订说明。
    「待办/未决」排最前：最容易被遗忘，也最不能随记录一起删掉。"""
    t = entry_text.strip()
    desc = description_of(t)
    flat = re.sub(r"[\s\d\.\-:：/vV|]+", "", desc)
    if not flat or NOISE_KW.match(flat):
        return "可删"
    if TODO_KW.search(desc):
        return "待办/未决"
    # 决策必须有「为什么」；变化 + 原因 = 决策，仅有变化 = 当前事实
    if REASON_KW.search(desc) and len(flat) >= 8:
        return "决策"
    if VERSION_RE.search(t) and re.search(r"发布|上线|定版|对外|release", t, re.I):
        return "版本节点"
    if EVIDENCE_KW.search(desc) and not re.search(r"改为|改用|切到|调整为|统一为|仅对|保留|新增|删除|不再", desc):
        return "验证流水"
    if re.search(r"改为|改用|切到|调整为|统一为|仅对|保留|新增|删除|不再|默认|必须|应当|使用", desc):
        return "当前事实"
    return "修订说明"


REV_WHO_KEYS = ("修改人", "修订人", "作者", "变更人", "更新人", "author", "editor", "reviewer")
REV_STRONG_DESC = ("修订内容", "修改内容", "修改说明", "变更内容", "变更说明", "变更记录", "更新内容", "修订说明", "changes")


def _ver_tuple(s):
    m = re.match(r"^v?(\d+)\.(\d+)(?:\.(\d+))?$", s.strip(), re.I)
    return tuple(int(x or 0) for x in m.groups()) if m else None


def looks_like_revision_table(hdr, rows):
    """多条证据组合判断是否为「文档修订记录」表，至少满足 2 条，避免把兼容矩阵、依赖表、排期表误判。
    证据：A 有「修改人/作者」类列；B 有「修订内容/修改说明」这类明确指向文档修改的说明列；
         C 日期/版本列的值单调递增或递减（修订记录按时间或版本排列）；D 日期/版本列全部是版本号或日期（而非 Android 8、vue 之类）。
    A 或 B 必须成立（明确指向「文档被修改」）；没有这类列、也没有「修订记录」类标题的修订表识别不到。"""
    if not rows:
        return False
    low = [h.lower() for h in hdr]
    A = any(any(k in h for k in REV_WHO_KEYS) for h in low)
    B = any(any(k in h for k in REV_STRONG_DESC) for h in low)
    idx = next((i for i, h in enumerate(low) if any(k in h for k in ("日期", "时间", "版本", "date", "version"))), None)
    C = D = False
    if idx is not None and idx < len(hdr):
        vals = [list(r.values())[idx].strip() for r in rows if len(r) > idx]
        vals = [v for v in vals if v]
        if len(vals) >= 2:
            D = all(DATE_CELL.match(v) or VER_CELL.match(v) for v in vals)
            keys = [(_ver_tuple(v) if VER_CELL.match(v) else tuple(int(x) for x in re.findall(r"\d+", v))) for v in vals]
            if D and all(k is not None for k in keys):
                C = keys == sorted(keys) or keys == sorted(keys, reverse=True)
    # A 或 B 是必要条件：只靠「版本/日期列递增」分不开修订表与排期表、依赖表，宁可漏报，也不误报
    return (A or B) and (A + B + C + D) >= 2


def split_sentences(s):
    """把一段话按句号切成句子。反引号包住的代码、引号里的内容不切；过短的碎片并入前一句。"""
    out, buf, in_code, in_quote = [], "", False, False
    for ch in s:
        buf += ch
        if ch == "`":
            in_code = not in_code
        elif ch == "“":
            in_quote = True
        elif ch == "”":
            in_quote = False
        elif ch in "。；;" and not in_code and not in_quote:
            out.append(buf.strip()); buf = ""
    if buf.strip():
        out.append(buf.strip())
    merged = []
    for x in out:
        if merged and len(re.sub(r"\W", "", x)) < 6:        # 碎片（如「此前旧路径返回 HTML 401。」之前的残句）并入前一句
            merged[-1] += x
        else:
            merged.append(x)
    return merged or [s.strip()]


def scan_dated_sections(text):
    """日期小节：同一文档里 ≥2 个以日期开头的二/三级标题，且日期单调排列（倒序或正序）。
    返回 {kind, start, end, entries, title, dates, order} 或 None。
    只认「单调」：过程记录按时间排列；「2026 年规划」「2026-Q1 目标」这类标题不会成序。"""
    lines = text.splitlines()
    heads = []                                           # (行号, 日期元组, 标题级别, 标题文字)
    in_fence = False
    for i, l in enumerate(lines):
        if l.strip().startswith("```"):
            in_fence = not in_fence
            continue
        if in_fence:
            continue
        m = DATED_HEAD_RE.match(l)
        if m:
            y, mo, d = int(m.group(2)), int(m.group(3)), int(m.group(4))
            if 1 <= mo <= 12 and 1 <= d <= 31:
                heads.append((i + 1, (y, mo, d), len(m.group(1)), (m.group(5) or "").strip()))
    if len(heads) < 2:
        return None
    ds = [h[1] for h in heads]
    if ds == sorted(ds, reverse=True):
        order = "倒序（新的在上）"
    elif ds == sorted(ds):
        order = "正序"
    else:
        return None                                      # 日期不成序：多半是会议纪要、里程碑等有意保留的时间线，不认
    if len(set(ds)) < 2:
        return None                                      # 全是同一天，不是随时间推移的记录
    entries = []
    for k, (ln, dt, lvl, title) in enumerate(heads):
        end = len(lines)
        for j in range(ln, len(lines)):                  # 到下一个同级或更高级标题
            mm = re.match(r"^(#{1,6})\s", lines[j])
            if mm and len(mm.group(1)) <= lvl:
                end = j
                break
        seg = [x.strip(" -*\t") for x in lines[ln:end] if x.strip() and not x.strip().startswith(("#", "<!--", "|", "---"))]
        for s in seg:                                    # 一个 bullet 常把「事实 / 验证流水 / 待办」写在一起，按句拆开分别归类，否则末尾的待办会被前面的流水盖掉
            for sent in split_sentences(s):
                entries.append(f"{dt[0]:04d}-{dt[1]:02d}-{dt[2]:02d} {title}｜{sent}" if title else f"{dt[0]:04d}-{dt[1]:02d}-{dt[2]:02d} {sent}")
    last_end = len(lines)
    lvl0 = heads[-1][2]
    for j in range(heads[-1][0], len(lines)):
        mm = re.match(r"^(#{1,6})\s", lines[j])
        if mm and len(mm.group(1)) <= lvl0:
            last_end = j
            break
    first, last = min(ds), max(ds)
    return {"kind": "日期小节", "start": heads[0][0], "end": last_end, "entries": entries,
            "title": f"{len(heads)} 个日期标题，{first[0]}-{first[1]:02d}-{first[2]:02d} ~ {last[0]}-{last[1]:02d}-{last[2]:02d}，{order}；若这是有意保留的时间线文档，应迁出到 ADR 或评审记录，而不是留在现行文档里",
            "dates": [h[1] for h in heads], "order": order}


def body_date_conflict(text):
    """正文里写的「更新日期：xxxx-xx-xx」与开头元信息表的「更新日期」是否矛盾。
    返回 (元信息日期, 正文日期, 正文行号) 或 None。只检测「不一致」，判断不了哪个对。"""
    lines = text.splitlines()
    meta = None
    for l in lines[:25]:
        m = re.match(r"^\|\s*更新日期\s*\|\s*(\d{4}[-/.]\d{1,2}[-/.]\d{1,2})\s*\|", l)
        if m:
            meta = m.group(1); break
    if not meta:
        return None
    norm = lambda s: tuple(int(x) for x in re.findall(r"\d+", s)[:3])
    # 元信息表之后才是正文：找到表格结束的位置（开头连续的表格行结束处），不写死行号
    start = 0
    seen_table = False
    for i, l in enumerate(lines[:40]):
        if l.strip().startswith("|"):
            seen_table = True
        elif seen_table and l.strip() == "":
            start = i + 1
            break
        elif seen_table and not l.strip().startswith("|"):
            start = i
            break
    in_fence = False
    for i, l in enumerate(lines[start:], start + 1):
        if l.strip().startswith("```"):
            in_fence = not in_fence
            continue
        if in_fence or l.strip().startswith("|"):
            continue
        m = re.search(r"(?:更新日期|最后更新|最近更新)\s*[：:]\s*(\d{4}[-/.]\d{1,2}[-/.]\d{1,2})", l)
        if m and norm(m.group(1)) != norm(meta):
            return (meta, m.group(1), i)
    return None


def scan(text):
    """返回 [{kind, start, end, entries:[原文...], title}]。start/end 为 1 起的行号。"""
    lines = text.splitlines()
    found = []
    i = 0
    while i < len(lines):
        m = HEAD_RE.match(lines[i])
        if m:                                              # 变更日志章节：到下一个同级或更高级标题
            level = len(m.group(1)); j = i + 1
            while j < len(lines):
                mm = re.match(r"^(#{1,6})\s", lines[j])
                if mm and len(mm.group(1)) <= level:
                    break
                j += 1
            seg = lines[i + 1:j]
            hdr, rows = table_rows(seg)
            entries = [" | ".join(v for v in r.values() if v) for r in rows] if rows else [l.strip(" -*\t") for l in seg if l.strip() and not l.strip().startswith(("#", "<!--", ">"))]
            found.append({"kind": "变更日志章节", "start": i + 1, "end": j, "entries": [e for e in entries if e], "title": m.group(2)})
            i = j
            continue
        if lines[i].strip().startswith("|"):               # 独立的修订表（不在上述章节里）
            j = i
            while j < len(lines) and lines[j].strip().startswith("|"):
                j += 1
            hdr, rows = table_rows(lines[i:j])
            low = [h.lower() for h in hdr]
            if not any("编号" in h or "用例" in h or "验收" in h for h in low) and looks_like_revision_table(hdr, rows):
                found.append({"kind": "修订表", "start": i + 1, "end": j, "entries": [" | ".join(v for v in r.values() if v) for r in rows if any(r.values())], "title": "表头：" + " / ".join(hdr)})
            i = j
            continue
        i += 1
    # 行内版本说明：连续 ≥3 行才算，避免误报普通列表
    run = []
    covered = [(f["start"], f["end"]) for f in found]
    for n, l in enumerate(lines, 1):
        if INLINE_RE.match(l) and not any(a <= n <= b for a, b in covered):
            run.append((n, l.strip(" -*\t")))
        else:
            if len(run) >= 3:
                found.append({"kind": "行内版本说明", "start": run[0][0], "end": run[-1][0], "entries": [x[1] for x in run], "title": "连续 %d 行以版本号或日期开头" % len(run)})
            run = []
    if len(run) >= 3:
        found.append({"kind": "行内版本说明", "start": run[0][0], "end": run[-1][0], "entries": [x[1] for x in run], "title": "连续 %d 行以版本号或日期开头" % len(run)})
    ds = scan_dated_sections(text)
    if ds and not any(f["start"] <= ds["start"] <= f["end"] for f in found):
        found.append(ds)
    return sorted(found, key=lambda f: f["start"])


def draft(root, path, items):
    """归档提交说明草稿：只打印文本，不写文件、不执行 git。条目按去向分组，待办/未决置顶。"""
    rp = rel(root, path)
    groups = {}
    for it in items:
        for e in it["entries"]:
            groups.setdefault(classify(e), []).append((it["kind"], it["start"], it["end"], e))
    n = sum(len(v) for v in groups.values())
    lines = [f"docs({os.path.basename(os.path.dirname(path)) or '文档'}): 归档变更记录至 git，原记录将在后续提交删除", "",
             f"来源：{rp}", f"共 {n} 条。以下按**去向**分组，括号里是建议，以用户确认为准。", ""]
    if "待办/未决" in groups:
        lines += [f"【必须先落地再删】待办/未决 {len(groups['待办/未决'])} 条 → {DESTINATION['待办/未决']}"]
        for _, s, e_, e in groups["待办/未决"]:
            lines.append(f"  - (第 {s}-{e_} 行) {e}")
        lines.append("")
    for k in DEST_ORDER:
        if k == "待办/未决" or k not in groups:
            continue
        lines.append(f"【{k}】{len(groups[k])} 条 → {DESTINATION[k]}")
        for _, s, e_, e in groups[k]:
            lines.append(f"  - (第 {s}-{e_} 行) {e}")
        lines.append("")
    lines += ["说明：以上记录迁移自文档，此后文档不再保留变更记录，历史以 git 为准。", "「当前事实」「待办/未决」两类不是历史，删除小节前必须已落到现行文档或 spec/tasks，否则信息会丢失。"]
    return "\n".join(lines)


def main():
    argv = sys.argv[1:]
    root, cfg = bootstrap()
    d = cfg.get("docs") or {}
    only = argv[argv.index("--path") + 1].replace("\\", "/") if "--path" in argv else None
    exempt = set(d.get("exempt_dirs", []))

    if "--draft" in argv:
        t = argv[argv.index("--draft") + 1]
        t = t if os.path.isabs(t) else os.path.join(root, t)
        if not os.path.isfile(t):
            print(f"文件不存在：{t}"); return 2
        items = scan(read(t))
        if not items:
            print("未识别到变更记录，无需归档。"); return 0
        print(draft(root, t, items)); return 0

    total, files, cats, conflicts = 0, 0, {}, 0
    for path in walk_files(root, exts=(".md",), exempt=exempt):
        r = rel(root, path)
        if only and not r.startswith(only):
            continue
        if not is_doc(root, path, cfg) or "templates" in r.split("/"):
            continue
        txt = read(path)
        cd = body_date_conflict(txt)               # 独立于变更记录识别：任何现行文档都可能出现正文与元信息日期矛盾
        if cd:
            conflicts += 1
            emit("警告", f"{r}:{cd[2]}", f"正文写「更新日期：{cd[1]}」，与开头元信息表的「更新日期 {cd[0]}」不一致：以 git 记录为准核对，修正其一（脚本只能发现不一致，判断不了哪个对）", "references/collaboration.md")
        items = scan(txt)
        if not items:
            continue
        files += 1
        for it in items:
            total += 1
            kinds = {}
            for e in it["entries"]:
                k = classify(e); kinds[k] = kinds.get(k, 0) + 1
                cats[k] = cats.get(k, 0) + 1
            summ = "，".join(f"{k} {kinds[k]}" for k in DEST_ORDER if k in kinds) or "无条目"
            emit("提示", f"{r}:{it['start']}-{it['end']}", f"{it['kind']}（{it['title']}），{len(it['entries'])} 条；按去向：{summ}", "references/history-migration.md")
            todos = [e for e in it["entries"] if classify(e) == "待办/未决"]
            if todos:
                print(f"      ⚠ 其中 {len(todos)} 条待办/未决（删除前必须先落到 spec/tasks/验证记录，否则随小节一起丢失）：")
                for e in todos[:5]:
                    print(f"        - {e.split('｜', 1)[-1][:80]}")
    cat = "，".join(f"{k} {v}" for k, v in cats.items()) or "无"
    print(f"-- 完成：{files} 份文档含疑似变更记录，共 {total} 处（按去向：{cat}）；{conflicts} 份文档正文日期与元信息矛盾。只是线索，迁移前先 --draft 生成归档说明草稿，用户确认后再迁移与删除。")
    return 0


if __name__ == "__main__":
    sys.exit(main())
