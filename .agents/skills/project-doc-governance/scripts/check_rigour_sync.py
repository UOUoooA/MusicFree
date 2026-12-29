"""F7 规则源文件与 rigour.yml 的 rules 同步检查。"""
import os
import re
import sys

import importlib.util as _ilu

_spec = _ilu.spec_from_file_location("_common", os.path.join(os.path.dirname(os.path.abspath(__file__)), "_common.py"))
_c = _ilu.module_from_spec(_spec)
_spec.loader.exec_module(_c)
bootstrap = _c.bootstrap
emit = _c.emit
builtin_rules = _c.builtin_rules
expand_rule = _c.expand_rule
glob_match = _c.glob_match

# ---- skill 自检（不需要项目配置）：起步模板里的内置规则块必须与唯一来源 builtin-rules.yml 逐字一致 ----
def _self_check():
    base_dir = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    tpl = os.path.join(base_dir, "assets", "starter", "AGENTS.template.md")
    rows = set()
    for _l in open(tpl, encoding="utf-8").read().splitlines():
        _m = re.match(r"^- ((?:Never|Always|Every)\b.*)$", _l.strip())
        if _m:
            rows.add(_m.group(1).strip())
    bad = 0
    try:
        _all = builtin_rules()
    except _c.BuiltinRulesError as _e:
        emit("错误", "assets/builtin-rules.yml", f"内置规则无法加载：{_e}")
        print("-- skill 自检：内置规则无法加载")
        return 1
    for _r in _all:
        if _r["rule"] not in rows:
            bad += 1
            emit("错误", "assets/starter/AGENTS.template.md", f"起步模板缺少或改动了内置规则 {_r['id']}：{_r['rule']}", "assets/builtin-rules.yml")
    ids = [r["id"] for r in _all]
    if len(ids) != len(set(ids)):
        bad += 1; emit("错误", "assets/builtin-rules.yml", "内置规则编号重复")
    print(f"-- skill 自检：内置规则 {len(ids)} 条，起步模板不一致 {bad} 项")
    return 1 if bad else 0

if "--self-check" in sys.argv:
    sys.exit(_self_check())

root, cfg = bootstrap()
g = cfg.get("gates", {})
src = os.path.join(root, g.get("rules_source", "AGENTS.md"))
gate = os.path.join(root, g.get("gate_config", "rigour.yml"))

if not os.path.exists(src):
    emit("错误", os.path.basename(src), "规则源文件不存在")
    sys.exit(1)

# ---- 内置规则：使用本 skill 的项目必须在规则源里包含（唯一来源 assets/builtin-rules.yml）----
# 放在「门禁配置是否存在」之前：rigour.yml 尚未生成时，也要能发现规则源里缺内置规则。
_DEFAULT = r"^- ((?:Never|Always|Every|Must)\b.*)$"
try:
    _pat0 = re.compile(g.get("rule_pattern") or _DEFAULT)
except re.error:
    _pat0 = re.compile(_DEFAULT)
_src_lines = []
if _pat0.groups >= 1:
    for _ln in open(src, encoding="utf-8").read().splitlines():
        _m = _pat0.match(_ln.strip())
        if _m:
            _src_lines.append(_m.group(1).strip())
_src_set0 = set(_src_lines)
_builtin_missing, _builtin_unexpanded = [], []
if (cfg.get("gates") or {}).get("require_builtin_rules", True):
    try:
        _builtin = builtin_rules()
    except _c.BuiltinRulesError as _e:
        emit("错误", "assets/builtin-rules.yml", f"内置规则无法加载，已无法检查「必加」规则：{_e}", "references/rigour-gates.md")
        _builtin = []
    for _r in _builtin:
        _text, _miss = expand_rule(_r, cfg)
        if _miss:
            _builtin_unexpanded.append((_r["id"], _miss))
            continue
        if _text not in _src_set0:
            _builtin_missing.append((_r["id"], _r["layer"], _text))
    for _rid, _miss in _builtin_unexpanded:
        emit("警告", g.get("rules_source", "AGENTS.md"), f"内置规则 {_rid} 无法展开：配置缺少 {', '.join(_miss)}。请补配置后再检查（不猜路径）", "references/rigour-gates.md")
    for _rid, _layer, _text in _builtin_missing:
        _tag = {"A": "字面匹配，可硬拦", "B": "按项目配置展开后字面匹配", "C": "流程类，Rigour 只能 ask-agent，不能硬拦"}[_layer]
        emit("错误", g.get("rules_source", "AGENTS.md"), f"缺少内置规则 {_rid}（{_tag}）：{_text}", "assets/builtin-rules.yml")
    if _builtin_missing:
        print(f"   内置规则缺失 {len(_builtin_missing)} 条：请原文写入规则源（逐字一致，措辞不得改动），再运行 `rigour rules` 登记。")

if not os.path.exists(gate):
    # 新建项目的正常中间状态：规则已写好，尚未用 Rigour 登记
    emit("提示", os.path.basename(gate), "rigour.yml 尚不存在：请运行 `rigour rules` 读取规则源并生成配置（不要手写规则 id），再重新运行本检查", "references/bootstrap.md")
    print("-- 门禁配置未登记，跳过同步检查")
    sys.exit(0)

import yaml

# 规则源：用 gates.rule_pattern 匹配规则行，第 1 个捕获组为规则原文。
# 默认匹配以 "- " 开头、以 Never/Always/Every/Must 起头的英文命令句；其他写法在配置里自定义。
DEFAULT_PATTERN = r"^- ((?:Never|Always|Every|Must)\b.*)$"
try:
    pat = re.compile(g.get("rule_pattern") or DEFAULT_PATTERN)
except re.error as e:
    emit("错误", "gates.rule_pattern", f"正则无效：{e}")
    sys.exit(2)
if pat.groups < 1:
    emit("错误", "gates.rule_pattern", "正则必须含 1 个捕获组，用于提取规则原文")
    sys.exit(2)
src_rules = []
for line in open(src, encoding="utf-8").read().splitlines():
    m = pat.match(line.strip())
    if m:
        src_rules.append(m.group(1).strip())
if not src_rules:
    emit("警告", g.get("rules_source"), "按当前 rule_pattern 未匹配到任何规则，请检查 gates.rule_pattern")

rules = (yaml.safe_load(open(gate, encoding="utf-8")) or {}).get("rules", {}) or {}
gate_text = {v.get("rule", "").strip(): k for k, v in rules.items()}

n = 0
for r in src_rules:
    if r not in gate_text:
        n += 1
        emit("错误", g.get("gate_config"), f"规则源有而门禁配置缺失/措辞不一致：{r[:70]}…",
             "措辞改动会改变条目 id，请重新运行 `rigour rules` 取新 id，并同步 rigour.yml")
src_set = set(src_rules)
for text, rid in gate_text.items():
    if text not in src_set:
        n += 1
        emit("警告", g.get("gate_config"), f"孤儿规则 {rid}：规则源中已无对应条目", "请确认后删除")

# ignore 冲突：rigour.yml 的 ignore 若覆盖文档根，针对文档目录的内置规则（G-01、G-02、G-05）不会被检查
_ig = ((yaml.safe_load(open(gate, encoding="utf-8")) or {}).get("ignore") or []) if os.path.exists(gate) else []
_roots = ((cfg.get("docs") or {}).get("roots") or [])
_hit = []
for _pat in _ig:
    for _rt in _roots:
        _rr = str(_rt).strip().rstrip("/")
        # 文档根下任意深度的文件被忽略即视为覆盖：用三个代表路径探测（浅、中、深）
        if _rr and all(glob_match(_pat, _rr + "/" + tail) for tail in ("x.md", "a/b.md", "a/b/c/d.md")):
            _hit.append((_pat, _rr))
if _hit:
    _ps = "；".join(f"ignore「{p_}」覆盖文档根「{r_}/」" for p_, r_ in dict.fromkeys(_hit))
    emit("警告", g.get("gate_config"), f"{_ps}：针对文档目录的内置规则（G-01、G-02、G-05）在被忽略的路径上不会被 Rigour 检查，实际只剩 ask-agent。是否调整 ignore 由项目决定，本 skill 不改", "references/rigour-gates.md")

# 受保护文件提示
for f in g.get("protected_files", []):
    if not os.path.exists(os.path.join(root, f)):
        emit("提示", f, "配置的受保护文件不存在")

# 规则分级提示：不含反引号标识符的规则大概率无法字面匹配
ident = re.compile(g.get("identifier_pattern") or r"`[^`]+`")
weak = [r for r in src_rules if not ident.search(r)]
for r in weak:
    emit("提示", g.get("rules_source"), f"规则未点名具体标识符，可能仅 ask-agent 或需 CI/hook：{r[:70]}…", "references/rigour-gates.md")

print(f"-- 规则源 {len(src_rules)} 条，门禁配置 {len(rules)} 条，不同步 {n} 项")
