---
name: project-doc-governance
version: 0.2.0
description: 凡涉及项目文档的新增、修改、移动、删除、拆分、合并时使用，统一文档规范结构，并以 SDD 七步（Constitution→Specify→Clarify→Plan→Tasks→Implement→Validate）统一开发行为与验证；同时治理 Rigour 规则与 MCP 增量闭环、skill 预装与跨栈分层门禁；适用后端（Java/Rust/Go/Node）、Web 前端（Vue/React）、移动 App 及前后端分离双仓。【触发·文档】更新任何项目文档（宪法、红线、需求索引、spec、plan、tasks、用例、架构、契约、ADR、迭代与入口），搭建、梳理、清理、迁移变更记录；纯文字修订走轻量档。【触发·开发】新增或修改功能、改需求或验收标准、澄清、写 plan 与用例、拆任务、worktree 开发验证与关闭；改了行为未改文档也触发提示回写。【触发·配置】改 AGENTS.md、rigour.yml、.mcp.json、.agents/doc-governance.yml，增删红线，克隆后查环境。【不触发】无文档更新的纯代码修改；与本项目无关的文档；skill 自身文件。
---

# project-doc-governance

**凡涉及项目文档更新与需求驱动开发，都先经本 skill**：统一文档规范、SDD 七步与 Rigour MCP 增量闭环。skill 只提醒与建议，硬拦截由 Rigour、git hook、CI 承担。

**两套术语勿混用**：**工作类型**（新建 / 梳理 / 日常）；**接入阶段**（A 从零 / B 中途 / C 仅文档，记在 `adoption.mode`）。

| 想做什么 | 类型 | 流程与细则 |
| --- | --- | --- |
| 新项目建文档体系；整理需求 | 新建 | `bootstrap.md`（每步用户确认后写入）、`requirements.md` |
| 已有散乱文档整理、拆分、清理、迁历史 | 梳理 | `reorganize.md`、`cleanup.md`、`history-migration.md`（待办先落地再删） |
| 更新任何项目文档 / 变更功能需求 | 日常 | `change-mechanism.md`（C0 轻量档三项检查，C1 起完整档） |
| 新增功能、澄清、写方案用例、拆任务、验证关闭 | 日常 | 下方七步表、`workspace-git.md`、`test-cases.md`、`rigour-mcp-workflow.md` |
| 改红线 / `rigour.yml` / 查环境 / 升级迁移 | 日常 | `redlines.md`、`rigour-gates.md`、`mcp-skill-preinstall.md`、`upgrade.md` |

## 使用前提与节流铁律

**运行环境**：Python 3 + PyYAML；Windows 若 `python` 无输出改用 `py`；建议加 `-B` 运行脚本。文档统一 UTF-8、推荐仓库配 `.gitattributes` 锁定 LF。

1. 读取 `.agents/doc-governance.yml`（不存在走建立流程，不猜路径；缺段跳过对应功能）。
2. **需求规格说明书（PRD/SRS）固定与无 PRD 分流**（`requirements.md`）：
   - 已配 `sdd.requirements_index`：固定读该**薄索引**，按索引懒读对应章节/页码，**绝不整本加载大 PRD**。
   - **未配索引或无 PRD**：**必须先提示用户自行判断选择**（A 整理轻量需求草稿 / B 直接澄清写入 spec / C 补充绑定已有 PRD），**严禁擅自假设或闷头编需求**。
   - **前后端分离双仓**：以同一份 SRS/PRD 为上游业务标准，各仓独立维护本仓 `spec.md`，横向只通过 **OpenAPI / 接口契约** 对齐，不强行统一双仓 spec。
3. **上下文节流铁律**：校验规则速查见 `references/checks.md`，**只执行 `scripts/*.py` 读取输出，禁止 `read_file` 通读脚本源码**；建议在 `Clarify` 确认后、合入复验前执行 `/compact` 卸载早期上下文。

## 第一步：判定接入阶段（`adoption-modes.md`）

| 接入阶段 | 做法 |
| --- | --- |
| A 从零 | 走 `bootstrap.md`，只为本迭代特性写 spec，其余进特性清单 |
| B 中途 | 不补历史 spec；只为纳入特性反向整理或新建 spec（登记 `adopted_features`） |
| C 仅文档 | 走 `reorganize.md`；不动代码，不改 spec 含义 |

## SDD 七步与 Rigour MCP 闭环

```
Constitution → Specify → Clarify → Plan → Tasks → Implement → Validate
```

| 步骤 | 要点 | 细则 |
| --- | --- | --- |
| Constitution | 红线、技术基线、文档规范、本流程；红线英文命令句 | `redlines.md`、`doc-architecture.md` |
| Specify | 核对 PRD 索引（无 PRD 先让用户选）→ 拆特性 → `spec.md`（`AC-n`）；L1 可轻量单文件 | `requirements.md`、`spec-breakdown.md`、`sdd-levels.md` |
| Clarify | spec「需要确认」清零并回写，用户确认 | `clarify.md` |
| Plan | 读宪法+架构+已澄清 spec；写红线声明；前后端分离锚定 OpenAPI 契约；派生用例 | `plan.md`、`architecture.md`、`test-cases.md` |
| Tasks | 拆任务、纳入迭代；受影响范围门禁见 `gates.scoped_checks` | `iteration.md` |
| Implement | 一任务一 worktree；**Rigour MCP 闭环**：调研前 `brief`/`context_scope` → 新建前 `check_pattern` → 提交前 `review` | `workspace-git.md`、`rigour-mcp-workflow.md` |
| Validate | worktree 受影响范围快检与实测 → `--no-ff` 合入集成分支 → 复验 → 关闭并 `rigour_remember` + `check_stale` | `workspace-git.md`、`test-cases.md` |

**硬约束**：入口只有 spec 与验收用例（小改动重开旧任务不另建）；**用户只审 spec**；上游未完成不进下游；任务关闭与迭代结束时强制运行 `check_stale.py`，清理由用户逐项确认。

## 检查脚本（只执行不读源码，速查见 `references/checks.md`）

`check_docs`（结构、固定 PRD 索引、Clarify、Plan 红线）、`check_split`（拆分）、`check_trace`（追溯、`--impact`、`--fingerprint`）、`check_worktree`（只读 git 状态）、`check_stale`（过期与规模、`--refs`）、`check_rigour_sync`（内置规则与 `rigour.yml` 同步、`--self-check`）、`check_env`（MCP/工具/skill）、`check_migration`（升级缺口）、`check_history`（变更记录迁移）。

## 通用工作流与边界

1. 先判接入阶段与工作类型，日常只跑相关脚本；输出格式：`[级别] 路径 — 问题 — 依据 — 建议动作`。
2. 写/移/删文件及 git 写操作前先列清单并取得用户确认；删除/移动前全仓检索引用；不覆盖已有文件，缺信息写「需要确认」。
3. 不拦截提交、不自动改 `rigour.yml`、不手写 Rigour 规则 id 与文档指纹；内置 9 条规则必加且措辞冻结；C 层流程规则靠 git hook / CI 硬拦。
4. 参考细则全在 `references/`（含 `profiles/backend-service.md`、`web-frontend.md`、`mobile-app.md` 及 `rigour-mcp-workflow.md`、`release-notes.md`）。
