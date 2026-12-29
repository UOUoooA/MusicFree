"""F9/F10 MCP 与 skill 预装检查。"""
import json
import os
import re
import shutil
import sys

import importlib.util as _ilu

_spec = _ilu.spec_from_file_location("_common", os.path.join(os.path.dirname(os.path.abspath(__file__)), "_common.py"))
_c = _ilu.module_from_spec(_spec)
_spec.loader.exec_module(_c)
bootstrap = _c.bootstrap
emit = _c.emit

root, cfg = bootstrap()
p = cfg.get("preinstall", {})
n = 0

# MCP 配置
mcp_path = os.path.join(root, p.get("mcp_config", ".mcp.json"))
servers = {}
if not os.path.exists(mcp_path):
    emit("错误", p.get("mcp_config"), "MCP 配置文件不存在"); n += 1
else:
    try:
        servers = json.load(open(mcp_path, encoding="utf-8")).get("mcpServers", {})
    except ValueError as e:
        emit("错误", p.get("mcp_config"), f"JSON 无法解析：{e}"); n += 1

for s in p.get("required_mcp", []):
    if s not in servers:
        emit("错误", p.get("mcp_config"), f"缺少必装 MCP：{s}"); n += 1
for s in servers:
    for pat in p.get("forbidden_mcp_patterns", []):
        if re.search(pat, s):
            emit("错误", p.get("mcp_config"), f"出现被禁止的 MCP：{s}"); n += 1

# 工具：只用 PATH 查找，不启动子进程。
# required_tools 的值有两种写法：
#   版本字符串："22.13.0"=精确，">=0.0.0"=只查已安装
#   映射：{version: "22.13.0", probe: {from: "path"|"file", file: "相对可执行文件目录的路径", regex: "含 1 个捕获组"}}
# 读不到版本时标「需人工确认」，不判定通过或失败。
def probe_version(tool, exe, probe):
    """按 probe 配置读取版本；未配置时 node 使用内置推断。读不到返回空串。"""
    d = os.path.dirname(exe)
    probe = probe or {}
    src_kind = probe.get("from")
    rx = probe.get("regex")
    try:
        if src_kind == "path" and rx:
            m = re.search(rx, exe)
            return m.group(1) if m else ""
        if src_kind == "file" and rx and probe.get("file"):
            f = os.path.normpath(os.path.join(d, probe["file"]))
            if os.path.exists(f):
                m = re.search(rx, open(f, encoding="utf-8", errors="ignore").read())
                return m.group(1) if m else ""
            return ""
    except re.error:
        return ""
    if tool == "node":
        m = re.search(r"v(\d+\.\d+\.\d+)", exe)
        if m:
            return m.group(1)
        for rel_p in ("include/node/node_version.h", "../include/node/node_version.h"):
            f = os.path.normpath(os.path.join(d, rel_p))
            if os.path.exists(f):
                h = open(f, encoding="utf-8", errors="ignore").read()
                parts = [re.search(r"#define NODE_%s_VERSION (\d+)" % k, h) for k in ("MAJOR", "MINOR", "PATCH")]
                if all(parts):
                    return ".".join(x.group(1) for x in parts)
    return ""


for tool, spec in p.get("required_tools", {}).items():
    if isinstance(spec, dict):
        want, probe = str(spec.get("version", "")), spec.get("probe")
    else:
        want, probe = str(spec), None
    exe = shutil.which(tool)
    if not exe:
        emit("错误", tool, "未安装或不在 PATH 上"); n += 1
        continue
    if re.match(r"^\d", want):
        got = probe_version(tool, exe, probe)
        if not got:
            emit("提示", tool, f"要求精确版本 {want}，脚本不启动进程读取，请人工确认：{tool} --version")
        elif got != want:
            emit("错误", tool, f"版本需精确为 {want}，当前 {got}"); n += 1

# 环境变量
for v in p.get("env_vars", []):
    if not os.environ.get(v):
        emit("提示", v, "环境变量未设置（若配置中带默认值可忽略）")

# 人工确认项
for m in p.get("manual_checks", []):
    emit("提示", "需人工确认", m)

# skill 清单
sd = os.path.join(root, p.get("skills_dir", ".agents/skills"))
present = set()
if os.path.isdir(sd):
    for name in os.listdir(sd):
        d = os.path.join(sd, name)
        if not os.path.isdir(d):
            continue
        present.add(name)
        f = os.path.join(d, "SKILL.md")
        if not os.path.exists(f):
            emit("错误", f"{name}/", "缺少 SKILL.md"); n += 1
            continue
        t = open(f, encoding="utf-8").read()
        fm = re.match(r"^---\n(.*?)\n---", t, re.S)
        if not fm:
            emit("错误", f"{name}/SKILL.md", "缺少 frontmatter"); n += 1
            continue
        nm = re.search(r"^name:\s*(.+)$", fm.group(1), re.M)
        if not nm or nm.group(1).strip() != name:
            emit("错误", f"{name}/SKILL.md", "frontmatter name 与目录名不一致"); n += 1
        if "description:" not in fm.group(1):
            emit("错误", f"{name}/SKILL.md", "缺少 description"); n += 1
        if len(t.splitlines()) > 100:
            emit("警告", f"{name}/SKILL.md", "超过 100 行，细节应放 references/")
for s in p.get("required_skills", []):
    if s not in present:
        emit("错误", p.get("skills_dir"), f"缺少必装 skill：{s}"); n += 1

print(f"-- 完成，共 {n} 项错误")
