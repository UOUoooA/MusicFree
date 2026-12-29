"""T 追溯与变更影响检查（只读）。

用法：
  python check_trace.py                      检查指纹过期、AC 覆盖、任务关联（默认）
  python check_trace.py --fingerprint <文件> <段>   打印指纹，供写回文档头部。段取 spec、cases 或 plan
  python check_trace.py --impact AC-1 AC-3   列出被这些 AC 绑定的用例、任务、迭代条目（变更传导清单）

指纹：对「验收标准段」「用例表段」，或 plan 的「实施分解 + 验证方式」两段的规范化文本取 SHA-256 前 10 位。规范化＝去掉空白与行首引用符号。
只读：不修改任何文件，指纹由本脚本输出，模型不得手写。
"""
import hashlib
import importlib.util as _ilu
import os
import re
import sys

_spec = _ilu.spec_from_file_location("_common", os.path.join(os.path.dirname(os.path.abspath(__file__)), "_common.py"))
_c = _ilu.module_from_spec(_spec)
_spec.loader.exec_module(_c)
bootstrap, emit, walk_files, rel = _c.bootstrap, _c.emit, _c.walk_files, _c.rel


RANGE_RE = re.compile(r"TC-[\w\-]+\s*[~～至到]\s*(?:TC-)?[\w\-]+")


def section(text, title_re):
    """取某个二/三级标题下的正文，直到下一个同级或更高级标题。"""
    m = re.search(r"^(#{2,3})\s*[\d\.]*\s*" + title_re + r"\s*$(.*?)(?=^#{1,3}\s|\Z)", text, re.M | re.S)
    return m.group(2) if m else None


def normalize(s):
    out = []
    for line in s.splitlines():
        if line.lstrip().startswith(">"):          # 说明性引用不参与指纹
            continue
        line = re.sub(r"\s+", "", line)
        if line:
            out.append(line)
    return "\n".join(out)


def plan_fp_text(text):
    """plan 对 tasks 有意义的两段：实施分解 + 验证方式。任一缺失返回 None。
    只取这两段，使 plan 其他小节的小改动不会让 tasks 被提示过期。"""
    a = section(text, "实施分解")
    b = section(text, "验证方式")
    if a is None or b is None:
        return None
    return a + "\n" + b


def fp(text):
    return hashlib.sha256(normalize(text).encode("utf-8")).hexdigest()[:10]


def read(path):
    return open(path, encoding="utf-8", errors="replace").read()


def header_value(text, key):
    head = "\n".join(text.splitlines()[:20])
    m = re.search(r"\|\s*" + re.escape(key) + r"\s*\|\s*([^|\n]*?)\s*\|", head)
    return m.group(1) if m else None


def table_rows(block, require=()):
    """解析 Markdown 表。require 非空时，只认表头含全部这些列名的表，其余表（如元信息表）整张跳过。"""
    header, rows, skipping = None, [], False
    for l in (block or "").splitlines():
        if not l.strip().startswith("|"):
            if header is not None and rows:
                break                       # 目标表结束
            header, skipping = (None, False) if not rows else (header, skipping)
            continue
        cells = [x.strip() for x in l.strip().strip("|").split("|")]
        if header is None:
            if require and not all(any(r in c for c in cells) for r in require):
                skipping = True
                continue
            header, skipping = cells, False
            continue
        if skipping:
            continue
        if set("".join(cells)) <= set("-: "):
            continue
        rows.append(dict(zip(header, cells)))
    return header or [], rows


def feature_dirs(root, cfg):
    """含 spec.md 的目录。"""
    out = []
    exempt = set((cfg.get("docs") or {}).get("exempt_dirs", []))
    for path in walk_files(root, exts=("spec.md",), exempt=exempt):
        if os.path.basename(path) != "spec.md":
            continue
        parts = rel(root, path).split("/")
        if "templates" in parts:
            continue
        out.append(os.path.dirname(path))
    return sorted(out)


def spec_acs(spec_text, ac_re):
    body = section(spec_text, "验收标准") or ""
    acs = {}
    for line in body.splitlines():
        m = re.search(r"(" + ac_re + r")", line)
        if m and line.lstrip().startswith(("-", "*", "|", "1", "2", "3", "4", "5", "6", "7", "8", "9")):
            acs.setdefault(m.group(1), line.strip())
    return acs


def main():
    argv = sys.argv[1:]
    root, cfg = bootstrap()
    tr = cfg.get("trace") or {}
    ad = cfg.get("adoption") or {}
    mode = (ad.get("mode") or "A").upper()
    ac_re = tr.get("ac_pattern") or r"AC-\d+"

    if "--fingerprint" in argv:
        i = argv.index("--fingerprint")
        path, kind = argv[i + 1], argv[i + 2]
        path = path if os.path.isabs(path) else os.path.join(root, path)
        text = read(path)
        if kind == "plan":
            blk = plan_fp_text(text)
            if blk is None:
                print(f"未找到「实施分解」或「验证方式」章节：{path}"); return 2
            print(fp(blk)); return 0
        title = {"spec": "验收标准", "cases": "用例表"}.get(kind)
        if not title:
            print("段只能取 spec、cases 或 plan"); return 2
        blk = section(text, title)
        if blk is None:
            print(f"未找到「{title}」章节：{path}"); return 2
        print(fp(blk)); return 0

    if mode == "C" or tr.get("enabled") is False:
        print("-- 追溯检查已关闭（接入阶段 C 仅文档，或 trace.enabled=false）")
        return 0

    adopted = set(ad.get("adopted_features") or [])
    dirs = feature_dirs(root, cfg)
    if mode == "B":
        dirs = [d for d in dirs if os.path.basename(d) in adopted or any(os.path.basename(d).startswith(a) for a in adopted)]
        if not dirs:
            print("-- 接入阶段 B 中途：adoption.adopted_features 内没有匹配的特性目录，未检查任何特性")
            return 0

    # ---- 收集 ----
    info = {}
    for d in dirs:
        spec = read(os.path.join(d, "spec.md"))
        acs = spec_acs(spec, ac_re)
        cases_p, tasks_p, plan_p = (os.path.join(d, n) for n in ("cases.md", "tasks.md", "plan.md"))
        info[d] = {
            "spec": spec, "acs": acs, "spec_fp": fp(section(spec, "验收标准") or ""),
            "cases": read(cases_p) if os.path.exists(cases_p) else None,
            "tasks": read(tasks_p) if os.path.exists(tasks_p) else None,
            "plan": read(plan_p) if os.path.exists(plan_p) else None,
        }

    # ---- --impact ----
    if "--impact" in argv:
        wanted = [a for a in argv[argv.index("--impact") + 1:] if not a.startswith("--")]
        if not wanted:
            print("用法：--impact AC-1 AC-3"); return 2
        print("变更传导清单（只更新下列被绑定条目，其余不动）：")
        for d, x in info.items():
            hit = [a for a in wanted if a in x["acs"]]
            if not hit:
                continue
            loc = rel(root, d)
            print(f"\n[{loc}] 涉及 {', '.join(hit)}")
            tcs = []
            if x["cases"]:
                _, rows = table_rows(section(x["cases"], "用例表"), require=("用例编号", "关联验收"))
                for r in rows:
                    ref = r.get("关联验收", "")
                    if any(a in ref for a in hit):
                        tcs.append(r.get("用例编号", ""))
                print("  用例：", ", ".join(tcs) if tcs else "（没有绑定的用例——覆盖缺口，需补）")
            else:
                print("  用例：（cases.md 不存在）")
            if x["tasks"] is not None:
                _, rows = table_rows(x["tasks"], require=("编号", "状态"))
                ts = []
                for r in rows:
                    ref = next((v for k, v in r.items() if "用例" in k or "验收" in k), "")
                    if any(tc and tc in ref for tc in tcs):
                        ts.append(f"{r.get('编号','')}（{r.get('状态','')}）")
                    elif RANGE_RE.search(ref):
                        ts.append(f"{r.get('编号','')}（{r.get('状态','')}；用范围写法「{RANGE_RE.search(ref).group(0)}」，无法精确判断是否绑定，请人工核对并改为逐个列出）")
                print("  任务：", ", ".join(ts) if ts else "（没有绑定的任务）", "← 已关闭的请重新打开，不新建")
            if x["plan"] is not None:
                print("  plan：仅当方案受影响才改相关小节，不整份重写")
        print("\n迭代：仅 C3 范围变化且用户确认后调整；否则不动。")
        return 0

    # ---- 默认检查 ----
    n = 0
    for d, x in info.items():
        loc = rel(root, d)
        acs = x["acs"]
        if not acs:
            emit("警告", f"{loc}/spec.md", "验收标准没有编号（需写成 AC-n，每条一行）：下游无法精确关联", "references/closed-loop.md"); n += 1

        # 用例
        if x["cases"] is None:
            emit("提示", f"{loc}", "没有 cases.md：该特性还没有测试用例", "references/test-cases.md")
            continue
        header, rows = table_rows(section(x["cases"], "用例表"), require=("用例编号", "关联验收"))
        covered = set()
        for r in rows:
            ref = r.get("关联验收", "")
            ids = re.findall(ac_re, ref)
            tc = r.get("用例编号", "")
            if not ids:
                emit("警告", f"{loc}/cases.md", f"用例 {tc} 没有关联验收标准", "references/test-cases.md"); n += 1
            for a in ids:
                if a not in acs:
                    emit("警告", f"{loc}/cases.md", f"用例 {tc} 指向不存在的 {a}", "references/test-cases.md"); n += 1
                covered.add(a)
        for a in acs:
            if a not in covered and "已删除" not in acs[a]:
                emit("警告", f"{loc}/spec.md", f"{a} 没有任何用例覆盖", "references/test-cases.md"); n += 1

        # 指纹：用例、plan 依据 spec
        for name, key in (("cases", "依据 spec 指纹"), ("plan", "依据 spec 指纹")):
            txt = x[name]
            if txt is None:
                continue
            rec = header_value(txt, key)
            if not rec or rec.startswith("{{"):
                emit("提示", f"{loc}/{name}.md", f"未记录「{key}」：请用 check_trace.py --fingerprint 生成后写入", "references/closed-loop.md")
            elif rec != x["spec_fp"]:
                emit("警告", f"{loc}/{name}.md", f"依据 spec 指纹 {rec} ≠ 当前 {x['spec_fp']}：spec 验收标准已变更，先看 --impact，只改被绑定条目；若无条目受影响则只刷新指纹", "references/change-mechanism.md"); n += 1

        # tasks 依据 plan（实施分解 + 验证方式）
        if x["tasks"] is not None and x["plan"] is not None:
            ptxt = plan_fp_text(x["plan"])
            if ptxt is None:
                emit("提示", f"{loc}/plan.md", "缺少「实施分解」或「验证方式」章节：tasks 无法记录依据 plan 指纹", "references/plan.md")
            else:
                plan_fp = fp(ptxt)
                rec = header_value(x["tasks"], "依据 plan 指纹")
                if not rec or rec.startswith("{{"):
                    emit("提示", f"{loc}/tasks.md", "未记录「依据 plan 指纹」：请用 check_trace.py --fingerprint <plan.md> plan 生成后写入", "references/closed-loop.md")
                elif rec != plan_fp:
                    emit("警告", f"{loc}/tasks.md", f"依据 plan 指纹 {rec} ≠ 当前 {plan_fp}：plan 的实施分解或验证方式已变更，受影响任务应重新打开，不新建任务；若无任务受影响只刷新指纹", "references/change-mechanism.md"); n += 1

        # tasks 依据用例
        cases_fp = fp(section(x["cases"], "用例表") or "")
        if x["tasks"] is not None:
            rec = header_value(x["tasks"], "依据用例指纹")
            if not rec or rec.startswith("{{"):
                emit("提示", f"{loc}/tasks.md", "未记录「依据用例指纹」", "references/closed-loop.md")
            elif rec != cases_fp:
                emit("警告", f"{loc}/tasks.md", f"依据用例指纹 {rec} ≠ 当前 {cases_fp}：用例已变更，受影响任务应重新打开，不新建任务", "references/change-mechanism.md"); n += 1
            _, trows = table_rows(x["tasks"], require=("编号", "状态"))
            known = {r.get("用例编号", "") for r in rows}
            for r in trows:
                ref = next((v for k, v in r.items() if "用例" in k or "验收" in k), "")
                if RANGE_RE.search(ref):
                    emit("警告", f"{loc}/tasks.md", f"任务 {r.get('编号','')} 用范围写法关联用例（{RANGE_RE.search(ref).group(0)}）：范围会让绑定模糊、漏检不存在的用例并漏掉传导，请改为逐个列出编号", "references/test-cases.md"); n += 1
                for tc in re.findall(r"TC-[\w\-]+", ref):
                    if tc not in known:
                        emit("警告", f"{loc}/tasks.md", f"任务 {r.get('编号','')} 关联的用例 {tc} 不存在", "references/closed-loop.md"); n += 1

        # 执行记录：用例指纹与当前不一致 → 失效
        blk = section(x["cases"], "执行记录") or ""
        eh, erows = table_rows(blk, require=("轮次", "用例指纹"))
        for r in erows:
            f = r.get("用例指纹", "")
            if f and f != cases_fp:
                emit("警告", f"{loc}/cases.md", f"执行记录（轮次 {r.get('轮次','')}）的用例指纹 {f} 已过期：用例变更后该结果失效，需重验", "references/change-mechanism.md"); n += 1

    # 迭代汇总与 tasks 一致性（只检查迭代里引用的任务编号是否存在）
    all_tasks = {}
    for d, x in info.items():
        if x["tasks"] is not None:
            for r in table_rows(x["tasks"], require=("编号", "状态"))[1]:
                all_tasks[r.get("编号", "")] = r.get("状态", "")
    exempt = set((cfg.get("docs") or {}).get("exempt_dirs", []))
    for path in walk_files(root, exts=("iteration.md",), exempt=exempt):
        if os.path.basename(path) != "iteration.md" or "templates" in rel(root, path).split("/"):
            continue
        for r in table_rows(section(read(path), "范围"), require=("任务", "状态"))[1]:
            tid = r.get("任务", "")
            if tid and tid in all_tasks and r.get("状态") and r.get("状态") != all_tasks[tid]:
                emit("警告", rel(root, path), f"任务 {tid} 在迭代里为「{r.get('状态')}」，tasks.md 为「{all_tasks[tid]}」：以 tasks.md 为准，请修正迭代汇总", "references/iteration.md"); n += 1
            elif tid and tid not in all_tasks:
                emit("提示", rel(root, path), f"迭代引用的任务 {tid} 在已检查的 tasks.md 中未找到")

    print(f"-- 完成，共 {n} 项需处理（提示项未计入）；接入阶段 {mode}，检查特性 {len(info)} 个")
    return 0


if __name__ == "__main__":
    sys.exit(main())
