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
