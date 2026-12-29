# Rigour 门禁起步说明（不是配置文件）

1. 先在 `AGENTS.md` 写规则：**先逐字写入 skill 的内置规则**（`assets/builtin-rules.yml`，B 层按项目配置展开路径），再写项目自己的规则，用英文命令句，点名具体路径与标识符。
2. 运行 `rigour rules` 读取规则源并生成条目 id，把结果写入 `rigour.yml` 的 `rules:`。**不要手写哈希 id。**
3. 运行 `check_rigour_sync.py`，确认规则源与门禁配置一致。
4. 无法机械匹配的规则（过程性要求），改用 CI 或 git hook，不要指望 Rigour 硬拦。
5. `check_rigour_sync.py` 会逐条核对内置规则是否在规则源里、措辞是否一字不差；缺失报错。若 `rigour.yml` 的 `ignore` 覆盖了文档根，针对文档目录的内置规则（G-01、G-02、G-05）不会被 Rigour 检查，脚本会警告，是否调整由项目决定。
