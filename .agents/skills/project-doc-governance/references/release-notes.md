# 版本变更说明

本文是 **skill 自己的发布说明**，供升级者判断「这一版相对上一版变了什么、哪些不兼容、项目要做什么」。

> **与项目文档的区别**：项目文档只维护最新版本、不留变更记录（历史归 git）。skill 是被分发、被升级的软件，**版本之间的差异恰恰是升级者需要的信息**，所以 skill 保留各版本的变更说明。本文件取名 `release-notes.md` 而不叫 `CHANGELOG.md`，避免与项目文档规范里的禁止项混淆。

## 怎么读

- 每个版本一节，**最新版本在最上面**。
- 每节固定四块：**兼容性**、**新增**、**变更**、**项目需要做什么**。
- **兼容性**取值：`不兼容`（旧项目不迁移会静默失效或报错）/ `可能不兼容`（0.x 阶段次版本变化）/ `兼容`（旧项目不动也能用）。
- 「项目需要做什么」只写动作，并指向 `upgrade.md` 的迁移动作；不重复正文。

## 0.2.0（试点优化版：固定 PRD 分流、Rigour MCP 闭环与多栈双仓支持）

**兼容性**：`可能不兼容`（`0.x` 阶段次版本规则按可能不兼容提示；**实际行为完全向后兼容 `0.1.0`**——内置 9 条 Rigour 规则措辞一字未改，所有新配置字段均为可选，旧项目不改配置亦可直接运行）。

**新增**：

- **固定需求索引与无 PRD 主动提示分流（F23）**：新增 `sdd.requirements_index` 与 `sdd.requirements_mode`（`auto` / `index` / `interactive`）。
  - 配置 `requirements_index` 时，`check_docs.py` 自动校验索引存在性与「现行」状态（Q0a），并校验每份 `spec.md` 的「需求章节引用」对齐该索引或其登记的来源（Q0b），`check_stale.py` 自动计入必读预算与孤儿豁免；
  - 未配置或无独立 PRD 时，流程强制提示用户自行判断选择（A 整理需求草稿 / B 直接澄清进 spec / C 补绑外部 PRD），不强行报错、不替用户假设。
- **Rigour MCP 四步增量闭环**：新增 `references/rigour-mcp-workflow.md`，将 `rigour_brief` / `rigour_recall` / `rigour_context_scope`（读码前定最小范围）→ `rigour_check_pattern`（防重复造轮子）→ `rigour_review`（差量只审本次 diff，屏蔽存量历史 NOTE）→ `rigour_remember`（关闭前沉淀避坑记忆）接入主流程与起步模板，并补齐 C 层流程规则的 Git Hook 补位指引。
- **上下文节流铁律与校验速查表**：`references/checks.md` 顶部新增 8 条机器校验硬契约速查，`SKILL.md` 明确「脚本只执行不读源码」（避免通读 `check_*.py` 消耗数万常驻上下文）；流程明确 Clarify 确认后与合入复验前两个 `/compact` 压缩建议节点。
- **跨技术栈 Worktree 缓存复用与分层门禁**：新增可选 `gates.scoped_checks` 配置示例；`references/workspace-git.md` 补全 Rust（共享 `CARGO_TARGET_DIR`）、Java Maven/Gradle（`-pl <module> -am` 定向编测）、Vue/React（`pnpm --offline` + `vue-tsc`）加速策略与 `.gitattributes` 统一 LF 建议。
- **Java + Vue 前后端分离双仓实战规范**：明确「一套需求规格说明书（SRS/PRD）管业务、各仓独立维护本仓 `spec.md`、横向仅通过 OpenAPI 契约锚定」；强化 `profiles/backend-service.md` 与 `profiles/web-frontend.md` 的 Java/Vue 专属 Rigour 红线示例与阈值调优（如 Java DTO/Entity 豁免、Vue SFC 行数放宽至 450～500 行与逻辑下沉）。
- **L1 轻量快车道**：`references/sdd-levels.md` 细化 L1 小特性允许单文件 `spec.md` 内嵌简版方案与验证清单，降低小改动文档开销。

**变更**：

- 基于真实项目（MusicFree 桌面端「睡眠定时」特性）端到端试点验证完成 `check_worktree.py`、双轮提交验证与指纹追溯链路。
- `assets/starter/AGENTS.template.md`、`assets/starter/sdd-workflow.template.md`、`assets/plan.template.md` 同步融入 Rigour MCP 闭环、唯一需求索引与 OpenAPI 契约锚点提示（内置 9 条 Rigour 规则保持逐字一致，无需重跑 `rigour rules`）。

**项目需要做什么**：

- 旧 `0.1.0` 项目无需修改现有 `AGENTS.md` 与 `rigour.yml`；运行 `check_migration.py` 查看 `0.2.0` 新增可选字段（`sdd.requirements_index`、`sdd.requirements_mode`、`gates.scoped_checks`），按需补充后将 `.agents/doc-governance.yml` 顶部更新为 `skill_version: 0.2.0` 即可，详见 `references/upgrade.md`。

## 0.1.0（起始版本，未稳定）

**兼容性**：起始版本，无上一版可比较。`0.x` 阶段次版本变化按「可能不兼容」处理，见 `upgrade.md`。

**包含内容**（首次发布，全部为新增）：

- 七步流程：Constitution → Specify → Clarify → Plan → Tasks → Implement → Validate；阶段文档路由；红线规范、Clarify、Plan 各有流程文档。
- 变更机制：入口只有 spec 与验收用例；C0~C3 分级；传导按绑定关系；迭代与任务只重新打开。
- 追溯与自验证：验收标准 `AC-n` 编号；用例、plan、tasks 的依据指纹；`check_trace.py`（`--impact`、`--fingerprint`）。
- 工作区与 git：一任务一 worktree；验证对象为具体提交；`check_worktree.py`（只读）。
- 文档治理：结构体检、拆分、占位符、过期与规模预算（`check_stale.py`）、Rigour 规则同步（`check_rigour_sync.py`）、MCP 与 skill 预装（`check_env.py`）。
- 三种接入阶段（A 从零 / B 中途 / C 仅文档）与三种工作类型（新建 / 梳理 / 日常）。
- 版本管理：`skill_version`、`check_migration.py`（只读）、本文件。
- 检查范围：所有检查脚本**不扫描 skill 自己的目录**（含 `SKILL.md` 的目录），不依赖项目配置；`check_env.py` 校验 skill 目录是其职责，不受影响。
- 元信息检查只认文档开头元信息表的「项」列，标题与正文里随口提到的字样不算（避免漏报）。
- **内置 Rigour 规则**（`assets/builtin-rules.yml`，9 条：A 字面匹配 G-01~G-04、B 按项目配置展开 G-05、C 流程类 G-07~G-10）：使用本 skill 的项目**必须**逐字写入规则源，`check_rigour_sync.py` 缺失或措辞不一致报错；`--self-check` 保证起步模板与唯一来源一致；项目 `ignore` 覆盖文档根时警告（用 glob 语义匹配，`**/docs/**` 会命中仓库根下的 `docs/`）。**措辞冻结**：改措辞属不兼容变更，须升版本并提示重新 `rigour rules`；新增规则只增编号。C 层**不能硬拦**，需 git hook 或 CI 配合。
- **触发范围**：凡涉及项目文档的新增、修改、移动、删除、拆分、合并都经本 skill（`change-mechanism.md` 的「文档更新入口」）；纯文字修订（C0）也触发，但只走**轻量档**（位置与类型、元信息、占位符与冲突标记三项检查）；拿不准是不是 C0 就按完整档。不触发：没有任何文档要更新的纯代码修改、与本项目无关的文档、skill 自身文件。
- 已有变更记录迁移：`history-migration.md`、`check_history.py`（只读）。识别**修订表、变更日志章节、行内版本说明、日期小节**（现行文档里按日期堆叠的过程记录，≥2 个日期标题且单调）；条目**按句**拆开、**按去向分类**（待办/未决、决策、当前事实、版本节点、验证流水、修订说明、可删），`--draft` 生成归档说明草稿（待办置顶）；另检查正文「更新日期」与元信息表矛盾。顺序为**先落地待办、改写当前事实（用户确认）、写 ADR，再迁移其余到 git、用户确认、最后删除**，不自动删除；「决策」须有原因，只有变化的归「当前事实」。
- 多人协作：`collaboration.md`（变更记录三层分工、归属、并行与冲突、评审）；文档**不设手工版本号**，元信息为「状态、更新日期、负责人」；`check_docs.py` 检查合并冲突标记与 spec 负责人；`check_worktree.py` 检查任务分支基于的 spec 是否落后、提交说明（默认关闭）。

**已知局限（影响是否升到 1.0.0）**：

- `check_worktree.py` 只用模拟的 git 输出验证过，**未在真实 git 下验证**。
- 端到端流程只在虚拟项目里走通，**未在真实项目里完整使用**。
- 触发描述（`description`）的实际触发效果未在真实对话中验证。

**项目需要做什么**：新接入的项目无迁移动作；**已有项目**需把 9 条内置规则逐字写入规则源，并运行 `rigour rules` 登记（`check_migration.py` 与 `check_rigour_sync.py` 会列出缺哪几条）。首次使用请在 `.agents/doc-governance.yml` 顶部写入 `skill_version: 0.1.0`（确认对齐后再写）。
