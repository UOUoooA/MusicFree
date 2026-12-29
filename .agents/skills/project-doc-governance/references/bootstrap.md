# 建立流程（B：从零建立 SDD 与门禁文档结构）

产出方式：**先列出将创建的文件清单，用户确认后再写入**。已存在的文件不覆盖，只提示差异。

## 步骤

1. **识别项目类型**：按 `profiles/README.md` 的特征判断；不确定就问用户。多类型并存时，每个子项目各取一种。
2. **确认关键选择**（一次问完，不要逐条追问）：
   - 是否使用 SDD（spec/plan/tasks）；
   - 是否使用 Rigour 门禁；
   - 是否需要 MCP 预装清单；
   - 文档语言；
   - 元信息必填字段（给出选项与影响，不替用户决定）。
3. **生成配置**：以 `assets/doc-governance.example.yml` 为底，填入 profile 的推荐目录与 `sdd.plan_required_sections`；元信息字段取用户在步骤 2 的选择，ADR 用 `meta_header_overrides` 单独指定；把入口文件写入 `entry_files`。写到 `.agents/doc-governance.yml`。
4. **生成入口与治理文档**，内容从 `assets/` 模板展开，并处理占位符（见下节）。**红线按 `redlines.md` 书写**：先向用户确认红线内容，不预设项目红线，也不留空表。**plan 模板要按 profile 追加章节**：把 profile 的 plan 必备章节逐个作为二级标题追加到 `docs/sdd/templates/plan.md`，同时与步骤 3 写入配置的关键词保持一致。
5. **Rigour 门禁分两步**（若使用）：
   - 先写规则源文件中的规则行（`AGENTS.md`）：**必须先逐字写入 skill 的内置规则**（`assets/builtin-rules.yml`，起步模板已含；B 层按 `docs.roots`、`docs.doc_standard_file` 展开路径，**配置缺失就先补配置，不猜**），再写项目自己的规则；
   - 然后**提示用户运行 `rigour rules` 读取规则源并生成 `rigour.yml` 的 `rules:`**。规则 id 由 Rigour 生成，**不手写哈希**。生成前 `check_rigour_sync.py` 只会提示「尚未登记」，不报错。
6. **生成预装清单**（若需要）：MCP 配置、必装工具、环境变量、人工确认项。
7. **需求来源**：按 `requirements.md` 处理。有依据则建索引；**没有 PRD 则整理需求草稿，用户逐节确认后才登记为依据**。需求未确认，不进入步骤 8。
8. **架构设计**：按 `architecture.md` 生成架构文档草稿；有多个合理方案时对比并由用户拍板，选定后写 ADR。
9. **特性拆解**：按 `spec-breakdown.md` 从已确认需求拆出特性清单，用户确认后，**逐个**写 spec，先写优先级最高的。
   - spec 写完先走 **Clarify**（`clarify.md`）清零未决问题，再进入 plan。
10. **自检**：运行 `check_split.py`、`check_docs.py`、`check_rigour_sync.py`，把结果解读给用户。预期：除「用户尚未填写的占位符」「门禁尚未登记」「尚未确认的需求」几类提示外，应无告警。

> 步骤 7～9 每一步都需要用户确认，不要一次生成全部。用户只想先建治理文档时，可在步骤 6 后停止，并说明上游尚未建立。

## 占位符处理规则

模板里的 `{{...}}` 分三类。**占位符名以模板文件为准**，流程文档不再另列清单：生成前先扫描将展开的模板，列出全部 `{{...}}`，再逐个归类处理。

| 类 | 判断 | 处理 |
| --- | --- | --- |
| 可自动填 | 能从上下文直接得到（项目名、日期） | 直接填 |
| 必须用户提供 | 涉及项目事实（红线、技术栈、版本、模块、必填字段） | 在清单中单列并向用户提问；用户当场没有答案，就写成 `需要确认`，不得编造 |
| 可留空 | 非必需信息（如负责人） | 用户未指定就留空单元格，不留 `{{}}` |

写入后 `check_docs.py` 会对仍残留 `{{...}}` 的文档与入口文件报警；`templates/` 目录下的模板除外。

## 将创建的文件（按需裁剪）

| 文件 | 来源模板 | 用途 |
| --- | --- | --- |
| `AGENTS.md` | `assets/starter/AGENTS.template.md` | 智能体与开发者唯一入口，只放红线摘要与文档地图 |
| `docs/constitution/01-工程红线.md` | `assets/starter/constitution-redlines.template.md` | 红线完整定义（写法见 `redlines.md`） |
| `docs/constitution/02-技术基线.md` | `assets/starter/constitution-baseline.template.md` | 技术栈与版本基线 |
| `docs/constitution/03-文档规范.md` | `assets/starter/constitution-docs.template.md` | 文档目录、命名、元信息 |
| `docs/sdd/workflow.md` | `assets/starter/sdd-workflow.template.md` | SDD 七步工作流与阶段文档路由 |
| `docs/sdd/templates/` | `assets/spec.template.md` 等 | spec/plan/tasks/ADR 模板 |
| `docs/adr/README.md` | 内置一句话说明 | ADR 索引 |
| `docs/standards/需求与原型唯一依据索引.md` | `assets/requirements-index.template.md` | 需求依据索引（步骤 7） |
| 需求文档草稿 | `assets/prd.template.md` | 仅在没有 PRD 时生成，确认前不作为依据 |
| `<模块>/docs/architecture/*.md` | `assets/architecture.template.md` | 架构设计（步骤 8） |
| `<模块>/docs/specs/特性清单.md` | `assets/feature-breakdown.template.md` | 特性拆解（步骤 9） |
| `.agents/doc-governance.yml` | 步骤 3 | skill 配置 |
| 门禁配置、`.mcp.json` | `assets/starter/` | 按需；门禁配置由工具生成 |

## 约束

- 不覆盖已有文件；已存在则对比并提示。
- 占位符不得编造，缺信息写「需要确认」。
- 不自动提交。
