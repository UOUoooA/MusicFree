# profile：backend-service（Java / Rust / Go / Node 等服务端）

## 推荐文档目录（每个服务仓或模块）

```
<模块>/docs/
├── specs/<特性>/        spec.md plan.md cases.md tasks.md
├── architecture/        设计，不含需求
├── standards/           命名、分层、实体规则、requirements-index.md
├── reference/           字典、路由索引、实体关系、权限说明
├── integration/         外部系统契约，只留现行版本
└── contract/            OpenAPI 契约规范、错误码、对账脚本
```

## plan 必备章节

`架构`、`数据模型`、`接口`、`权限`、`事务`、`失败处理`、`幂等`

## 与前端分离双仓协同（一源独立 Spec + 契约锚点）

- **上游同源**：后端仓与前端仓的 `requirements-index.md` 指向同一份需求规格说明书（SRS/PRD）的对应章节。
- **独立 Spec**：后端仓 `spec.md` 只描述本服务边界内的领域规则、数据一致性、权限隔离、幂等/并发与异常错误码，不与前端页面交互耦合。
- **横向契约锚点**：Plan 阶段优先产出/更新 **OpenAPI 3.0 契约**（或统一 DTO/错误码定义），作为前端生成 TS 类型与 Mock 并行开发的唯一横向依据；接口变动时先更新契约再通知前端传导。

## 验收标准写法

- 接口：路径、方法、入参约束、成功与失败返回、权限要求，各自可验证。
- 数据：约束、索引、迁移是否可回滚（双驱动或 Flyway/Liquibase 不可改历史脚本）。
- 非功能：给出可测量指标（耗时、并发、数据量），不写「性能良好」。

## 规则示例与 Rigour 调优（以 Java Spring Boot / Rust 为例）

- **通用后端红线**：接口契约来自代码注解或 OpenAPI 文件，不手写冗长字段表；严禁在 Controller/Route 层直写 SQL 或注入 Mapper/Repository；严禁 `SELECT *`。
- **Java 专属红线示例**：
  - 禁止 Controller 直接返回或接收数据库 `Entity`/`DO`（必须经 `VO`/`DTO` 转换防字段泄漏）；
  - 禁止 `System.out.println`、`e.printStackTrace()`、`@SuppressWarnings("all")`；
  - 禁止修改已上线的 Flyway/Liquibase 历史迁移脚本。
- **Java Rigour 阈值调优**：对 `**/entity/**`、`**/dto/**`、`**/vo/**`、`**/generated/**` 放宽行数与方法数限制避免 POJO 误报，把严格复杂度与分层规则集中在 `controller/`、`service/`、`manager/`。
- **构建加速**：Java 多模块仓在 worktree 内用 `mvn test -pl <module> -am -Dtest=*AffectedTest` 定向快检；Rust 配置共享 `CARGO_TARGET_DIR`。

## 典型遗漏

迁移脚本无回滚、错误码未登记、定时任务未写幂等、权限点未列出、未向前端同步 OpenAPI 契约变化。

## 上游差异（需求 / 架构 / 拆解）

- **需求依据**：SRS/PRD、接口清单、对接方文档。外部系统契约放 `integration/`，只留现行版本。
- **架构必备追加**：数据归属与表划分、事务边界、对外接口清单、定时任务与异步、缓存与幂等、权限模型。
- **拆解提示**：共用底座（权限、字典、文件、流程引擎）单独成特性并排在前面；每个特性验收标准覆盖接口、数据、权限三类。
