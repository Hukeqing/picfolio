# Design Plans

本目录用于归档项目设计计划和重构方案，不代表当前代码已经实现。

历史 Browser Bridge、插件右键导入方案已在 Pixiv 手动 Cookie 方案中停用；这些计划保留作设计记录，不代表当前 API。当前行为请以 `docs/server/`、`docs/web/`、`activity-api/` 和源码为准。

## 当前方案与历史索引

| 记录 | 状态与替代入口 |
| --- | --- |
| [相似图片发现与集合整理](./2026-12-22-similar-images.md) | 首版已实施（0033、0034）。视觉重复与作品差分的集合整理、单图检索及增量分析。 |
| [Following Feed And Unified Crawler](./2026-10-31-following-feed-crawler.md) | 已实施（0022）：移除订阅两表，使用已连接账号的关注动态；发现与下载合为唯一全局爬虫 Job，保留候选审核与同步入库。已完成身份、前两页、重复页和受限详情的只读验证；完整历史/任意分页重排仍有边界。 |
| [Web Following Feed Collection](./2026-10-31-web-following-feed-crawler.md) | 已实施：收集入口、移除来源订阅、连接同步设置和唯一爬虫卡片。 |
| [Internal Event System](./2026-10-25-internal-event-system.md) | 设计草稿，未实施：内部异步事件、Hook 广播、失败隔离和有界队列；是否允许事件丢失及交付模式待确认。 |
| [Channel Distribution](./2026-10-25-channel-distribution.md) | 设计草稿，未实施：多平台接入账号与子频道、Tag 规则分发、模板、事务事件及对话配置；默认发送与重复策略等待确认。 |
| [Web Channel Distribution](./2026-10-25-web-channel-distribution.md) | 设计草稿，未实施：频道入口、账号/目的地/规则配置、模板预览及投递记录；依赖后端契约和产品选项确认。 |
| [Subscription System](./2026-10-25-subscription-system.md) | 历史实现，已由0022关注动态和全局爬虫替代，旧订阅表/API已删除。 |
| [Web Subscription System](./2026-10-25-web-subscription-system.md) | 历史实现，来源订阅管理已由Web收集和凭据动态设置替代。 |

| [Event Hook Dispatch Extension](./2026-11-03-event-hook-dispatch-extension.md) | 已实施：现有事件表内保存发送进度/结果/幂等键，补充显式触发及Continue/Defer/Suspend；不新增执行日志表或渠道Job。 |
| [Persistent Internal Events](./2026-11-02-persistent-internal-events.md) | 已实施：事件同业务事务持久化，各自触发时间与有限重试，唯一 dispatch_events Job 批量调度，执行时重查；替代第一阶段内存队列。 |
| [Internal Event System](./2026-10-25-internal-event-system.md) | 第一阶段已实施：每次修改独立事件、固定延迟且不合并/重新计时、执行时重查、统一有界入口和固定线程池；按最新状态处理；内存队列已由持久化单Job方案替代。 |
| [Channel Distribution](./2026-10-25-channel-distribution.md) | Telegram第一版已实施：新增渠道/频道/推送订阅三张配置表；一个频道多订阅、每条订阅单目标，发送与日志复用事件表。 |
| [Web Channel Distribution](./2026-10-25-web-channel-distribution.md) | 已实施：“渠道”入口、Bot/频道与独立推送订阅配置，直接展示事件执行记录；不新增投递/绑定页面。 |
| [QQ Channel Research](./2026-11-02-qq-channel-research.md) | 调研完成，未实施：核对腾讯当前SDK与AstrBot官方适配；后续优先验证QQ官方协议，OneBot为独立可选适配器。 |
| [Subscription System](./2026-10-25-subscription-system.md) | 已实施：统一订阅表、Connector、分平台调度、通用 API 和旧数据迁移；当前真实平台仅 Pixiv。 |
| [Web Subscription System](./2026-10-25-web-subscription-system.md) | 已实施：通用平台/主体身份、能力驱动创建、分页筛选和统一来源展示。 |
| [Tag Aliases](./2026-10-18-tag-aliases.md) | 已实现标签多别名、原子编辑与精确匹配；不增加依赖，替代独立平台映射表。 |
| [Web Tag Aliases](./2026-10-18-web-tag-aliases.md) | 已实现别名编辑、标签搜索与订阅审核匹配/原子追加别名。 |
| [Chinese Text to Image Search](./2026-10-18-semantic-image-search.md) | 待实施的服务端语义检索、索引、模型与资源验收方案。 |
| [Web Chinese Text to Image Search](./2026-10-18-web-semantic-image-search.md) | 待实施的描述搜索入口、结果展示、筛选和路由方案。 |
| [Pixiv Artist Watch](./2026-10-02-pixiv-artist-watch.md) | 已提交当前实现；历史正文含被后续决定替换的时间筛选/立即唤醒方案。当前完整链路见 [Subscriptions And Intake](../server/subscriptions.md)。 |
| [Web Pixiv Artist Watch](./2026-10-02-web-pixiv-artist-watch.md) | 当前订阅与审核页面已实现；最新字段和布局见 [API And State](../web/api-and-state.md)、[Interactions](../web/interactions.md)。 |
| [External Content Intake](./2026-08-09-external-content-intake.md) | 长期渠道规划；其中插件认证和时间范围首扫已过时；Telegram分发现见渠道方案。 |
| [Browser Bridge](./2026-08-22-browser-bridge.md) | 停用归档；不再实现配对、状态同步、右键导入或扩展发布。 |
| [Intake Fetch Worker](./2026-09-04-intake-fetch-worker.md) | 保留固定 Job 思路；单媒体行、插件自动入库、入队立即唤醒已由按链接审核模型替代。 |

跨阶段最终决定集中见 [Session Decisions](../common/session-decisions.md)。以下 Front Matter 状态记录各方案的设计/验收进度；历史记录不因字段仍为 `draft` 或 `in_progress` 就自动成为当前待办。

文件统一使用以下格式：

```text
yyyy-mm-dd-xxxx.md
```

每个方案文件必须以 YAML Front Matter 开头，使用以下字段标记方案状态：

```yaml
---
name: Example Plan
status: draft
completeness: incomplete
completed: false
created: 2026-08-04
updated: 2026-08-04
---
```

字段约定：

- `name`：任务或方案名称。
- `status`：`draft`、`in_progress`、`completed` 或 `blocked`。
- `completeness`：`incomplete` 或 `complete`，表示设计内容是否完整。
- `completed`：布尔值，表示方案对应的实施工作是否完成。
- `created`：方案创建日期。
- `updated`：最近一次更新日期。

其中日期表示方案创建日期，`xxxx` 使用简短英文名称。实施完成后，应同步更新 `docs/common/`、`docs/server/` 或 `docs/web/` 中对应的当前实现文档。

前后端方案需要分开维护：

- 服务端任务系统设计放在服务端方案文件中，只描述 JobService、Worker、数据库和后端 API 实现。
- Web 端 API 适配放在名称带有 `web-` 的方案文件中，只描述请求、状态、组件和前端验证。
- Web 方案可以引用服务端方案的接口契约，但不要把服务端实现细节复制到 Web 方案中。
- 方案状态独立维护；后端完成接口实现不代表 Web 迁移已经完成。
