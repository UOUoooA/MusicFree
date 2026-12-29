# 检查功能一览与机器校验速查

## 0 机器校验契约速查（直接执行脚本，禁止 `read_file` 通读 `scripts/*.py` 源码）

为节省上下文 Token，日常遵循以下硬契约即可一次通过所有脚本，**无需读取 Python 脚本正文**：

1. **文档头部元信息表**：正文前 25 行内必须有 Markdown 表格，含 `docs.meta_header_fields` 要求的项（常见：`状态`、`更新日期`、`负责人`；`adr/` 按覆盖配置）。**禁止手工写「版本」行**。
2. **禁止目录与命名**：文档根下禁用 `reviews/`、`changes/`、`archive/`、`CHANGELOG.md`，文件名不得带版本号或日期；不得含 `<<<<<<<` / `>>>>>>>` 冲突标记；不得残留 `{{...}}` 占位符。
3. **固定 PRD 与需求引用**：配了 `sdd.requirements_index` 时，该索引须存在且状态为「现行」，`spec.md` 的「需求章节引用」须指向该索引或其登记的来源；未配置时先提示用户自选路径。引用的本仓库需求文档状态须为「现行」。
4. **`spec.md` 必备项**：含「需求章节引用」、「验收标准」（每条一行且连续编号 `AC-n`）、「非目标」、「需要确认」（表格含 `问题`/`状态` 列，Clarify 完成时不得有 `待确认`，`豁免` 须含原因与批准人）；元信息 `负责人` 非空。
5. **`plan.md` 必备项**：头部写 `依据 spec 指纹`（用 `check_trace.py --fingerprint <spec.md> spec` 生成，**禁手写**）；含「目标与范围」（引用的 `AC-n` 须存在于 spec）、「约束声明」（逐条列红线或写 `已核对，无适用红线`）、「实施分解」、「验证方式」及配置要求的 profile 章节。
6. **`cases.md` 必备项**：头部写 `依据 spec 指纹`；「用例表」须含 `用例编号`、`关联验收`（覆盖每条未删除 `AC-n`）；「执行记录」须含 `轮次`、`分支`、`提交`、`用例指纹`（更新用例表后指纹会变，须重新生成并同步到 `tasks.md`）。
7. **`tasks.md` 必备项**：头部写 `依据 plan 指纹`（`--fingerprint <plan.md> plan`）与 `依据用例指纹`（`--fingerprint <cases.md> cases`）；表格须含 `编号`、`目标`、`验收（关联用例）`、`依赖`、`分支`、`状态`；关联用例**逐个列出编号，禁止 `TC-1~TC-5` 范围写法**。
8. **工作区与关闭检查**：验证前工作区干净、验证针对具体提交短哈希；任务改「已关闭」前须已合入集成分支并清理 worktree 与临时分支；建议加 `python -B` 运行脚本防写 `.pyc`。

---

## 1 检查功能总表

| 编号 | 功能 | 做法 |
| --- | --- | --- |
| F1 | 文档架构体检 | `scripts/check_docs.py`，依据 `references/doc-architecture.md` |
| F2 | SDD 分级判定 | 按 `references/sdd-levels.md` 判定 L0~L3（L1 可轻量单文件） |
| F3 | 补全提醒 | `check_docs.py` 输出缺失项；必备章节取自 `sdd-levels.md` 与 profile |
| F4 | 拆分提醒 | `scripts/check_split.py`，给出拆分点、目标目录与文件名 |
| F5 | 回写提醒 | 对比 `git diff`：行为变了而 spec/plan 未变，或评审结论未回写 |
| F6 | 历史残留提醒 | `check_docs.py` 的残留检查；删除前提醒全仓库检索引用 |
| F7 | 门禁同步检查 | `scripts/check_rigour_sync.py`：规则源文件与门禁配置逐条对照 |
| F8 | 规则拦截能力说明 | 按 `references/rigour-gates.md` 区分字面匹配、ask-agent 与 CI/hook |
| F9 | MCP 与工具预装检查 | `scripts/check_env.py` |
| F10 | skill 预装清单维护 | `check_env.py` 核对 skill 目录；自查见 `references/mcp-skill-preinstall.md` |
| F11 | 模板分发 | `assets/` 的 spec/plan/tasks/ADR 与 `assets/starter/` 起步模板 |
| F12 | 追溯与变更影响 | `scripts/check_trace.py`：指纹过期、AC 覆盖、任务关联、`--impact AC-n`、`--fingerprint` |
| F13 | 工作区与 git 检查 | `scripts/check_worktree.py`（只读）：任务状态与 git 实况一致、验证对象为具体提交 |
| F14 | 测试用例 | `references/test-cases.md`、`assets/cases.template.md` |
| F15 | 迭代与任务 | `references/iteration.md`、`assets/iteration.template.md` |
| F16 | Clarify 清零 | `check_docs.py`：`spec.md`「需要确认」仍有 `待确认` 时警告（`sdd.require_clarified`） |
| F17 | Plan 红线声明 | `check_docs.py`：plan 必须有「约束声明」且引用 AC 存在于 spec |
| F18 | 过期文档与规模 | `scripts/check_stale.py`（只读）：孤儿、已废弃、关闭残留、重复、悬空引用、规模预算、`--refs` |
| F19 | 版本兼容与迁移 | `scripts/check_migration.py`（只读）：比较 `skill_version`，按特性列出缺口 |
| F20 | 多人协作 | `check_docs.py`（冲突标记、spec 负责人）；`check_worktree.py`（spec 落后告警、提交说明提示） |
| F21 | 已有变更记录迁移 | `scripts/check_history.py`（只读）：识别修订表/日期小节并按去向分类，`--draft` 生成归档草稿 |
| F22 | 内置 Rigour 规则 | `check_rigour_sync.py`：逐字核对 9 条内置规则、`ignore` 覆盖文档根告警、`--self-check` |
| F23 | 固定 PRD 索引与无 PRD 提示 | `check_docs.py`：配置 `sdd.requirements_index` 时校验存在性/现行态与 spec 对齐；未配置且 `requirements_mode: auto` 时提示由用户判断（不强行报错） |
