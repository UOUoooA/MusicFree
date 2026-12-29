"""W 工作区与 git 检查（只读）。用法：python check_worktree.py [--task T-F01-01]

只运行只读 git 命令（rev-parse、status、branch、log、merge-base、worktree list），不做任何写操作。
git 调用集中在 run_git()，便于测试时替换。
"""
import importlib.util as _ilu
import os
import re
import subprocess
import sys

_spec = _ilu.spec_from_file_location("_common", os.path.join(os.path.dirname(os.path.abspath(__file__)), "_common.py"))
_c = _ilu.module_from_spec(_spec)
_spec.loader.exec_module(_c)
bootstrap, emit, walk_files, rel = _c.bootstrap, _c.emit, _c.walk_files, _c.rel

READONLY = {"rev-parse", "status", "branch", "log", "merge-base", "worktree", "for-each-ref", "symbolic-ref"}
STATUS_ORDER = ["待开始", "开发中", "已验证", "已合入", "已复验", "已关闭"]


def run_git(root, *args):
    """只允许只读子命令。返回 (returncode, stdout)。"""
    if not args or args[0] not in READONLY:
        raise ValueError(f"禁止的 git 子命令：{args[:1]}")
    if args[0] == "worktree" and (len(args) < 2 or args[1] != "list"):
        raise ValueError("worktree 只允许 list")
    if args[0] == "branch" and any(a in ("-d", "-D", "-m", "-M", "-c", "-C", "--delete") for a in args):
        raise ValueError("branch 只允许查询")
    try:
        p = subprocess.run(["git", "-C", root, *args], capture_output=True, text=True, timeout=30, encoding="utf-8", errors="replace")
        return p.returncode, p.stdout
    except Exception:
        return 127, ""


def parse_tasks(root, cfg):
    """从 tasks.md 读取任务：编号、分支、状态。表头需含「编号」「分支」「状态」列。"""
    docs = (cfg.get("docs") or {})
    exempt = set(docs.get("exempt_dirs", []))
    tasks = []
    for path in walk_files(root, exts=("tasks.md",), exempt=exempt):
        if os.path.basename(path) != "tasks.md" or "templates" in rel(root, path).split("/"):
            continue
        lines = open(path, encoding="utf-8", errors="replace").read().splitlines()
        header = None
        for l in lines:
            if not l.strip().startswith("|"):
                continue
            cells = [x.strip() for x in l.strip().strip("|").split("|")]
            if header is None:
                if "编号" in cells and "状态" in cells:
                    header = cells
                continue
            if set("".join(cells)) <= set("-: "):
                continue
            row = dict(zip(header, cells))
            if row.get("编号"):
                tasks.append({"id": row["编号"], "branch": row.get("分支", ""), "status": row.get("状态", ""), "file": rel(root, path), "dir": rel(root, os.path.dirname(path))})
    return tasks


def main():
    root, cfg = bootstrap()
    g = cfg.get("git") or {}
    if not g:
        print("-- 配置缺少 git 段，跳过工作区检查（参考 assets/doc-governance.example.yml）")
        return 0
    integ = g.get("integration_branch")
    if not integ:
        emit("错误", "git.integration_branch", "未配置集成分支名；不同项目不同，本 skill 不假设默认值")
        return 2
    n = 0

    rc, _ = run_git(root, "rev-parse", "--is-inside-work-tree")
    if rc != 0:
        emit("提示", "git", "当前目录不是 git 仓库或无法运行 git，工作区检查已跳过")
        return 0

    _, cur = run_git(root, "rev-parse", "--abbrev-ref", "HEAD")
    cur = cur.strip()
    _, top = run_git(root, "rev-parse", "--show-toplevel")
    _, common_dir = run_git(root, "rev-parse", "--git-common-dir")
    _, git_dir = run_git(root, "rev-parse", "--git-dir")
    in_linked = os.path.abspath(os.path.join(top.strip(), common_dir.strip())) != os.path.abspath(os.path.join(top.strip(), git_dir.strip())) if common_dir.strip() and git_dir.strip() else False

    # W1 是否在主工作区直接开发
    prefix = g.get("task_branch_prefix", "")
    is_task_branch = bool(cur) and cur != "HEAD" and cur != integ and (not prefix or cur.startswith(prefix))
    if cur == integ and not in_linked:
        emit("提示", f"分支 {cur}", "当前在集成分支的主工作区：开发请改用任务分支与独立 worktree；此处仅用于合入与复验", "references/workspace-git.md")
    elif not in_linked and cur not in ("", "HEAD"):
        emit("警告", f"分支 {cur}", "当前在主工作区直接开发：规则要求一个任务一个 worktree", "references/workspace-git.md"); n += 1

    # W2 工作区是否干净（验证前必须干净）
    _, st = run_git(root, "status", "--porcelain")
    if st.strip():
        cnt = len([l for l in st.splitlines() if l.strip()])
        emit("警告", f"分支 {cur}", f"工作区有 {cnt} 项未提交改动：未提交的代码不得作为验证对象，请先提交", "references/workspace-git.md"); n += 1

    # 本地分支与已合入集合
    _, br = run_git(root, "for-each-ref", "--format=%(refname:short)", "refs/heads")
    local = set(x.strip() for x in br.splitlines() if x.strip())
    _, merged_out = run_git(root, "branch", "--merged", integ, "--format=%(refname:short)")
    merged = set(x.strip() for x in merged_out.splitlines() if x.strip())
    _, wt = run_git(root, "worktree", "list", "--porcelain")
    wt_branches = set(re.findall(r"^branch refs/heads/(.+)$", wt, re.M))

    if integ not in local:
        emit("警告", f"git.integration_branch={integ}", "本地没有该分支：请确认配置的集成分支名是否正确", "references/workspace-git.md"); n += 1

    # W3~W5 任务状态与 git 实况一致性
    only = sys.argv[sys.argv.index("--task") + 1] if "--task" in sys.argv else None
    for t in parse_tasks(root, cfg):
        if only and t["id"] != only:
            continue
        b, s = t["branch"], t["status"]
        if s not in STATUS_ORDER:
            continue
        idx = STATUS_ORDER.index(s)
        loc = f"{t['file']}#{t['id']}"
        if idx >= 1 and not b:
            emit("警告", loc, f"状态「{s}」但没有填写任务分支名", "references/workspace-git.md"); n += 1
            continue
        if not b:
            continue
        exists = b in local
        if idx >= 3 and exists and b not in merged:
            emit("警告", loc, f"状态「{s}」但分支 {b} 尚未合入 {integ}：在 {integ} 上的验证并不包含这份代码", "references/workspace-git.md"); n += 1
        if idx == 5 and (exists or b in wt_branches):
            emit("警告", loc, f"已关闭，但分支或 worktree 仍存在（{b}）：请清理", "references/workspace-git.md"); n += 1
        if idx in (1, 2) and exists and integ in local:
            rc, _ = run_git(root, "merge-base", "--is-ancestor", integ, b)
            if rc == 1:
                emit("提示", loc, f"分支 {b} 落后于 {integ}：合入前需同步并重新验证", "references/workspace-git.md")
        # W7 spec 基线落后：合并基点之后，集成分支上该特性的 spec.md 又有新提交，说明 spec 已变更而任务分支没跟上
        if idx in (1, 2) and exists and integ in local:
            rcb, base_sha = run_git(root, "merge-base", integ, b)
            if rcb == 0 and base_sha.strip():
                spec_path = t["dir"] + "/spec.md"
                rcl, newer = run_git(root, "log", "--format=%h", f"{base_sha.strip()}..{integ}", "--", spec_path)
                if rcl == 0 and newer.strip():
                    cnt = len([x for x in newer.splitlines() if x.strip()])
                    emit("警告", loc, f"{integ} 上该特性的 spec.md 在分支 {b} 的合并基点之后又有 {cnt} 个新提交：任务基于旧 spec 开发。先把 {integ} 合入 {b}，运行 check_trace.py 看哪些下游过期，受影响任务重新打开", "references/collaboration.md"); n += 1

    # W8 提交说明含任务编号（collab.check_commit_message，默认关闭；只提示）
    if (cfg.get("collab") or {}).get("check_commit_message") and integ in local and cur and cur != integ:
        rcb, base_sha = run_git(root, "merge-base", integ, "HEAD")
        if rcb == 0 and base_sha.strip():
            rcl, subs = run_git(root, "log", "--format=%h %s", f"{base_sha.strip()}..HEAD")
            if rcl == 0:
                bad = [s for s in subs.splitlines() if s.strip() and not re.search(r"\bT-[\w\-]+|^[0-9a-f]+ docs\(", s)]
                if bad:
                    emit("提示", f"分支 {cur}", f"{len(bad)} 个提交的说明不含任务编号（格式：<任务编号> <AC编号>: <原因>，或 docs(<特性>): <原因>）：{bad[0][:60]}", "references/collaboration.md")

    # W6 用例执行记录缺分支/提交
    for path in walk_files(root, exts=("cases.md",), exempt=set((cfg.get("docs") or {}).get("exempt_dirs", []))):
        if os.path.basename(path) != "cases.md" or "templates" in rel(root, path).split("/"):
            continue
        text = open(path, encoding="utf-8", errors="replace").read()
        m = re.search(r"^##\s*[\d\.]*\s*执行记录\s*$(.*?)(?=^##\s|\Z)", text, re.M | re.S)
        if not m:
            continue
        header = None
        for l in m.group(1).splitlines():
            if not l.strip().startswith("|"):
                continue
            cells = [x.strip() for x in l.strip().strip("|").split("|")]
            if header is None:
                if "分支" in cells and any("提交" in c for c in cells):
                    header = cells
                continue
            if set("".join(cells)) <= set("-: "):
                continue
            row = dict(zip(header, cells))
            commit_key = next((k for k in header if "提交" in k), None)
            if not row.get("分支") or not row.get(commit_key, ""):
                emit("警告", rel(root, path), f"执行记录缺少分支或提交：{cells[:3]}…，没有提交号的验证不作数", "references/test-cases.md"); n += 1

    print(f"-- 完成，共 {n} 项需处理（提示项未计入）")
    return 0


if __name__ == "__main__":
    sys.exit(main())
