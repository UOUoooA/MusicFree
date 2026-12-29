"""公共函数：读取项目配置、定位仓库根。仅依赖标准库（含可选 PyYAML）。"""
import fnmatch
import os
import re
import sys

try:
    import yaml
except ImportError:
    yaml = None

# Windows 默认 GBK 终端/重定向无法编码部分字符（如 ↔），统一输出 UTF-8，无法编码时替换而不是崩溃
for _s in (sys.stdout, sys.stderr):
    try:
        _s.reconfigure(encoding="utf-8", errors="replace")
    except Exception:
        pass

CONFIG_REL = os.path.join(".agents", "doc-governance.yml")
SKIP_DIRS = {".git", "node_modules", "target", ".idea", ".rigour"}


def find_root(start=None):
    """仓库根：优先参数/环境变量 DOC_GOV_ROOT；否则从脚本所在目录向上找配置文件，再从当前目录向上找。"""
    starts = [start or os.environ.get("DOC_GOV_ROOT"), os.path.dirname(os.path.abspath(__file__)), os.getcwd()]
    for s in starts:
        if not s:
            continue
        cur = os.path.abspath(s)
        while True:
            if os.path.exists(os.path.join(cur, CONFIG_REL)):
                return cur
            parent = os.path.dirname(cur)
            if parent == cur:
                break
            cur = parent
    return None


def load_config(root):
    if yaml is None:
        print("[错误] 缺少 PyYAML。请执行：python -m pip install pyyaml  （uv 环境：uv pip install pyyaml）")
        sys.exit(2)
    path = os.path.join(root, CONFIG_REL)
    with open(path, encoding="utf-8") as f:
        return yaml.safe_load(f) or {}


def bootstrap():
    root = find_root()
    if not root:
        print("[错误] 未找到 .agents/doc-governance.yml，请参考 assets/doc-governance.example.yml 创建")
        sys.exit(2)
    cfg = load_config(root)
    level, msg = compat(cfg.get("skill_version"), skill_version())
    if level == "error":
        emit("错误", ".agents/doc-governance.yml", msg, "references/upgrade.md")
    elif level in ("warn", "info"):
        emit("提示" if level == "info" else "警告", ".agents/doc-governance.yml", msg, "references/upgrade.md")
    return root, cfg


def is_skill_dir(path):
    """含 SKILL.md 的目录是 skill 自己的目录（含其 references、assets、scripts）。
    skill 的文档不是项目文档，各项检查一律不扫描，不依赖项目配置。"""
    return os.path.isfile(os.path.join(path, "SKILL.md"))


def walk_files(root, exts=None, exempt=()):
    for base, dirs, files in os.walk(root):
        dirs[:] = [d for d in dirs if d not in SKIP_DIRS and d not in exempt
                   and not is_skill_dir(os.path.join(base, d))]
        for name in files:
            if exts and not name.lower().endswith(exts):
                continue
            yield os.path.join(base, name)


def rel(root, path):
    return os.path.relpath(path, root).replace(os.sep, "/")


def match_any(name, patterns):
    return any(fnmatch.fnmatch(name, p) for p in patterns)


def is_doc(root, path, cfg):
    """文件是否位于配置的文档根下。"""
    r = rel(root, path)
    for pat in (cfg.get("docs") or {}).get("roots", []):
        if fnmatch.fnmatch(r, pat + "/*") or fnmatch.fnmatch(r, pat + "/**"):
            return True
        head = pat.split("*")[0].rstrip("/")
        seg = pat.replace("*/", "").replace("*", "")
        if r.startswith(head + "/") if head else False:
            return True
        if ("/" + seg + "/") in ("/" + r) and seg:
            return True
    return False


def emit(level, path, msg, basis=""):
    tail = f" — 依据：{basis}" if basis else ""
    print(f"[{level}] {path} — {msg}{tail}")


# ---------------- 版本与兼容性 ----------------
def skill_version():
    """从 SKILL.md frontmatter 读取 skill 版本，这是版本号的唯一事实来源。读不到返回 None。"""
    p = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "SKILL.md")
    try:
        head = open(p, encoding="utf-8").read().split("---", 2)[1]
    except Exception:
        return None
    m = re.search(r"^version:\s*([\w\.\-]+)\s*$", head, re.M)
    return m.group(1) if m else None


def parse_version(v):
    """'0.1.0' -> (0, 1, 0)；无法解析返回 None。"""
    m = re.match(r"^(\d+)\.(\d+)\.(\d+)", str(v or ""))
    return tuple(int(x) for x in m.groups()) if m else None


def compat(cfg_version, cur_version):
    """比较项目配置记录的 skill_version 与当前 skill 版本。
    返回 (级别, 说明)。级别：ok / info / warn / error / unknown。
    规则：主版本不同 → error（不兼容，需迁移）；0.x 阶段次版本不同视为不兼容 → warn；
          同主版本、配置次版本更低 → info（有新增检查，旧配置仍可用）；配置版本更高 → warn（skill 过旧）。"""
    cv, kv = parse_version(cfg_version), parse_version(cur_version)
    if kv is None:
        return "unknown", "无法读取当前 skill 版本（SKILL.md frontmatter 缺 version）"
    if cv is None:
        return "unknown", "配置未记录 skill_version，无法判断兼容性：请运行 check_migration.py 并按提示补记"
    if cv == kv:
        return "ok", ""
    if cv > kv:
        return "warn", f"配置记录的 skill_version {cfg_version} 高于当前 skill {cur_version}：skill 可能过旧，请先升级 skill"
    if cv[0] != kv[0]:
        return "error", f"主版本不同（配置 {cfg_version}，当前 {cur_version}）：存在不兼容变更，须按 references/upgrade.md 迁移后再检查"
    if kv[0] == 0 and cv[1] != kv[1]:
        return "warn", f"0.x 阶段次版本不同（配置 {cfg_version}，当前 {cur_version}）：可能存在不兼容变更，请运行 check_migration.py"
    return "info", f"skill 已从 {cfg_version} 升到 {cur_version}：有新增检查或可选配置，旧配置仍可用；运行 check_migration.py 查看可补充项"


# ---------------- 内置 Rigour 规则 ----------------
class BuiltinRulesError(Exception):
    """内置规则文件读不到或格式不对。必须让调用方看见，不能退化成「没有规则」而静默放过。"""


def builtin_rules():
    """读取 assets/builtin-rules.yml，返回规则列表（这是内置规则的唯一来源）。
    读不到、解析失败、没有 rules 列表、或规则缺必需字段时抛 BuiltinRulesError——**不返回空列表**：
    空列表会让所有「缺少内置规则」检查静默通过，「必加」就形同虚设。"""
    p = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "assets", "builtin-rules.yml")
    try:
        data = yaml.safe_load(open(p, encoding="utf-8"))
    except Exception as e:
        raise BuiltinRulesError(f"无法读取 {p}：{type(e).__name__}: {e}")
    rules = (data or {}).get("rules") if isinstance(data, dict) else None
    if not isinstance(rules, list) or not rules:
        raise BuiltinRulesError(f"{p} 里没有 rules 列表或为空")
    for r in rules:
        if not isinstance(r, dict) or not all(r.get(k) for k in ("id", "layer", "rule")):
            raise BuiltinRulesError(f"{p} 里有规则缺少 id/layer/rule：{r!r}")
    return rules


def _fmt_paths(items):
    """路径列表 -> 命令句里的写法：`a/` 或 `a/`, `b/` or `c/`。"""
    items = [str(x).strip().rstrip("/") + "/" for x in items if str(x).strip()]
    if not items:
        return None
    q = [f"`{x}`" for x in items]
    return q[0] if len(q) == 1 else ", ".join(q[:-1]) + " or " + q[-1]


def expand_rule(rule, cfg):
    """把 B 层规则里的 <docs.roots>、<docs.doc_standard_file> 按项目配置展开成具体路径。
    返回 (展开后的规则文本, 缺失的配置项列表)。缺任何一项就不展开，原样返回并报告缺失，不猜测。"""
    text, missing = rule["rule"], []
    d = (cfg.get("docs") or {})
    for key in rule.get("expand") or []:
        field = key.split(".", 1)[1] if "." in key else key
        val = d.get(field)
        if key == "docs.roots":
            rendered = _fmt_paths(val or [])
        elif key == "docs.doc_standard_file":
            rendered = f"`{str(val).strip()}`" if val else None
        else:
            rendered = None
        if not rendered:
            missing.append(key)
        else:
            text = text.replace(f"<{key}>", rendered)
    return text, missing


def glob_match(pattern, path):
    """glob 匹配（不是 fnmatch）：`**` 匹配零级或多级目录，`*` 匹配单级内任意字符，`?` 匹配单个字符。
    例：`**/docs/**` 同时匹配 `docs/a.md` 与 `x/docs/a/b.md`。路径一律用 / 分隔。"""
    def _norm(s):
        s = str(s).strip().replace("\\", "/")
        while s.startswith("./"):                 # 只去掉前缀 ./，不能用 lstrip("./")（它按字符集剥离，会吃掉以点开头的目录名）
            s = s[2:]
        return s
    pat, path = _norm(pattern), _norm(path)
    out, i = "", 0
    while i < len(pat):
        if pat.startswith("**/", i):
            out += "(?:.*/)?"; i += 3
        elif pat.startswith("/**", i) and i + 3 == len(pat):
            out += "(?:/.*)?"; i += 3
        elif pat.startswith("**", i):
            out += ".*"; i += 2
        elif pat[i] == "*":
            out += "[^/]*"; i += 1
        elif pat[i] == "?":
            out += "[^/]"; i += 1
        else:
            out += re.escape(pat[i]); i += 1
    return re.fullmatch(out, path) is not None
