# 需求来源处理与无 PRD 分流（Q）

SDD 链路：**需求唯一依据（SRS/PRD）→ 架构设计 → 特性拆解 → spec → plan → tasks → implement → validate**。本文规范「需求从哪来、如何固定给 skill、没有 PRD 时如何交给用户判断、以及前后端分离项目如何同源不耦合」。

## 1 核心原则

1. **业务唯一事实源**：存在需求规格说明书（SRS / PRD / 原型 / 工单）时，以它为全团队（产品、后端、前端、测试）唯一业务标准。
2. **薄索引常驻 + 正文按节懒读**：本地只维护轻量索引文件（如 `docs/standards/requirements-index.md`），登记唯一 PRD 位置、章节号/页码与链接，**严禁把整本大 PRD 复制到仓库或塞进 `budget.required_reading`**（避免每轮重复消耗数万上下文 Token）。
3. **前后端分离不强行统一 `spec.md`**：Java 后端仓与 Vue 前端仓共指同一份 SRS/PRD 章节（上游业务同源），但各自仓库独立维护本仓 `spec.md`（后端写领域/权限/数据/事务 AC，前端写交互/状态/空错态/兼容 AC）；横向只通过 **OpenAPI / 接口契约** 锚定对接，避免两端 spec 指纹互相污染。
4. **不替用户做决定**：缺 PRD 或信息冲突时，停下来向用户提示并由用户自行判断选择，不编造需求。

## 2 入口判定：先查配置 `sdd.requirements_index`

启动新功能或 Specify 前，先读取 `.agents/doc-governance.yml` 的 `sdd.requirements_index` 与 `sdd.requirements_mode`：

| 项目现状 | 判断 | 走哪条流程 |
| --- | --- | --- |
| 已配置 `sdd.requirements_index` 且文件存在（状态「现行」） | 已有固定需求源 | 走「场景一」：读索引定位本特性章节，懒读正文对应小节 |
| 未配置 `sdd.requirements_index`，且 `requirements_mode` 为 `auto`（默认） | 未知是否有 PRD | **走「场景二」：向用户提示并请用户自行判断选择（A / B / C）** |
| 未配置索引，且项目显式声明 `requirements_mode: "interactive"` | 团队约定无独立 PRD | 向用户简短确认本次仍按交互澄清起草（还是临时有外部 PRD），确认后走选项 A 或 B |

## 3 场景一：已有固定需求规格说明书（固定绑定法）

按 PRD 实际存放形态，将唯一位置登记在 `docs/standards/requirements-index.md`（模板：`assets/requirements-index.template.md`，状态置为「现行」），并在 `.agents/doc-governance.yml` 固定挂载：

```yaml
sdd:
  requirements_index: "docs/standards/requirements-index.md"
  requirements_mode: "index"
```

| PRD 形态 | 索引登记方式 | AI 读取策略 |
| --- | --- | --- |
| **本地 Markdown**（同仓或独立 PRD 仓/多根工作区） | 登记相对路径与章节锚点（如 `../prd-repo/docs/prd.md#41-订单导出`），文件头须含 `状态: 现行` | 只读索引中当前特性对应的章节行范围 |
| **在线平台**（飞书 / 语雀 / Notion / Confluence / 蓝湖） | 登记主链接与各章节 URL；有 MCP 时将 MCP 名写入 `preinstall.required_mcp` | 有 MCP 时按章节链接精准拉取；无 MCP 时请用户提供当节内容 |
| **Word / PDF**（`.docx` / `.pdf`） | 放固定目录（必要时列入 `docs.exempt_dirs`），索引登记文件路径 + **起止页码** + 章节号 | 按索引页码分页读取，不整本解析 |

绑定后，`check_docs.py` 会机械校验：
- **Q0a**：`sdd.requirements_index` 指向的索引文件必须存在且状态在 `confirmed_status`（默认「现行」）内；
- **Q0b**：所有 `spec.md` 的「需求章节引用」必须引用该索引文件，或引用索引正文里登记过的路径/URL，防止 AI 绕开指定 PRD 自建野需求。
- `check_stale.py` 会自动把 `sdd.requirements_index` 计入 AI 必读集合并豁免孤儿告警。

## 4 场景二：没有需求规格说明书（必须提示用户自行判断）

当项目中**没有配置 `sdd.requirements_index`（或没有现成 PRD/SRS）**时，AI **不得静默跳过，也不得擅自决定要不要写 PRD**，必须明确向用户发出提示，请用户按本次需求规模自行选择以下三条路径之一：

> **给用户的标准提示要点**：
> 检测到本项目当前未固定需求规格说明书（`sdd.requirements_index` 未配置）。请确认本次需求希望按哪种方式推进：
> - **选项 A（先整理轻量需求草稿，再写 spec）**：适合全新核心模块、复杂业务或需前后端多人对齐的场景；先按 `assets/prd.template.md` 整理需求草稿并逐节确认，升为「现行」后登记进索引，再进入 Specify。
> - **选项 B（无独立 PRD，直接澄清后写入 spec）**：适合中小功能、老项目中途单端迭代或用户口述已很清晰的场景；免写独立 PRD，通过一次集中提问澄清核心边界，将确认结果直接沉淀至该特性 `spec.md`（需求引用注明「依据：用户对话确认，无独立 SRS」），用户审核 `spec.md` 后直接进入 Plan。
> - **选项 C（其实已有外部 PRD/原型）**：由用户提供线上链接或本地路径，立即生成 `docs/standards/requirements-index.md` 并写入 `sdd.requirements_index` 固定下来，再按场景一执行。

### 选 A 时的草稿整理规则

1. **收集素材**：结合用户口述、聊天记录、原型截图、既有接口，素材不足时用下方提问清单**一次问完**。
2. **整理草稿**：按 `assets/prd.template.md` 填写；追不到素材的内容不写或标「需要确认」，推断内容单独标注 `（推断，待确认）`。
3. **逐节确认**：用户确认后状态改为「现行」，登记进需求索引；未确认的草稿不得作为 `spec.md` 依据。

### 选 B 时的轻量兜底规则

1. 使用下方提问清单，一次性向用户确认影响范围与验收的关键问题（最多 5～7 题）。
2. 将用户确认结果直接写入特性 `spec.md`（若项目开启了 `require_confirmed_requirement`，可在特性目录下附极简 `requirements.md` 摘要并经用户确认置为「现行」，或将 `sdd.requirements_mode` 设为 `interactive` 并注明用户口述确认）。
3. 严禁未获用户确认即进入 Plan 与编码。

### 提问清单（素材不足时一次问完）

| 类 | 问题 |
| --- | --- |
| 目标 | 要解决什么问题？成功怎么衡量？ |
| 用户 | 谁在用？有哪些角色？各自能做什么？ |
| 范围 | 本期做什么？明确不做什么（非目标）？ |
| 流程 | 主流程是什么？有哪些异常和边界情形？ |
| 数据 | 涉及哪些核心对象？数据从哪来、到哪去（本地还是云端同步）？ |
| 集成 | 对接哪些外部系统或跨仓接口？契约由谁提供？ |
| 非功能 | 性能、安全、兼容性、合规有硬性要求吗？ |
| 约束 | 技术栈、依赖限制、运行形态（离线/后台/多端）有哪些约束？ |

## 5 与项目类型的关系

- **Java 等后端服务**：需求索引重点登记业务规则章节与外部对接契约位置；接口细节留到 Plan 产出 OpenAPI 契约。
- **Vue / React 等前端与 App**：需求索引同时登记 PRD 章节号与原型/设计稿链接，不复制交互长文；具体页面空态、加载态、兼容范围沉淀在本仓 `spec.md`。
