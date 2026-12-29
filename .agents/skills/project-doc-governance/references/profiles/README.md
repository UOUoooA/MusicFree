# 项目类型 profile

profile 只写「该类型相对通用核心的差异」，不重复通用规则。通用核心见 `sdd-levels.md`、`doc-architecture.md`。

| profile | 适用 | 文件 |
| --- | --- | --- |
| backend-service | Java/Go/Python/Node 等服务端 | `backend-service.md` |
| web-frontend | Vue/React/Angular 等 Web 前端 | `web-frontend.md` |
| mobile-app | uni-app/RN/Flutter/原生 App | `mobile-app.md` |

## 识别项目类型（建立与梳理的第一步）

按仓库特征判断，识别不准时问用户，不要猜：

| 特征文件 | 倾向 |
| --- | --- |
| `pom.xml` `build.gradle` `go.mod` `pyproject.toml` `requirements.txt` | backend-service |
| `package.json` 含 `vue` `react` `next` `vite` `angular` | web-frontend |
| `manifest.json`(uni-app) `pubspec.yaml` `app.json`(RN/Expo) `ios/` `android/` | mobile-app |
| 以上多种并存，或有 `packages/` `apps/` `modules/` | 多 profile 组合，每个子项目各取一种 |

## 一个 profile 包含什么

1. 推荐文档目录。
2. plan 必备章节（写入配置 `sdd.plan_required_sections`）。
3. 验收标准的写法要点。
4. 规则示例（可写进规则源文件并登记到门禁）。
5. 典型遗漏。
