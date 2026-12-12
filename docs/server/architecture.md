# Server Architecture

## 技术栈

- Rust Edition 2024
- Actix Web 4
- Actix Files
- SQLite + rusqlite + r2d2
- serde / serde_json
- image、jpeg-decoder、fast_image_resize、psd
- flexi_logger

## 目录职责

```text
server/
  build.rs                         构建版本注入
  src/main.rs                      配置加载、服务初始化、路由注册
  src/db.rs                        SQLite 建表、索引和迁移
  src/common/                      配置、响应、权限、文件类型等通用能力
  src/handlers/                    HTTP 参数解析、鉴权和响应组装
  src/service/                     业务规则和数据库访问
  src/import/                      Eagle 导入实现
  src/crawler/                     外部平台 Connector 与无状态抓取解析
  src/service/job_service.rs       持久化 Job 模型和生命周期 API
  src/worker/job_worker.rs         Worker 运行时和 Job 执行协议
  src/worker/handlers/             Eagle、重导、缩略图和统一爬虫 JobHandler 实现
  src/log/                         日志初始化
```

## 请求链路

```text
HTTP Request
  -> Actix route
  -> AuthedUser 校验持久化 session-id
  -> handler: 参数校验 + 角色校验
  -> service: 业务规则 + 数据库事务
  -> Success / KError
```

未匹配的 `/api` 路径由 API 专用 404 handler 返回 `API route not found`，不会进入前端静态文件兜底。非 API 路径由 `public` 静态资源服务和 SPA fallback 处理。

## 会话认证

登录 Cookie 的 `session-id` 是随机 token，服务端仅在 `users.session_tokens` JSON 列保存其 SHA-256 hash、创建时间和过期时间。`AuthedUser` 每次请求通过 `UserService` 查询并校验该持久化列表，因此服务重启不会让有效登录失效；同一用户可拥有多个有效 token。密码修改和角色修改会清空该用户全部 token。运行时不使用内存 SessionCache 作为认证事实来源。

## 外部爬虫边界

`crawler/` 只负责外部平台的请求契约、响应解析和下载地址安全校验，不访问 SQLite、媒体正式目录、Item、Tag 或 Job。统一的 `HttpTransport` 使 Connector 不依赖具体 HTTP 库；Intake 层负责凭据、暂存文件、幂等、审核与 Job 调度。当前 Pixiv Connector 支持关注动态和登录账号验证、单/多图作品元数据与原图下载请求构造，原图地址仅允许 `https://i.pximg.net/`。`PixivHttpTransport` 使用 Rustls HTTPS，禁用重定向，并且仅在 `www.pixiv.net` 请求上附加内存中的会话 Cookie；不会把 Cookie 记录日志或发送给 `i.pximg.net`。

`ExternalCredentialService` 统一管理 external_credentials 中的平台凭据，每条为加密 KV 集合；新 v3 密文绑定 ID/owner/provider，平台代码固定解释其用途，没有凭据类型列或前端类型选择。响应只含元数据和字段名，字段值不回显。服务支持版本化部分字段更新与显式移除，不要求提交未改动的隐藏值。`/api/credentials/providers` 返回需要配置凭据的平台说明和建议字段。

通过通用凭据接口更新 PHPSESSID 时，集合中其他字段会保留。Pixiv Connector 将全部字段组合成 Cookie 头，并仅发给 www.pixiv.net，媒体域不带 Cookie。动态发现和下载使用明确凭据ID，删除默认不自动换账号；通用管理仅 ADMIN 且 owner 隔离。

管理员从浏览器存储面板复制所需字段；保存只校验格式，不在线验证。0020/0021 保留旧密文和时间、标注旧格式，运行时将 PHPSESSID 视为单字段集合；v2 旧类型只用于恢复旧 AAD，不再作为业务配置。密钥不变，更新秘密后写 v3。Job 和日志不得包含凭据。浏览器扩展、设备配对和右键导入保持停用。

`CrawlerService` 管理 external_credentials 同步状态及全局两阶段调度，`IntakeProcessor` 只做解析/逐媒体暂存，`CrawlerJobHandler` 为唯一爬虫执行入口。网络在事务外；发现/下载提交复核租约，候选也复核 state_version。需要登录的 Pixiv 路径还复核凭据版本。旧订阅服务/头像/扫描/下载Handler已移除；历史迁移 DTO 冻结在 db_migrations 中，不依赖运行时旧业务。完整链路见 [Following Feed And Intake](./subscriptions.md)。人工审核、原子 Item/Tag/差分入库、hash规则和暂存恢复保持原有语义。

## 共享概念

后台 Job 采用 Trigger、JobService、Repository、Worker 和 JobHandler 分层。`jobs.payload` 和 `jobs.checkpoint` 在 SQLite 中保持 JSON，以承载不同 kind；具体 Handler 会在执行边界反序列化为对应的 Rust payload/checkpoint struct，内部不得手动读取 JSON 字段。耗时任务每次领取受 item 数和运行时长双重限制，至多处理有效配置的 `batch_size` 个 item，并在有效配置的 `max_batch_seconds` 到期前的 item 边界让出；每批将 checkpoint 和进度写入 SQLite，服务重启后从 checkpoint 继续。`JobStep::Continue` 表示批次完成后立即重新领取，`JobStep::Reschedule` 表示写入未来的 `scheduled_at` 后等待。空闲 worker 根据最近计划时间和 lease 到期时间动态等待，最短 30 秒、最长一小时，不做高频空轮询；本进程创建、重试、续跑、恢复或请求取消 Job 后会立即唤醒等待中的 worker，动态等待只作为兜底。Job 的状态写入必须匹配当前 worker lease；过期 worker 无法覆盖已被其他 worker 重新领取的 Job。到期的 `retrying` Job 可被重新领取，`cancel_requested` Job 在批次内协作停止并收敛为 `cancelled`。HTTP、定时器和外部消息渠道只负责触发 Job。运行时不再注入旧的内存 `TaskManager`。

批次配置独立保存在每条 `jobs.execution_config`，Worker 每次领取时读取，设置页可编辑；全局 Worker 数量仍在启动配置中。周期缺失缩略图只有一个 Job，按 ID 顺序扫描。管理员创建的 `refresh_thumbnails` 是一次性强制重建任务，创建时固化目标上界，失败项保存在 checkpoint 用于重试。

角色、Item、Tag、ItemTag、差分组和图片 Tag 批量修改语义统一查看 [Common Project Knowledge](../common/README.md)。本文件只描述这些概念在服务端的模块边界和事务实现。

JobService 按任务 kind 统一判定后台周期任务的 `category=background` 和一次性任务的 `one_off`，同一个判定也约束取消/删除权限，以及仅周期任务可用的暂停/恢复。JobService 用独立 paused 标记持久控制后续领取，不改变执行状态或 worker lease；暂停期间当前批次可安全保存进度，恢复时按原 checkpoint 继续。分类在 API 层派生，不新增表或字段；列表按分类独立筛选和分页，避免手动历史遮蔽长期任务。前端只消费类别决定展示方式，不改变 Worker 调度或持久化的批次诊断信息。

## Tag 关系边界

Tag 本身和图片 Tag 关系是两类资源：

- Tag 本身：`/api/tag/*`，支持创建、列表、完整定义编辑、批量移动和软删除。
- 图片 Tag 关系：`/api/item/tags/batch/list` 查询，`/api/item/tags/batch` 修改。
- 旧的单图片绑定和解绑路由不再注册。

批量修改使用“最终公共 Tag 列表”语义：

```text
删除集合 = 当前所有目标图片共有的 Tag - final_tag_ids
添加集合 = final_tag_ids - 当前所有目标图片共有的 Tag
```

只存在于部分图片的旧 Tag 不会因为批量操作被删除。目标图片属于差分组时，相关变更会同步到该差分组所有图片。单个图片也可以放在 `item_ids` 中调用该接口。

## 差分组规则

差分组使用 `items.diff_cover_id` 表示星型关系：

- `NULL`：普通图片。
- `diff_cover_id = id`：差分组首图。
- `diff_cover_id != id`：差分组成员，字段指向首图。

列表接口只返回普通图片和差分组首图。详情接口会返回当前图片所在差分组的 `diff_items`。删除成员、删除首图、移出成员和切换首图时，service 会维护分组合法性；分组不足两张图片时自动解散。

Item 的普通删除是回收站软删除：事务先维护仍活跃项目的差分组，再标记 `deleted_at` 和 `deleted_by`，保留媒体文件、图片 Tag 和 Intake 关联。恢复会清除该标记，但不会重建旧差分组。永久删除只能针对回收站项目执行，并在同一事务中删除图片 Tag、清空 Intake 引用和删除 Item 记录，随后清理其文件。内容 hash 仍全局唯一；普通重复上传可恢复原 Item，人工审核的 Intake 入库命中回收站 hash 则返回冲突，不自动恢复。

订阅字段、领取顺序、小时批次与人工审核链路统一见 [Subscriptions And Intake](./subscriptions.md)。动态发现扫描使用 Pixiv。手动提交的 X 帖子解析与下载使用同一 Intake 队列。

## 事务原则

涉及多个 item、差分组同步或批量 Tag 修改的操作必须在 service 层使用 SQLite transaction，避免只完成部分写入。handler 不直接操作数据库。

## Tag 别名与匹配

TagService 统一维护名称、父级和多个别名。所有定义写入使用 IMMEDIATE 事务完成主名称唯一性、名称与别名互斥及父级校验和写入；完整编辑用 expected 定义快照拒绝覆盖其他窗口修改，审核关联用原子追加别名。树缓存填充及修改通过同一读写锁协调，写事务成功后失效，防止并发查询重新发布旧快照。名称/别名精确匹配使用活动标签树内存快照，返回全部去重的命中标签或未知；允许共享别名，但别名与其他主名称不得重名；不请求 Pixiv 或翻译服务。

合并差分组：图片列表可选择至少两个现有差分组首图及可选普通图片，以其中一个现有首图作为共同首图；服务端 IMMEDIATE 事务内展开全部活动成员、验证归属并统一更新，避免前端分次移入导致部分合并。旧首图转为普通成员，非法或过期目标整笔拒绝。

合并图片通过独立的 `PUT /api/item/merge` 原子执行：选择一张保留图片，将所有所选图片的活动 Tag 和来源链接去重汇入，其余所选图片软删除到回收站。只处理明确选择的图片，不展开差分组；复用软删除事务逻辑维护原组，并将目标新增 Tag 同步到其当前活动组成员。文件、名称/hash、回收站源关联及 Intake 引用按现有生命周期保留，无需迁移。

用户名修改仅 ADMIN 可操作。handler 校验角色，UserService 在 IMMEDIATE 事务中校验原用户和新名唯一性，只更新 users.username；持久化会话按用户 ID 关联并从数据库实时读取身份，改名不修改密码/角色或注销登录。初始 ID 1 账号改名后不被初始化流程重建。登录/check 仅为 ADMIN 派生 update_username。

平台接入由 crawler/connector.rs 的 SourceConnector 和 service/connector_registry.rs 的注册表提供，资料、发现、内容解析及下载共用入口。SubscriptionService 负责行级 CRUD、分页、Job lease/version 条件提交；旧 PixivWatchService 只作 API 兼容 facade。

Pixiv transport 在单进程内共享串行请求门，覆盖跨Job、跨账号和客户端重建；完成/失败后按配置等待，不持有数据库连接。Job Worker 在同步 handler 执行期独立续约，只有匹配 worker_id 的 running 租约可更新；批次时间预算只负责协作让出，不能与单次HTTP超时或60秒失效回收混淆。

订阅扫描通过SourceConnector.scan统一发现及按需资料流程，平台可实现合并响应，默认发现失败后停止后续步骤。Pixiv复用HTTP连接池并隔离每次认证头；CrawlerError.stop_batch_status供扫描/解析/下载共用，不在各阶段重复枚举403/429。

## 关注动态收集（0022）

全局 crawler、每份凭据的同步状态、版本/租约保护、平台退避、有限分页和升级边界统一见 [Following Feed And Intake](../server/subscriptions.md)。Web入口为“收集”，只含待确认/历史；设置“平台凭据 → 动态收集”复用 useCredentialSync 和 CredentialSyncDialog，周期任务唯一“内容收集”卡片。旧订阅CRUD、头像、选择器和响应subscriptions已删除；已有候选、审核、Tag和同步入库保留。

## 内部事件

ItemService 与 ItemTagService 在业务同连接同事务记录轻量事件，commit 后只发内存唤醒通知，不采集额外前后标签快照。每次实际修改独立 event_id、独立截止时间，不合并或重新计时。迁移 24 新增 internal_events（旧事件分支为 20）；唯一 dispatch_events Job 按到期时间分批执行，每个 Hook 独立保存成功/跳过/失败及尝试次数，有限重试，执行前重查最新状态。已注册 Telegram 生产 Hook；无匹配消费者的类型不写事件，保留一个后台分派 Job。事件写入失败回滚业务，Hook失败不影响已提交业务；新 lease 恢复旧在途事件，外部副作用仍需幂等。详见 [Internal Events](./events.md)。


## 渠道分发（迁移 25）

`channels/` 负责 Telegram 适配、配置、独立推送订阅及 long polling；handler 统一要求 ADMIN。main 在 build EventSystem 前注册固定的根规划/发送/命令/通知 Hook；配置不动态注册消费者。根 Hook 在事务内生成独立发送事件，网络发送通过上下文保存证据后释放连接执行。仅扩展现有事件表并新增三张配置表，不增加 Job；详见 [Telegram Channels](./channels.md)。

渠道内部职责：`distribution.rs` 负责平台无关的图片读取、首图事件筛选、差分组展开、Tag 匹配及文案渲染；`hooks.rs` 负责事务、去重、状态重查和发送进度/重试。`delivery.rs` 定义按 provider 精确匹配的 DeliveryAdapter 与注册表，发送步骤规划、目标参数编码、发送回执及冷却由适配器提供；未注册平台不回退到 Telegram。`media.rs` 只负责受控本地文件读取与有界预览生成。Telegram 的步骤/相册大小、文案长度、参数和响应解析在 `telegram_delivery.rs`，HTTP 在 `telegram.rs`；平台专用的认证、频道验证和接收分别在 `telegram_admin.rs`、`telegram_receiver.rs`，接收者只领取 Telegram 渠道。预览与发送共用适配器规划，事件 progress JSON 保持兼容。


凭据加密统一由 `common/credential_cipher.rs` 提供，配置统一从 AppConfig 读取。Pixiv按用户ID、Telegram按渠道身份传入各自稳定AAD；旧密钥入口和v1密文保持兼容，不改数据库结构。
