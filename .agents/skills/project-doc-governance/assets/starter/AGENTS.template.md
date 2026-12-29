# {{项目名}} 智能体入口（唯一事实源）

> 本文件是所有智能体与开发者的唯一入口。规则正文在 `docs/constitution/`，工作流在 `docs/sdd/`。不要在其他位置复制规则。
> 规则用英文命令句书写，便于 Rigour 识别；改动措辞会改变规则 id，须同步 `rigour.yml` 的 `rules:`。

## 0 内置规则（project-doc-governance，必加，措辞不得改动）

> 以下规则由 skill 提供，唯一来源 `assets/builtin-rules.yml`。**逐字写入，不得改措辞**：改一个字，Rigour 的规则 id 就变。
> `<docs.roots>`、`<docs.doc_standard_file>` 按项目配置展开成具体路径后写入（`check_rigour_sync.py` 会逐条核对）。
> G-01~G-05 可由 Rigour 字面匹配；**G-07~G-10 是流程类，Rigour 只能 ask-agent，不能硬拦**，需要 git hook 或 CI 配合。

- Never create a `reviews/`, `changes/` or `archive/` directory under any documentation root.
- Never create or keep a file named `CHANGELOG.md` under any documentation root.
- Never commit a file containing a merge conflict marker line starting with `<<<<<<<` or `>>>>>>>`.
- Never put a version number or a date in the file name of a `.md` document.
- Never add a new `.md` file outside <docs.roots> and the directories defined in <docs.doc_standard_file>.
- Always confirm or update `spec.md` before changing behaviour.
- Always commit a spec change and the matching code change together.
- Never bypass the commit hook with `--no-verify`.
- Always use one worktree and one branch per task.

## 1 项目红线（摘要）

- Never {{禁止事项，点名具体路径或标识符}}.
- Always {{必须事项，可机械检查的写法}}.

## 2 SDD 工作流

Constitution → Specify → Clarify → Plan → Tasks → Implement → Validate，详见 `docs/sdd/workflow.md`；流程类约束见上文内置规则 G-07~G-10。


## 3 文档地图

| 位置 | 用途 |
| --- | --- |
| `docs/constitution/` | 工程红线、技术基线、文档规范（最高约束） |
| `docs/sdd/` | SDD 流程、模板 |
| `docs/standards/requirements-index.md` | 唯一需求与原型索引（如有固定 PRD 则只读此薄索引并按章懒读；无 PRD 时先提示用户选择） |
| `docs/adr/` | 架构决策记录，只增不改 |
| `{{模块}}/docs/` | 模块级文档 |

## 4 智能体行为约定与 Rigour MCP 闭环

- 以代码与本入口为准；信息缺失或无 PRD 时先向用户提示并确认，不自行假设。
- **Rigour MCP 四步闭环**：调研读码前先调 `rigour_brief` / `rigour_recall` / `rigour_context_scope` 定最小范围；新建函数或组件前调 `rigour_check_pattern`；提交前优先调 `rigour_review` 增量审校；任务关闭前用 `rigour_remember` 沉淀高价值避坑记忆。
- **上下文节流**：执行 `.agents/skills/project-doc-governance/scripts/*.py` 获取结果，不读取脚本源码；长任务在 Clarify 确认后与合入复验前建议执行 `/compact`。
- 修改文档路径时同步修复引用，并全仓库检索旧路径。

## 5 开发环境与预装

- 项目级 MCP 配置见 `{{MCP 配置文件}}`。
- {{必装工具与版本}}（建议配置 `.gitattributes` 统一源码与文档为 LF；多 worktree 场景复用语言编译缓存）。
