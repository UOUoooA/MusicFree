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
| `docs/adr/` | 架构决策记录，只增不改 |
| `{{模块}}/docs/` | 模块级文档 |

## 4 智能体行为约定

- 以代码与本入口为准。
- 信息缺失或冲突时，在文档「需要确认」中写明，不自行假设。
- 修改文档路径时同步修复引用，并全仓库检索旧路径。

## 5 开发环境与预装

- 项目级 MCP 配置见 `{{MCP 配置文件}}`。
- {{必装工具与版本}}。
