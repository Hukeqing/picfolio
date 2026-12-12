# Web Frontend Documentation

本目录是 `web` 前端项目的文档入口。先读 [SPEC 总规范](./spec.md)，再按任务进入对应专题文档。

本轮功能和废弃方案见 [Session Decisions](../common/session-decisions.md)；订阅审核的当前请求与状态见 [API And State](./api-and-state.md#6-pixiv-登录态与-intake)。

## 文档索引

- [SPEC 总规范](./spec.md)：项目边界、事实来源、核心约束和变更流程。
- [Architecture](./architecture.md)：应用入口、路由、页面编排、状态边界和目录职责。
- [API And State](./api-and-state.md)：请求封装、会话、Tag 接口、缓存和刷新策略。
- [Interactions](./interactions.md)：图片列表、多选、右键菜单、差分组、筛选和弹窗行为。
- [Visual Language](./design-system.md)：基础控件的设计令牌、状态层级和组件视觉规范。
- [Development](./development.md)：本地开发、构建验证、改动步骤和排障清单。

## 按任务阅读

| 任务 | 首选文档 |
| --- | --- |
| 修改图片列表或选择逻辑 | [Interactions](./interactions.md) + [Architecture](./architecture.md) |
| 修改 Tag 或请求 | [API And State](./api-and-state.md) |
| 修改设置页任务分类或卡片密度 | [Settings Tasks](./interactions.md#8-settings-tasks) + [Background Task Cards](./design-system.md#background-task-cards) + [Job Categories](./api-and-state.md#8-job-categories) |
| 拆分组件或 hook | [Architecture](./architecture.md) |
| 提交前验证或排查白屏 | [Development](./development.md) |

文档以当前源码和 `activity-api/` 为事实来源；服务端 API 的完整定义以服务端维护的 API 文档为准。`web/Agents.md` 已废弃。
