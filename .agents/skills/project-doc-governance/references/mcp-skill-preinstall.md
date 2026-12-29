# MCP 与 skill 预装

清单以 `.agents/doc-governance.yml` 的 `preinstall` 段为准。

## MCP（F9）

| 检查 | 说明 | 能否自动 |
| --- | --- | --- |
| 配置文件存在且可解析 | 默认 `.mcp.json` | 能 |
| 必装 MCP 都在配置里 | `required_mcp` | 能 |
| 没有被禁止的 MCP | `forbidden_mcp_patterns` | 能 |
| 必备命令已安装且版本满足 | `required_tools`，精确版本需完全一致，范围 `>=0.0.0` 只查已安装 | 能 |
| 环境变量已设置 | `env_vars`，带 `${VAR:-默认}` 的可缺省，只提示 | 能 |
| 外部应用内设置（如某工具的只读开关） | 读不到 | 否，输出「需人工确认」 |

注意：
- 变量展开语法（`${VAR}`、`${VAR:-默认值}`）仅已知部分客户端支持，换客户端须先验证。
- 官方工具生成的 MCP 与 hooks（如 `rigour setup --team`）不手写进配置文件。

## skill（F10）

1. `skills_dir` 下每个目录必须有 `SKILL.md`，frontmatter 含 `name` 与 `description`，且 `name` 与目录名一致。
2. `required_skills` 中的 skill 目录必须存在。
3. 新增 skill 自查：
   - description 写明做什么、何时触发。
   - 正文不复制项目规则，只引用。
   - 项目差异放配置，不硬编码路径。
   - 脚本只读，不自动改门禁配置。
4. `SKILL.md` 控制在 100 行内；规范细节放 `references/`。
