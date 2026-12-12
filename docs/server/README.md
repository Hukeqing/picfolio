# Server Documentation

本文档是 `server` 目录的唯一项目文档入口，内容以当前源码为准。

前后端共享的实体、权限和 API 基础约定请先阅读 [Common Project Knowledge](../common/README.md)。

## 文档索引

- [Architecture](./architecture.md)：服务边界、模块职责、请求链路和服务端业务规则。
- [API Reference](./api.md)：当前已注册的 HTTP 接口、权限、请求和响应约定。
- [角色权限表](./permissions.md)：各角色可用的接口、页面入口和资源归属限制。
- [Data Model](./data-model.md)：SQLite 表结构、索引、迁移和差分组模型。
- [Subscriptions And Intake](./subscriptions.md)：两个固定 Job、首次回溯、逐媒体审核、数据库属性映射与恢复。
- [Operations](./operations.md)：配置、启动、存储、日志和静态资源。
- [Development](./development.md)：代码组织、验证命令、HTTP 示例和修改规范。

- [Internal Events](./events.md)：持久化事件、异步 Hook、重试与执行证据。
- [Telegram Channels](./channels.md)：渠道、频道、推送订阅、管理员命令和故障恢复。

## 服务概览

Item、Tag、ItemTag、差分组、角色和前后端 API 基础约定统一维护在 [Common Project Knowledge](../common/README.md)，本目录不重复定义这些公共概念。

`server` 是基于 Rust、Actix Web 和 SQLite 的媒体素材服务，负责：

- 用户登录、Cookie 会话和角色权限。
- 图片、视频等媒体文件入库及查询。
- 差分图片分组、首图切换和分组生命周期管理。
- Tag 本身的创建、修改、软删除和树形查询。
- 图片与 Tag 关系的查询及批量最终列表同步。
- Eagle 导入、不支持类型文件重导、外部 Intake、周期快照与手动缩略图重刷 Job。
- 管理员手动保存 Pixiv `PHPSESSID`，供后续外部内容抓取使用；不再运行浏览器扩展和配对服务。
- Pixiv 画师订阅、按来源链接异步暂存与人工确认时同步本地入库。
- 媒体预览、下载和快照生成。

## 约定

- API 前缀为 `/api`。
- 会话 Cookie 名为 `session-id`，服务端将有效 token 的哈希保存在 SQLite 中。
- 修改接口必须在 handler 层做角色校验，并在 service 层做数据完整性校验。
- 根目录 `AGENTS.md` 是前后端统一 Agent 入口和规范摘要；详细内容分别以 `docs/common`、本目录和 `docs/web` 为准。
