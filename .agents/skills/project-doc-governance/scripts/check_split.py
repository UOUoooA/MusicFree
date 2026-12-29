"""F4 拆分提醒。用法：python check_split.py [--path 子路径]"""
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
is_doc = _c.is_doc
emit = _c.emit

root, cfg = bootstrap()
sp = cfg.get("split", {})
max_lines = sp.get("max_lines", 300)
max_h2 = sp.get("max_h2_sections", 12)
exempt = set((cfg.get("docs") or {}).get("exempt_dirs", []))
only = None
if "--path" in sys.argv:
    only = sys.argv[sys.argv.index("--path") + 1].replace("\\", "/")

n = 0
for path in walk_files(root, exts=(".md",), exempt=exempt):
    r = rel(root, path)
    if only and not r.startswith(only):
        continue
    if not is_doc(root, path, cfg):
        continue
    try:
        lines = open(path, encoding="utf-8").read().splitlines()
    except UnicodeDecodeError:
        continue
    h2 = [i + 1 for i, l in enumerate(lines) if re.match(r"^## ", l)]
    reasons = []
    if len(lines) > max_lines:
        reasons.append(f"{len(lines)} 行，超过 {max_lines}")
    if len(h2) > max_h2:
        reasons.append(f"{len(h2)} 个二级章节，超过 {max_h2}")
    if reasons:
        n += 1
        emit("警告", r, "建议拆分：" + "；".join(reasons), "拆分阈值")
        # 给出按二级章节的拆分点（行数最大的前 3 段）
        segs = []
        for idx, start in enumerate(h2):
            end = h2[idx + 1] - 1 if idx + 1 < len(h2) else len(lines)
            segs.append((end - start + 1, start, lines[start - 1].strip()))
        for size, start, title in sorted(segs, reverse=True)[:3]:
            print(f"    拆分候选：第 {start} 行 {title}（{size} 行）")
print(f"-- 完成，共 {n} 份文档建议拆分")
