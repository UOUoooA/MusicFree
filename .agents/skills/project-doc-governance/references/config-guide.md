# 配置说明与跨项目复用

skill 本体不含任何项目路径。换项目只需新增 `.agents/doc-governance.yml`，字段含义见 `assets/doc-governance.example.yml` 的注释。

## 最小配置

只检查文档大小与结构时，配置可以只有：

```yaml
version: 1
docs:
  roots: ["docs"]
```

`sdd`、`gates`、`preinstall` 三段按需增删，缺哪段，对应功能（F2/F3、F7/F8、F9/F10）就不运行。

## 功能与配置依赖

| 功能 | 依赖配置段 | 缺配置时 |
| --- | --- | --- |
| F1/F6 体检、残留 | `docs` | 提示创建配置 |
| F2/F3 分级、补全 | `sdd` | 跳过并说明 |
| F4 拆分 | `docs`、`split` | 使用默认阈值 |
| F7/F8 门禁 | `gates` | 跳过并说明 |
| F9/F10 预装 | `preinstall` | 跳过并说明 |

## skill 不做的决定

以下属于项目规范决策，skill 只通过配置接收，不替项目设定：

- 元信息必填哪些字段、哪些文档豁免。
- 哪些目录允许、哪些禁止。
- 文档拆分与 SDD 分级的阈值是否沿用默认值。
- 哪些 MCP、工具、skill 是必装。

## 复用步骤

1. 复制 `.agents/skills/project-doc-governance/` 到目标仓库。
2. 复制 `assets/doc-governance.example.yml` 为 `.agents/doc-governance.yml` 并按项目修改。
3. 安装依赖：`pip install pyyaml`（Windows 上若 `python` 是应用商店占位程序，用 `py`）。
4. 先只运行 `check_split.py`，确认配置被正确读取，再运行其余脚本。

## 规则格式可配置（F7）

规则源文件里规则怎么写，各项目不同。`gates.rule_pattern` 用正则指定：

- 对每一行（去掉首尾空白后）做 `match`，第 1 个捕获组是规则原文。
- 原文须与门禁配置 `rules:` 里的 `rule` 字段逐字相同。
- 留空使用默认：`^- ((?:Never|Always|Every|Must)\b.*)$`。
- 例：规则写成表格行 `| R-01 | 禁止 X |`，可配 `^\|\s*R-\d+\s*\|\s*(.+?)\s*\|$`。
- 正则无效或没有捕获组时脚本报错退出；一条都没匹配到时给出警告，避免静默通过。

`gates.identifier_pattern` 决定哪些规则被提示为「未点名具体标识符」，默认认反引号包裹的内容。

## 工具版本探测（F9）

`preinstall.required_tools` 的值有两种写法：

- 字符串：`"22.13.0"` 要求精确版本；`">=0.0.0"` 只检查已安装。
- 映射：`{version: "...", probe: {from: path|file, file: "...", regex: "..."}}`，用正则从可执行文件路径（`path`）或同目录文件内容（`file`）读取版本，第 1 个捕获组为版本号。

脚本不启动子进程。读不到版本时输出「需人工确认」，不判定通过或失败。`node` 有内置推断（路径中的 `vX.Y.Z`、随附 `node_version.h`），无需配置 probe。

## 元信息按类型区分（F1）

`docs.meta_header_fields` 是默认必填字段；`docs.meta_header_overrides` 按路径片段覆盖。例如 ADR 的语义是「状态 + 日期」：

```yaml
docs:
  meta_header_fields: ["状态", "更新日期"]
  meta_header_overrides:
    adr: ["状态", "日期"]
```

路径中含该片段（如 `docs/adr/0001-x.md` 含 `adr`）就用覆盖的字段。字段由项目决定，skill 不预设。

## 入口文件占位符（F1）

`entry_files` 列出不在文档根下的入口文件（如 `AGENTS.md`）。脚本会检查其中是否残留 `{{...}}`。`gates.rules_source` 指向的文件自动包含在内。

## 固定需求索引与无 PRD 模式（F23，自 0.2.0 引入）

- `sdd.requirements_index`（可选，默认 `""`）：固定唯一需求索引路径（如 `"docs/standards/requirements-index.md"`）。配置后：
  - `check_docs.py` 会校验索引文件存在且状态在 `sdd.confirmed_status` 内（Q0a），并校验每份 `spec.md` 的「需求章节引用」指向该索引或索引正文里登记过的本地路径/URL（Q0b），防止绕开固定 PRD 自建需求；
  - `check_stale.py` 自动将其纳入「AI 必读集合」预算并豁免孤儿提示。
  - **薄索引原则**：只挂索引不挂整本大 PRD，避免上下文膨胀。
- `sdd.requirements_mode`（可选，默认 `"auto"`）：
  - `"auto"`：未配置 `requirements_index` 时，脚本仅输出温和提示，由 AI 向用户展示选项并由用户自行判断（补需求草稿 / 直接澄清进 spec / 补充外部 PRD 链接）；
  - `"index"`：强制要求配置 `sdd.requirements_index`，缺失时警告；
  - `"interactive"`：项目显式声明无独立 PRD，通过对话澄清沉淀至 spec，关闭未配索引提示。

## 按受影响范围分层门禁（自 0.2.0 引入）

`gates.scoped_checks`（可选列表）：为不同路径配置 `worktree_cmd`（合入前快检）与 `integration_cmd`（集成分支/CI 全量兜底），避免纯前端改动触发后端冷编译，详见 `references/workspace-git.md`。

## 需求引用检查（F3）

`sdd.require_requirement_ref`（默认 `true`）：每份 `spec.md` 必须有非空的「需求章节引用」章节。只检查引用是否存在，不要求需求编号体系，也不判断引用的章节是否真实存在。设为 `false` 可关闭。

## 需求依据状态检查（F3）

`sdd.require_confirmed_requirement`（默认 `true`）：对 spec「需求章节引用」里出现的链接或路径做检查。

| 引用类型 | 处理 |
| --- | --- |
| 本仓库文档，状态在 `sdd.confirmed_status`（默认「现行」）内 | 通过 |
| 本仓库文档，状态是草稿等其他值 | 警告：需求确认前不得作为依据 |
| 本仓库文档，没有「状态」元信息 | 提示 |
| 本仓库文档，文件不存在 | 警告 |
| 外部 URL | 提示人工确认，脚本不访问网络 |

状态取自文档开头 15 行内的元信息表（`| 状态 | 值 |`）。设为 `false` 可关闭。

## 接入阶段（adoption）

`adoption.mode` 取 `A`（从零）、`B`（中途）、`C`（仅文档），详见 `adoption-modes.md`。脚本据此调整：

| mode | 追溯与变更检查 | 任务与分支检查 | 文档结构检查 |
| --- | --- | --- | --- |
| A | 全部特性 | 是 | 是 |
| B | 只检查 `adoption.adopted_features` 内的特性 | 是 | 是 |
| C | 跳过 | 跳过 | 是 |

未配置 `adoption` 时按 `A` 处理。

## 追溯与 git 配置

- `trace.ac_pattern`：验收标准编号的正则，默认 `AC-\d+`。
- `git.integration_branch`：**必填**，不同项目分支名不同。缺失时 `check_worktree.py` 报错并提示，不猜测。
- `git.merge_strategy`、`git.task_branch_prefix`：仅用于提示与分支识别。

## Clarify 与 Plan 检查开关（F16、F17）

- `sdd.require_clarified`（默认 `true`）：spec「需要确认」表中状态为「待确认」的条目会触发警告；状态「豁免」必须在该行写明原因与批准人。
- `sdd.require_plan_redline_statement`（默认 `true`）：plan 必须有「约束声明」章节，逐条列适用红线，或写「已核对，无适用红线」；并检查「目标与范围」引用的 `AC-n` 是否存在于 spec。

## 规模预算与过期检查（F18）

`budget` 与 `stale` 两段控制 `check_stale.py`：

| 配置 | 默认 | 含义 |
| --- | --- | --- |
| `budget.max_docs_per_feature` | 8 | 每个特性目录的文档数上限 |
| `budget.max_required_reading_chars` | 30000 | AI 必读集合字符数上限（入口 + 宪法目录 + `required_reading`） |
| `budget.max_docs_total`、`budget.max_total_chars` | 0（不检查） | 文档总数、总字符数上限 |
| `stale.unchanged_days` | 180 | 超过多少天未修改且无人引用，才作为弱线索；0 关闭 |

默认预算是保守起点，**没有项目依据，应按项目实际调整**；设为 `0` 即不检查。

**AI 必读集合**的构成：`entry_files` + `gates.rules_source` + `sdd.requirements_index` + `docs.constitution_dir` + `docs.sdd_dir`（七步流程与阶段文档路由写在这里，每步必读；其下 `templates/` 不计入）+ `budget.required_reading`。缺少 `constitution_dir`、`sdd_dir` 配置时，对应目录不计入，预算会偏小。预算超出是提示，不是错误，是否清理由用户决定。

## 版本与兼容（skill_version）

配置顶部的 `skill_version` 记录项目按哪一版 skill 对齐，脚本据此比较兼容性并提示。旧的 `version: 1` 是占位字段，没有脚本使用。升级流程、迁移动作与各级别含义见 `upgrade.md`；`check_migration.py` 列出配置与文档相对当前 skill 的缺口。

## 多人协作（collab）

| 配置 | 默认 | 含义 |
| --- | --- | --- |
| `collab.spec_owner_only` | `true` | 约定：spec 只由特性负责人修改（脚本不强制，靠评审与分支保护） |
| `collab.require_owner` | `true` | spec 元信息「负责人」必须非空，否则 `check_docs.py` 警告 |
| `collab.check_commit_message` | `false` | `check_worktree.py` 检查分支上的提交说明是否含任务编号（格式 `<任务编号> <AC编号>: <原因>` 或 `docs(<特性>): <原因>`），只提示 |

另外无需配置、始终生效：文档与入口文件含合并冲突标记（`<<<<<<<`、`>>>>>>>`）时 `check_docs.py` 报错。文档**不设手工版本号**，元信息为「状态、更新日期、负责人」，见 `collaboration.md`。

## 内置 Rigour 规则（gates.require_builtin_rules）

默认 `true`：规则源必须逐字包含 skill 的内置规则（`assets/builtin-rules.yml`），缺失或措辞不一致 `check_rigour_sync.py` 报错。B 层规则依赖 `docs.roots` 与 `docs.doc_standard_file`，缺配置时警告且不比对（不猜路径）。设为 `false` 可关闭（不建议）。细则见 `rigour-gates.md`。

