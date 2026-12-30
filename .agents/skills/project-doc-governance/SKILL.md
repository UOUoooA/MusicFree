---
name: project-doc-governance
version: 0.1.0
description: 凡涉及项目文档的新增、修改、移动、删除、拆分、合并时使用，统一文档规范结构，并以 SDD 七步（Constitution→Specify→Clarify→Plan→Tasks→Implement→Validate）统一开发行为与验证；同时治理 Rigour 规则、MCP 与 skill 预装；适用后端、Web 前端、移动 App。【触发·文档】更新任何项目文档（宪法、红线、spec、plan、tasks、用例、架构、接口说明、参考资料、ADR、迭代、README 与入口），搭建、整理、梳理、清理、评审文档，迁移已有变更记录；纯文字修订也触发，走轻量检查。【触发·开发】新增或修改功能、改需求或验收标准、澄清、写 plan 与用例、拆任务、在 worktree 开发并验证、关闭任务；修 BUG、改文案日志、重构等纯代码改动也触发，用于判断走修复流还是完整流，并控制测试范围与 Rigour 频率；改了行为却没改文档也触发，提示回写。【触发·配置】改 AGENTS.md、rigour.yml、.mcp.json、.agents/doc-governance.yml，增删红线，克隆后检查环境。【不触发】与本项目无关的文档；skill 自身文件。
---

# project-doc-governance

**凡涉及项目文档更新，都先经本 skill**：统一文档规范结构，并以 SDD 七步统一开发行为与验证。只提醒与建议，不做硬拦截；硬拦截由 Rigour、git hook、CI 承担。

**两套术语，不要混用：**

- **工作类型**（你现在要做什么）：**新建**、**梳理**、**日常**。
- **接入阶段**（项目处于哪个阶段）：**A 从零**、**B 中途**、**C 仅文档**，记录在配置 `adoption.mode`。

**我现在想做什么 → 去哪：**

| 想做什么 | 工作类型 | 流程 |
| --- | --- | --- |
| 新项目搭建文档体系；没有 PRD 要整理需求 | 新建 | `bootstrap.md`（识别类型→确认选择→治理文档→需求→架构→特性拆解，**每步用户确认后写入**）、`requirements.md` |
| 已有散乱文档要整理、拆分、清理 | 梳理 | `reorganize.md`（盘点→分类→对照目标→清单，**用户确认后分批执行**）、`cleanup.md` |
| **更新任何项目文档**（新增、修改、移动、删除、拆分、合并） | 日常 | `change-mechanism.md` 的「文档更新入口」：先判级，C0 走**轻量档**（三项检查），C1 起走完整档 |
| 新增或修改功能、改需求/spec/验收、澄清、写 plan 与用例、拆任务 | 日常 | 下方七步表、`change-mechanism.md` |
| **小 BUG、文案、日志、重构等不改 spec 的改动**（修复流：跳过 Specify/Clarify） | 日常 | `dev-flow.md` |
| 开发、验证、关闭任务；**怎么跑测试、什么时候跑 Rigour** | 日常 | `dev-flow.md`、`workspace-git.md`、`test-cases.md` |
| 多人同时改文档、合并冲突、评审意见放哪、变更记录怎么留 | 日常 | `collaboration.md` |
| 文档里已有变更记录或按日期堆叠的过程记录（修订表、`## 2026-12-24 …` 日期小节），要迁到 git 再删 | 梳理 | `history-migration.md`（**待办须先落地再删**） |
| 改红线或 `rigour.yml`；克隆后检查环境 | 日常 | `redlines.md`、`rigour-gates.md`、`mcp-skill-preinstall.md` |

## 使用前提

**运行环境**：Python 3 + PyYAML（`pip install pyyaml`）；F5 回写提醒需要 git 仓库。Windows 上若 `python` 无输出（应用商店占位程序），改用 `py`。文档需为 UTF-8。

1. 读取 `.agents/doc-governance.yml`。不存在：**建立**流程会生成它；其他流程提示用户先建立，不要猜测路径。配置缺某段时，跳过对应功能并说明。
2. 识别项目类型（后端 / Web 前端 / 移动 App，可组合），见 `references/profiles/README.md`。不确定就问用户。
3. 规则正文以项目自己的宪法文档为准。skill 只引用，不复制。

## 第一步：判定接入阶段

**先确认接入阶段**（`references/adoption-modes.md`），再选工作类型，不要默认从零新建：

| 接入阶段 | 起点 | 怎么做 |
| --- | --- | --- |
| A 从零 | 空仓库或刚起步 | 新建，`bootstrap.md` 全套 |
| B 中途 | 已有代码与历史 | 不追溯补历史 spec；只为**首批纳入特性**反向整理 spec（标「待确认」）；此后走变更机制 |
| C 仅文档 | 代码不动，只整理文档 | 梳理，`reorganize.md`；不改代码，不改 spec 含义 |

记录在配置 `adoption.mode`，脚本据此调整检查范围。**判断不清就问用户。**

## 变更入口（硬约束）

任何需求或行为变化：**入口只有 spec，其次是验收用例**。迭代与任务是有限定义的，小改动不新增、不批量改写，只**重新打开**已有任务或迭代。传导按**绑定关系**做最小更新，不整层重写。详见 `references/change-mechanism.md`。

## 工作流程（SDD 七步）

```
Constitution → Specify → Clarify → Plan → Tasks → Implement → Validate
```

| 步骤 | 要点 | 细则 |
| --- | --- | --- |
| Constitution | 红线、技术基线、文档规范、本流程；**红线按规范书写** | `redlines.md`、`doc-architecture.md` |
| Specify | 需求依据 → 拆特性 → spec（`AC-n`） | `requirements.md`、`spec-breakdown.md`、`sdd-levels.md` |
| Clarify | spec 未决问题清零并回写，用户确认 | `clarify.md` |
| Plan | 读宪法+架构+已澄清 spec；写红线声明；派生用例 | `plan.md`、`architecture.md`、`test-cases.md` |
| Tasks | 拆任务、纳入迭代 | `iteration.md` |
| Implement | 一任务一 worktree，按提交开发 | `workspace-git.md` |
| Validate | 合入前验证、合入、集成分支复验 | `workspace-git.md`、`test-cases.md` |

**用户只审 spec**；下游由模型派生并经脚本核对，按绑定关系最小传导（`closed-loop.md`）。**上游未完成不进下游**：需求未确认不 Specify；spec 有未决项不 Plan；plan 缺红线声明不 Tasks。

**测试只跑相关的，默认不跑全量；Rigour 只在提交前或变动大时跑**。「相关」按**改动路径**对照宪法里的映射表推出（含合入后复验），新建 worktree 的冷编译与缓存共享见 `dev-flow.md` §6、§7。

**清理时点**：日常检查附清理建议摘要；**任务关闭、迭代结束时强制**运行 `check_stale.py` 并向用户汇报，**清理由用户逐项确认，不自动删除**（`cleanup.md`）。

**宪法必须写入工作流程**：项目宪法须包含七步流程、**阶段文档路由**（每步必读/产出/下游读取）、初始开发、功能优化（变更）、工作区与 git、评审与回写。起步模板 `assets/starter/sdd-workflow.template.md`，红线模板 `assets/starter/constitution-redlines.template.md`。宪法缺这些章节时提示补全，**不得**把流程细则塞进 SKILL.md。

## 检查功能

脚本在 `scripts/`，全部**只读**。**日常不要读脚本源码**：什么时候跑哪个、常见告警怎么处理，看 `references/checks-quickref.md`；功能清单（F1~F22）看 `references/checks.md`。只有脚本行为与速查不符时才读源码。

## 工作流（通用）

1. 先判断工作类型（新建 / 梳理 / 日常）再选流程；日常只运行相关脚本。脚本输出是事实依据，模型负责解读、排序、给建议。
2. 输出格式：`[级别] 路径 — 问题 — 依据 — 建议动作`，级别为 错误/警告/提示。
3. 写文件、移动、删除之前，先列清单并取得用户确认；删除或移动前先提醒全仓库检索引用。
4. 不覆盖已有文件；缺信息写「需要确认」，不编造；用例与 plan 由模型派生，用户抽查。

## 边界

- 不拦截提交，不自动改 rigour.yml，不手写 Rigour 规则 id 与指纹。**内置 Rigour 规则必加、措辞不得改**（`assets/builtin-rules.yml`，见 `rigour-gates.md`）；其中流程类（G-07~G-10）Rigour 不能硬拦，需 git hook 或 CI 配合。
- 不替项目决定规范（如元信息必填字段、目录是否允许、阈值），只给选项与影响，通过配置接收。
- 不检查业务代码质量与业务红线本身；脚本无法判定的项标注「需人工确认」。
- 帮用户建立或梳理时，只处理用户指定的范围，不顺带审计整个项目。
- **不触发**：与本项目无关的文档；skill 自身的文件。**触发≠完整执行**：C0 文字修订只做轻量三项检查，拿不准是不是 C0 就按完整档；**纯代码改动也触发，但只用来分档**（`dev-flow.md`）——不改 spec 的走修复流，**不新建文档、不动文档**，只控制测试范围与 Rigour 频率。
- git 写操作（建 worktree、提交、合并、回滚）由模型在用户确认后执行；脚本只读。

## 参考

细则都在 `references/`，按需读取，名称见上文各表；其余：`dev-flow.md`（开发分档、测试、门禁频率）、`checks-quickref.md`、`checks.md`、`upgrade.md`（版本与升级）、`release-notes.md`（各版本变更说明，**升级前必读**）、`collaboration.md`、`history-migration.md`、`adoption-modes.md`、`closed-loop.md`、`sdd-levels.md`、`iteration.md`、`architecture.md`、`spec-breakdown.md`、`doc-architecture.md`、`clarify.md`、`plan.md`、`config-guide.md`、`profiles/`。
