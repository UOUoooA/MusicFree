# 检查功能一览

> **日常使用先看 `checks-quickref.md`**（什么时候跑哪个、常见告警怎么处理），不要读脚本源码。本表是功能清单与依据。

| 编号 | 功能 | 做法 |
| --- | --- | --- |
| F1 | 文档架构体检 | `scripts/check_docs.py`，依据 `references/doc-architecture.md` |
| F2 | SDD 分级判定 | 按 `references/sdd-levels.md` 判定 L0~L3 |
| F3 | 补全提醒 | `check_docs.py` 输出缺失项；必备章节取自 `sdd-levels.md` 与 profile |
| F4 | 拆分提醒 | `scripts/check_split.py`，给出拆分点、目标目录与文件名 |
| F5 | 回写提醒 | 对比 `git diff`：行为变了而 spec/plan 未变，或评审结论未回写 |
| F6 | 历史残留提醒 | `check_docs.py` 的残留检查；删除前提醒全仓库检索引用 |
| F7 | 门禁同步检查 | `scripts/check_rigour_sync.py`：规则源文件与门禁配置逐条对照 |
| F8 | 规则拦截能力说明 | 按 `references/rigour-gates.md` 说明某规则属字面匹配、ask-agent 还是需 CI/hook |
| F9 | MCP 与工具预装检查 | `scripts/check_env.py` |
| F10 | skill 预装清单维护 | `check_env.py` 同时核对 skill 目录；自查见 `references/mcp-skill-preinstall.md` |
| F12 | 追溯与变更影响 | `scripts/check_trace.py`：指纹过期、AC 覆盖、任务关联；`--impact AC-n` 列出被绑定条目；`--fingerprint` 生成指纹（**不得手写**） |
| F13 | 工作区与 git 检查 | `scripts/check_worktree.py`（只读）：任务状态与 git 实况一致、验证对象为具体提交 |
| F14 | 测试用例 | `references/test-cases.md`、`assets/cases.template.md` |
| F15 | 迭代与任务 | `references/iteration.md`、`assets/iteration.template.md` |
| F11 | 模板分发 | `assets/` 的 spec/plan/tasks/ADR 与 `assets/starter/` 起步模板 |
| F16 | Clarify 清零 | `check_docs.py`：spec「需要确认」仍有「待确认」时警告，不得进入 Plan；豁免须写原因与批准人（`sdd.require_clarified`） |
| F17 | Plan 红线声明 | `check_docs.py`：plan 必须有「约束声明」（无则写「已核对，无适用红线」）；「目标与范围」引用的 AC 必须存在于 spec（`sdd.require_plan_redline_statement`） |
| F18 | 过期文档与规模 | `scripts/check_stale.py`（只读）：孤儿、已废弃、关闭残留、重复、长期未动、悬空引用；规模预算；`--refs <文件>` 删除前检索引用。**不自动删除**，见 `references/cleanup.md` |
| F19 | 版本兼容与迁移 | `scripts/check_migration.py`（只读）：配置 `skill_version` 与当前 skill 比较，按特性列出相对当前 skill 的配置与文档缺口；**只迁移被改动的特性**，见 `references/upgrade.md` |
| F20 | 多人协作 | `check_docs.py`：合并冲突标记（错误）、spec 缺负责人（警告）；`check_worktree.py`：任务分支基于的 spec 已落后于集成分支（警告）、提交说明缺任务编号（提示，默认关）。细则见 `references/collaboration.md` |
| F22 | 内置 Rigour 规则 | `check_rigour_sync.py`：规则源必须逐字包含内置规则（缺失/措辞不一致报错，B 层缺配置不猜路径）；项目 `rigour.yml` 的 `ignore` 覆盖文档根时警告；`--self-check`（不需项目配置）核对起步模板与唯一来源一致。C 层规则不能硬拦，见 `references/rigour-gates.md` |
| F21 | 已有变更记录迁移 | `scripts/check_history.py`（只读）：识别**修订表、变更日志章节、行内版本说明、日期小节**（≥2 个日期标题且单调）；条目按句拆开、**按去向分类**（待办/未决、决策、当前事实、版本节点、验证流水、修订说明、可删）；`--draft <文件>` 生成归档提交说明草稿（待办置顶）。另检查**正文「更新日期」与元信息表矛盾**（独立于变更记录识别）。**不执行 git、不改文件、不自动删除**，流程见 `references/history-migration.md` |
