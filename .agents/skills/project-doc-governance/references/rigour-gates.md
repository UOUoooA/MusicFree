# Rigour 门禁规则同步

本 skill 的门禁层使用 Rigour：规则书面写在规则源文件（如 `AGENTS.md`）里，Rigour 按条目哈希 id 在 `rigour.yml` 的 `rules:` 中登记。

## 结构（以项目 rigour.yml 为准）

- `ignore`：跳过检查的路径。
- `gates.safety.protected_paths`：受保护文件。
- `gates.team_rules`：检查规则源文件（如 AGENTS.md）中的 must / never 规则。
- `gates.environment.tools`：开发环境必备命令，key 只能是 PATH 上的裸命令名。
- `rules:`：key 是规则原文的哈希 id，值含 `mode` 与 `rule` 原文。

## 同步要求（F7）

1. 规则源文件里每条 must / never / always 命令句，在 `rules:` 中应有一条 `rule` 原文与之**逐字相同**的条目。
2. 措辞改动会使哈希 id 改变：需重新执行 `rigour rules` 取新 id，并同步 `rigour.yml`。
3. `rules:` 里存在但规则源文件里已没有的条目是孤儿条目，应提醒删除。
4. `ignore`、`protected_paths` 的改动需人工确认意图，脚本只报告差异。

## 三类规则的拦截能力（F8）

| 类型 | 特征 | 能否机械拦截 |
| --- | --- | --- |
| 字面匹配 | 点名具体禁用的标识符或模式 | 能，对改动行直接匹配 |
| ask-agent | 点名文件、目录或标识符，但需判断 | 仅 agent 自报，Rigour 本身不能硬拦 |
| 点不到文件或代码 | 如「运行全量回归」这类过程性要求 | 仅开启 AI 评审时检查，应改用 git hook 或 CI |

写新规则时的建议：用英文命令句；点名具体路径与标识符；缺失型规则（「必须有 X」）改写成可匹配的禁止型规则，或交给 CI。

## 不属于 Rigour 的内容

- 外部应用内的设置（如数据库工具的只读开关），Rigour 读不到，只能靠规则文字与只读账号保证，列入人工确认。
- 需要运行代码才能判定的契约一致性，交给 CI。

## 内置规则（必加）

本 skill 带一套**内置 Rigour 规则**，使用本 skill 的项目**必须**把它们写进规则源文件（默认 `AGENTS.md`）。唯一来源：`assets/builtin-rules.yml`，起步模板 `assets/starter/AGENTS.template.md` 已含这些规则。

| 层 | 规则 | 能否硬拦 |
| --- | --- | --- |
| **A 字面匹配**（路径由 skill 规定，对所有项目生效） | G-01 不得在文档根下建 `reviews/`、`changes/`、`archive/`；G-02 不得有 `CHANGELOG.md`；G-03 不得提交含合并冲突标记的文件；G-04 文档文件名不得带版本号或日期 | **能**，Rigour 对改动行字面匹配 |
| **B 按项目配置展开** | G-05 不得在文档根与文档规范定义的目录之外新增 `.md`（`<docs.roots>`、`<docs.doc_standard_file>` 按配置展开成具体路径） | 展开后能 |
| **C 流程类** | G-07 改行为先改 spec；G-08 spec 与代码同一次提交；G-09 不得用 `--no-verify`；G-10 一任务一 worktree 一分支 | **不能**：点不到具体文件或代码，Rigour 只能 ask-agent；硬拦要靠 git hook 或 CI |

> 编号 G-06 保留不用（曾考虑「不得弱化 rigour.yml」，与 Rigour 自带的 `protected_paths` 重复，改由配置承担）。

### 措辞冻结

规则文本与 Rigour 的规则 id 绑定：**改一个字，id 就变**。所以：

- 项目里必须**逐字**写入，`check_rigour_sync.py` 逐条比对，缺失或措辞不一致都报**错误**。
- **改措辞属于不兼容变更**，必须升 skill 版本，并在 `release-notes.md` 写明「需重新运行 `rigour rules` 登记」；**新增规则只增编号，不改旧条**。
- B 层规则缺项目配置（`docs.roots`、`docs.doc_standard_file`）时**不猜路径**：警告并要求补配置，不做比对。

### 与项目 `ignore` 的冲突

Rigour 的 `ignore` 若覆盖了文档根（例如 `**/docs/**`），针对文档目录的内置规则（G-01、G-02、G-05）在被忽略的路径上**不会被 Rigour 检查**，实际只剩 ask-agent。`check_rigour_sync.py` 会警告。**是否调整 `ignore` 由项目决定**，skill 不改项目的 `rigour.yml`。

### 强制力从哪来

skill 不能直接改项目的 `AGENTS.md` 与 `rigour.yml`（见边界）。「必加」靠三件事：**建立流程生成时必须写入**、**`check_rigour_sync.py` 发现缺失报错**、**`check_rigour_sync.py --self-check` 保证起步模板与唯一来源一致**（skill 自检，不需要项目配置）。

### 关闭

`gates.require_builtin_rules: false` 可关闭检查（不建议；关闭后项目失去这些约束）。

## 接入方式：MCP 首选，CLI 次要，hooks 兜底

Rigour 触达 agent 有三条路，**分工不同，不要混为一谈**：

| 层 | 定位 | 做什么 |
| --- | --- | --- |
| **MCP** | **首选接入**。agent 主动调用 | 按下表把工具绑定到任务阶段 |
| **CLI** | **次要**。MCP 不可用时的降级 | 与 MCP 等价的命令行形式（如 `rigour review --base <集成分支>` 对应 `rigour_review`） |
| **hooks / pre-push** | **强制兜底**，不依赖 agent 是否调用 | 编辑后检查、agent 宣布完成前审查、push 前拦截 |

**为什么 MCP 首选之外还要知道 hooks**：Rigour 官方的区分是「hooks 强制，MCP 帮 agent 通过」——hooks 在固定时刻无论 agent 是否请求都会跑，MCP 是 agent 自己调用的工具。**只接 MCP、不装 hooks，等于全靠 agent 自觉**，本 skill 的 C 层流程规则（G-07~G-10）因此仍然不能硬拦（见上文）。是否装 hooks 由项目决定，skill 只提醒。

### MCP 工具与任务阶段的绑定

把「可调用」写成明确动作。**下表是 skill 的建议，工具名与行为以项目安装的 Rigour 版本为准**（官方文档有更新时以官方为准，不要凭本表断言某工具一定存在）：

| 阶段 | 优先用的 MCP 工具 | 作用 | MCP 不可用时 |
| --- | --- | --- | --- |
| 任务开始 | `rigour_brief`（可加 `rigour_recall`） | 取团队规则、已验证的经验、将要改动文件相关的约定 | 读规则源文件（如 `AGENTS.md`） |
| 读大文件前 | `rigour_context_scope` | 先拿最小编辑范围与签名，再决定读哪些文件 | 用 `ripgrep` 定位后分段读 |
| 新建函数、组件、类之前 | `rigour_check_pattern` | 先问是否已有可复用的 | 全仓库检索同名或同义实现 |
| 提交前 | `rigour_review`，必要时 `rigour_check` + `rigour_get_fix_packet` | **只看本次改动引入的问题**，不吐全仓存量 | `rigour review --base <集成分支>` |
| 任务关闭前 | `rigour_remember` | 沉淀本任务踩到的坑与约定，供后续会话复用 | 把有效结论回写文档（`closed-loop.md`），记忆库是可选项 |

要点：

- **提交前用增量审查**（`rigour_review`，或 CLI 的 `rigour review --base`），不要用全仓扫描（`rigour_check` 的 `scope: "repo"`、不带范围的全仓 CLI 检查）。全仓扫描会把历史存量一并吐进上下文，信噪比低。**全仓审计是单独的动作，由用户提出时才做。**
- **这与 `dev-flow.md` §4 一致**：Rigour 只在任务完成、提交前跑一次，**这一次优先走增量审查**。
- **`rigour_remember` 是可选的**：它写入的是 Rigour 自己的记忆库，**不替代把有效结论回写 spec/plan**。值得记的是跨任务的避坑经验，一两条即可，不要把过程流水写进去。
- **MCP 工具默认只列出「核心」几个**，以节省每次会话的上下文；`context`、`telemetry`、`governance` 等组需在 Rigour 的 `RIGOUR_MCP_TOOLS` 里开启（这是官方的刻意取舍，不是缺陷）。**没列出的工具仍可按名字调用。**

### worktree 下 Rigour 的失效风险

本 skill 要求**一任务一 worktree**，这与 Rigour 有一个**与技术栈无关**的交集，所有用 worktree 的项目都会遇到：

- **团队级 hooks 依赖仓库里提交的启动器**（`.rigour/bin/rigour.mjs`，由 `rigour setup --team` 写入并**随仓库提交**）。官方说明：**在没有它的检出上，hook 什么也不做**。若该目录被 `.gitignore` 忽略、没有提交，worktree 里 hooks 会**静默不生效**，没有任何报错。
- **git 的 pre-push hook 在 `.git/hooks/`，克隆不会带上**，**每个克隆都要跑一次 `rigour setup`**。多个 worktree 共用同一个 `.git`，通常共享这份 hook；但新克隆没跑过就没有。
- **怎么确认**：用 Rigour 自带的 `rigour doctor`（它会报告每一项是在工作、已配置、损坏还是缺失，并给出修复命令）。**skill 的脚本不启动子进程，无法替你跑 `rigour doctor`**，只能只读地检查「证据文件在不在」（见下）。

### 脚本能检查什么、不能检查什么

`check_env.py` 是**配置驱动**的，不内置任何 Rigour 细节。要让它检查 Rigour 的接入，在 `.agents/doc-governance.yml` 的 `preinstall` 里配置（**以下为示例，具体路径取决于项目用哪个 agent，skill 不替项目决定**）：

| 想检查 | 配置 | 说明 |
| --- | --- | --- |
| MCP 已注册 | `required_mcp: [rigour]` | 查 `.mcp.json` 里是否有 `rigour`。**注意**：`rigour setup` 的个人安装把 MCP 注册在用户级配置而非仓库内，此时本项不会命中，团队安装（`rigour setup --team`）才写入仓库的 `.mcp.json` |
| Rigour 已安装 | `required_tools: {rigour: ">=0.0.0"}` | 只查在不在 PATH 上 |
| hooks 是否落地、`rigour doctor` 是否通过 | `manual_checks: ["运行 rigour doctor，确认 hooks 与 MCP 均为 working 或 set up"]` | 脚本读不到，输出「需人工确认」，**不判定通过或失败** |

**不能检查的**：hooks 是否真的在触发、`.git/hooks/pre-push` 是否装好、MCP 工具是否被真正调用。这些只能靠 `rigour doctor` 与人工确认。**本 skill 没有脚本能证明 Rigour MCP 在某次任务里被用上了。**

### 不写成内置规则的原因

「提交前必须 `rigour review` 无发现」「新建 helper 前先 `rigour_check_pattern`」**没有做成内置规则（G-11、G-12）**，原因：规则依赖 MCP 已在项目里安装，而 skill 不能假设每个项目都装了；且新增内置规则会让已接入项目重新 `rigour rules` 登记。**项目想要时，可把这两句写进自己的规则源**（Rigour 官方也提供了一段 `## Rigour` 的 AGENTS.md 模板，措辞以官方为准）；**写进去之后措辞即被冻结**，同样遵循上文的措辞冻结规则。
