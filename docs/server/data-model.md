# Server Data Model

## SQLite 表

实体的跨端字段语义以 [Common Project Knowledge](../common/README.md) 为准；本文件补充 SQLite 的具体存储结构、索引和迁移。

### `users`

| 字段 | 说明 |
| --- | --- |
| `id` | 主键 |
| `username` | 唯一用户名 |
| `password_hash` | 密码哈希 |
| `role` | `UserRole` 数值 |
| `session_tokens` | JSON 会话列表，仅保存 token hash、创建时间和过期时间 |

### `items`

保存媒体元数据：名称、时间、来源 URL、尺寸、时长、文件类型、存储路径、文件大小、创建者、hash、`diff_cover_id` 和回收站状态。

- `deleted_at` 为 `NULL` 时是正常项目；非 `NULL` 表示项目已移入回收站，普通 Item、媒体文件和图片 Tag 接口均不返回它。
- `deleted_by` 记录执行删除的用户 ID，可为空（例如系统或历史数据）。
- `hash` 保持全局唯一，回收站项目仍占用其 hash。普通重复上传可恢复原 Item 并去重追加来源链接；人工审核的 Intake 批量入库遇到回收站 hash 则返回冲突，不在审核之外擅自恢复。恢复的 Item 不自动回到原差分组。

`diff_cover_id` 是差分组的自引用字段：

- `NULL`：普通 item。
- 等于自身 id：差分组首图。
- 指向其他 id：差分组成员，指向首图。

缩略图是否存在以文件系统为唯一事实来源。周期 Job 按 item ID 顺序分页读取可能需要缩略图的图片记录，在每个小批次内检查对应 snapshot 文件；小图、视频和未知格式会在 SQL 查询阶段排除，不会进入缩略图检查。

迁移 `0030_item_added_at` 增加带索引的 `added_at` Unix 秒及插入触发器，记录新 Item 的实际入库时间；不修改现有的 `created_at` 排序语义。旧数据没有真实入库时间，迁移时用原 `created_at` 估算。去重引用、软删除和恢复不会重置入库时间；永久删除后不再计数。

迁移 `0031_item_file_path_index` 为 `items.file_path` 增加普通索引，供手动文件索引扫描做精确路径查找及日期目录范围查询。索引包含回收站项目。

迁移 `0032_diff_position` 为活动组员保存从 0 起的组内位置，并按组、位置和 ID 建索引。移出组后位置清空。若仅一条已导入的分组收集记录完整对应当前成员，按来源页码回填；其余历史组沿用原详情展示次序。两种情况都保留原首图。

### `tags`

保存 Tag 定义：

- `id`
- `name`
- `aliases`：非空 TEXT，JSON 字符串数组，默认 `[]`。
- `parent_id`
- `merged_into_id`：合并来源的目标标签 ID，普通标签为 NULL；恢复标签时清空。
- `creator`
- `is_delete`
- `created_at`
- `updated_at`

删除 Tag 是软删除。Tag 列表和图片 Tag 查询都过滤 `is_delete = 0`。

迁移 `0015_tag_aliases` 只增加该列，保留已有 Tag ID、父级、名称和图片绑定；新库仍通过完整迁移链初始化，已发布迁移不改写。别名不建单独映射表。别名之间允许重名；别名与其他活动标签主名称不得重名，主名称保持全局唯一，由 TagService 在 SQLite IMMEDIATE 事务内检查。所有创建/恢复、完整定义更新与原子追加入口复用校验，不依赖 JSON 数据库唯一索引，无需新增迁移。

迁移 `0029_tag_cover` 增加可空 `cover_item_id`。封面读取实时校验图片仍活动、为图片且直接关联标签，失效时自动回退到标签自身及所有活动后代关联的最新活动图片。同一封面请求共用一个 SQLite 读事务，每个涉及的标签最多计算一次直接候选，再从子到父比较创建时间和 ID；保留失效的手动设置，以便恢复后生效。设置时在事务中校验，不改变图片 Tag 关系。

迁移 `0018_tag_merge_target` 仅增加可空的 `merged_into_id` 外键，不改变已有名称、别名和绑定。标签合并在同一事务内标记来源的合并去向并软删除；目标继承来源主名称及去重别名，图片绑定统一为目标 ID。活动子标签改指向目标；目标原本位于被合并祖先下时先提升到其外部上级，避免自引用与环。Intake 导入选项中的旧标签 ID 一并重写为目标并去重，其他字段不变。所有软删除名称均可用作别名，恢复时重新校验；活动名称仍保持互斥。合并目标可将这些旧主名称再次提升为主名称；名称查询优先活动行，避免选到同名合并来源。目标继续被合并时，旧来源的合并去向同步指向最终目标。

### `item_tags`

保存图片与 Tag 的关系：

- `item_id`
- `tag_id`
- `creator`
- `created_at`

`item_id + tag_id` 有唯一索引，避免重复绑定。

### `config`

保存应用构建版本等配置，当前使用 key `version`。该值仅用于诊断和系统信息展示，不能用于判断数据库 schema 是否需要升级。

### `schema_migrations`

记录已成功应用的数据库结构迁移：

- `version`：不可变、单调递增的 migration 编号。
- `name`：migration 名称。
- `applied_at`：迁移提交时间戳。

每条 migration 会在独立 SQLite 事务中执行；SQL 和记录同时成功才会提交。服务启动只根据本表决定尚未执行的迁移，不比较应用发布版本。

### `jobs`

周期任务和一次性任务仍共用此表。`paused` 为持久 INTEGER 布尔值（0/1，默认 0），通过新增迁移 `0016_job_pause` 引入，现有 Job 的状态、checkpoint 与结果不变。新增 `idx_jobs_paused_status_scheduled_at` 支持按暂停状态排除领取候选。API 根据 `kind` 派生 `category=background|one_off`（用于独立筛选/分页与前端展示），不增加数据库列或迁移。后台类型为 `generate_missing_snapshots`、`crawler`；它们不可取消或删除。`progress` 对后台任务仅保留为内部批次诊断，界面不将其作为无限任务的总体完成度。

迁移 0023 添加 `execution_config` JSON，逐任务持久化 `batch_size`、`max_batch_seconds`；缩略图任务另外保存 `schedule_interval_seconds`，爬虫任务保存 `crawler` 参数。旧任务首次启动从旧配置初始化，已有配置不被覆盖。迁移将旧缩略图活动分片合并成 `periodic-snapshot-0`，选最小游标并保留失败项及暂停状态；缺失分片时从零检查。

保存后台 Job 的状态、进度、结果和 `checkpoint`。仅 `paused=0` 且 `scheduled_at` 为空或已到期时 queued/retrying Job 才能被领取；`worker_id` 和 `heartbeat_at` 组成当前 Worker lease。长任务按固定批次执行，每批完成后保存 checkpoint 并根据 `Continue` 或 `Reschedule` 重新排队；`heartbeat_at` 用于判断 Worker 是否失联。服务重启时周期 snapshot Job 保留 checkpoint 和暂停状态。手动 `refresh_thumbnails` Job 在 payload 保存用户范围与创建时固定的 `upper_item_id`，在 checkpoint 保存扫描游标、刷新计数和待重试的单图失败项；失败后重试同一 Job 会优先处理这些失败项。任务是否允许取消由服务端按 `kind` 判定，系统周期任务不可取消。checkpoint 不能替代业务幂等控制。

`periodic-crawler-0` 是唯一爬虫周期 Job；checkpoint 保存两个阶段的调度、轮转、退避和计数，不保存账号或画师全集。每份账号的状态在 external_credentials。

### 已移除的订阅表

0022 删除 subscriptions、subscription_intakes；不迁移画师配置，不新建替代表。关注关系在平台维护，安全同步状态在 external_credentials，发现与下载共用一个 crawler Job。旧候选、Item 和文件保留。

### `external_credentials`

迁移 0020 将旧 `pixiv_credentials` 数据搬入本表并删除旧表，不修改已发布的 0012。所有平台共用一张凭据表，同一 owner/provider 可保存多条，不要求平台账号 ID 或名称唯一。

| 字段 | 用途 |
| --- | --- |
| id | TEXT 主键，新建为 UUID；迁入旧记录为 legacy-pixiv-{owner_user_id} |
| owner_user_id | 所属 users.id，ON DELETE CASCADE；由登录身份决定，API 不接受客户端指定 owner |
| provider | 平台标识，小写字母开头，允许小写字母/数字/下划线/连字符，最长 64 字节 |
| display_name | 用户自定显示名，去首尾空白后 1–100 字符，无控制字符 |
| encrypted_secret | AES-256-GCM 加密的完整字符串 KV 对象；新 v3 信封绑定 id/owner/provider，绝不返回给客户端 |
| is_default | 0/1，同一 owner/provider 最多一条默认项；允许无默认项 |
| created_at / updated_at | UTC Unix 秒；更新名称或秘密更新 updated_at，默认选择只更新 version |
| version | 非负乐观版本，防止过期修改、删除或默认切换 |

索引：`idx_external_credentials_owner_provider(owner_user_id,provider,created_at,id)`；部分唯一索引 `ux_external_credentials_default(owner_user_id,provider) WHERE is_default=1`。首次添加该 owner/provider 的凭据自动默认，后来新增仅在明确请求时切换；切换在 IMMEDIATE 事务中同时撤销原默认并递增双方 version。删除默认不自动激活其他凭据。

一行表示一个平台凭据集合，不是一枚 Cookie。平台代码解释各字段的用途；数据库不保存用户可选的认证类型。0021 删除初版 credential_type 列，不为每个键建立新表或新行。字段名仅在解密后生成 field_names 元数据，不单独明文存储；值不回显。字段数 1–100，名为 1–256 字节 ASCII 可打印字符，每值最多 16384 字节，所有名和值合计最多 65536 字节；平台可以施加额外校验。Pixiv 必须包含有效 PHPSESSID，全部字段须可安全组合为最多 16384 字节的 Cookie 请求头。

旧密文、owner 和 updated_at 在 0020 搬移，created_at 取旧 updated_at 作为估计。0021 给旧信封添加 legacy-cookie / legacy-token 格式标记，保留加密字节以重建旧 AAD；仅确定的 legacy-pixiv-{owner} 可读 v1。旧 Pixiv 自动解释为 PHPSESSID 单字段集合，旧 v2 token 为 token 字段；后续秘密更新写 v3 JSON 集合。旧通用不透明 cookie 内容保留为 value 字段，不能假装已完成平台认证。密钥保持稳定，无需重输 Cookie。秘密不进入 API 响应、Job 或日志。0022 继续增加同步属性，并废弃旧订阅表和调度。

凭据同步扩展（0022）：sync_enabled（0/1，默认0）、sync_config_json（默认 v=1/initial_limit=0）、sync_state_json（默认 v=1）、next_sync_at（可空）。两个 JSON 必须合法对象；到期索引 idx_credentials_sync_due 为开启且 next_sync_at 非空的行。同步递增 version，不更新用户编辑时间。最后扫描 ID 复用 sync_state_json.anchors 的首项，不新增字段或表；API last_scanned_id 是派生值。配置、状态各属性与调度字段见 [Following Feed And Intake](./subscriptions.md)。

### `intakes`

全部字段及 `media_json` / `import_options_json` 属性的逐项解释见 [Following Feed And Intake](./subscriptions.md)。

0013 起，一条 Intake 代表一个规范来源链接，可含多张媒体；旧单媒体行不迁移。`owner_user_id + provider + source_key` 唯一，重复发现不会生成新候选。`source_url` 是展示/Item 来源页，`origin_job_id` 与 `origin_key` 是通用发现来源，`source_published_at` 和 `source_not_before_at` 分别是来源发布时间与导入下界。`metadata_json` 保存展示摘要，`media_count` 和 `media_json` 保存完整媒体列表。每个媒体含顺序索引、原图 URL、暂存路径、hash、文件大小、状态、失败退避、审核选择及最终 `item_id`；文件位于 `cache/intake-staging/<intake_id>/<media_index>/original`。`review_decision`、`import_options_json`、`reviewed_by`、`reviewed_at` 保存批准/拒绝及所选页码、是否建差分组和导入时添加的 Tag ID。无需增加 Tag 专用字段或迁移。`state_version` 在媒体和审核状态变化时递增。

全局 `crawler` 的下载阶段 领取 `queued`、到期的 `retrying` 和 `approved`，下载完成停在 `staged` 等待管理员审核；新确认在保存选择时直接进入 `importing` 并同步入库，不等待本 Job；`approved` 仅保留旧记录/恢复分支。首次回溯仅保存选中的候选；不再为未选历史创建隐藏基线行。既有 outside_backfill/before_start/legacy_backfill_paused 状态原样保留，不因升级重新激活。父状态还可为 `resolving`、`downloading`、`importing`、`imported`、`rejected`、`before_start` 和 `failed`。失败按父行或单媒体计数退避，不使用已完成 ID 游标。新 Item 名称取 `metadata_json.title`（空标题回退“来源内容 #ID”），新文件以服务端本地入库日期和当天序号命名（`YYYY-MM-DD NNN.扩展名`），与普通上传共用序号，复用 Item 保留原名称及路径；入库时在同一 SQLite 事务中创建/复用全部选中 Item、追加来源页、可选创建差分组、绑定选定 Tag 并写回媒体结果；Tag 会同步到差分组的所有活动成员，Tag 已删除时整笔导入回滚。hash 命中回收站 Item 不自动恢复。移入回收站保留 Intake 引用，永久删除 Item 时清除 `media_json` 内的引用。历史隐藏支持已导入、已拒绝和失败记录，仅设置 `history_hidden_at`/`updated_at`，保留去重行、媒体与 Item；活动和待审核记录不能隐藏，旧“清理全部已导入”仍仅针对 imported。批量选择复用列表筛选，在服务端固定跨页目标；不增加数据库列或迁移。

## 索引

- `idx_items_created_at_id`
- `idx_items_diff_cover_id`
- `idx_items_deleted_at_id`
- `idx_tags_is_delete_parent_created_at`
- `idx_item_tags_tag_id_item_id`
- `ux_item_tags_item_id_tag_id`
- `idx_jobs_status_scheduled_at`
- `idx_jobs_kind_created_at`
- `idx_intakes_claim_due`
- `idx_intakes_owner_status`
- `idx_intakes_origin`
- `idx_intakes_review_queue`

## 迁移

迁移 SQL 位于 `server/migrations/`，按注册的版本顺序执行。两条分支曾分别使用 20、21 号；合并后事件与渠道迁移以版本 24、25 登记，原 SQL 保持不变。已有事件分支的 20/21 标记不变，启动时按实际表结构补齐凭据迁移，再跳过已存在的渠道结构。

- `0001_initial.sql`：初始 `config`、用户、媒体、Tag 与关系表。
- `0002_items_created_at_index.sql`：item 时间索引。
- `0003_item_tag_indexes.sql`：item Tag 查询及唯一索引。
- `0004_items_diff_cover.sql`：`items.diff_cover_id` 及其索引。
- `0005_job_schema.sql`：`config.default_value`、`jobs` 表及 Job 索引。
- `0006_user_session_tokens.sql`：`users.session_tokens` 持久化多端登录会话列表。
- `0007_browser_bridge.sql`：Browser Bridge 设备与 Provider 连接持久化。
- `0008_drop_browser_pairings.sql`：清理本地旧开发版本曾创建的配对码表；临时配对码改由进程内存管理。
- `0009_intakes.sql`：异步外部媒体 Intake 队列及其索引。
- `0010_intake_origin_device.sql`：记录 Intake 的发起 Browser Bridge 设备，用于选择对应的 Provider 会话。
- `0011_items_soft_delete.sql`：为 Item 增加回收站删除时间、删除人和查询索引。
- `0012_pixiv_credentials.sql`：创建按用户加密保存的 Pixiv 会话表，移除浏览器设备/连接表和 Intake 的设备 ID 字段；保留既有 Intake 与 Item。
- `0013_rebuild_intakes.sql`：**破坏性迁移**，删除旧单媒体 Intake 行并重建通用的按来源链接审核表；不删除 `items`、正式媒体文件、`jobs` 或 `pixiv_credentials`。升级前应备份数据库。旧 `cache/intake-staging` 文件不会自动搬迁或清理。
- `0014_hide_before_start_intakes.sql`：隐藏旧 `before_start` 去重记录，将旧扫描 Job 尚未解析、未审核的积压暂停为 `legacy_backfill_paused`；不删除已暂存、已审核或已入库内容。旧订阅补设首次回溯数后再按数量选择。
- `0020_external_credentials.sql`：创建多平台多凭据表，迁入全部 Pixiv Cookie 密文、用户和更新时间并设为默认，删除 pixiv_credentials；不改 Item、Intake、订阅或 Job。迁移整体事务执行，失败不删除旧数据，重复启动不重复迁入。
- `0021_credential_fields.sql`：统一为平台代码解释的 KV 集合模型，删除 credential_type，保留身份、默认选择、版本、时间、索引和带格式标记的旧密文；新写入使用 v3。迁移不解密、不需要新密钥；运行时兼容解码历史 v1/v2。

- `0024_internal_events.sql`（与既有 0020 相同）：持久化事件表、到期/清理/操作索引和唯一分派Job索引。
- `0025_channels.sql`（与既有 0021 相同）：保留原 UUID 和事件内容，扩展事件字段与 waiting 状态，新增渠道、频道、推送订阅。
- `0026_hide_channel_event_history.sql`：为事件增加隐藏时间及索引，清理渠道已完成记录时仅隐藏，不删除去重键和发送证据。
- `0027_channel_chat_pacing.sql`：新增按 Bot 和 chat ID 的持久节奏状态，从旧频道冷却取同聊天最大值，移除活动普通推送的固定过期时间。
- `0028_dispatch_telegram_pacing.sql`：为已存在事件调度 Job 的执行配置补充 Telegram 节流默认值，保留已有批次参数和已保存的节流设置。

新建数据库从第一条迁移开始执行。历史数据库第一次升级到本机制时，服务会根据已存在的表、列和索引登记已具备的迁移，并仅执行缺失项；该兼容接管不再依赖历史应用版本字符串。迁移文件一经发布不得修改，只能新增下一编号的迁移文件。

### 0017 爬取完成时间

`0017_intake_fetched_at.sql` 增加 `intakes.fetched_at INTEGER NULL`，在完整暂存后记录完成时间；为既有 staged 记录以旧更新时间回填估计值。新增 `idx_intakes_fetched_review` 索引支持待确认时间升序查询。审核、隐藏不改变此字段。

订阅头像不新增列：`state_json.profile` 可选保存 `avatar_hash`、头像地址指纹 `avatar_source_hash` 和独立的 `avatar_error`，缺失时按空值读取。图片字节属于本地派生缓存，不存入 SQLite；API 派生本地 `avatar_url`。

## 0022 全局关注动态爬虫

迁移增加上述凭据同步字段，默认不开启；补齐明确可确定的候选作者摘要与默认凭据引用。合并旧 periodic subscription_scan/pixiv_artist_scan/fetch_intake 为固定 periodic-crawler-0（kind=crawler），重写旧 origin_job_id 外键，再删除旧周期 Job 和订阅两表。保留一次性 Job、候选状态/媒体/审核/隐藏信息、Item、文件、凭据 ID/密文/编辑时间。旧下载暂停、有效 scheduled_at 和已知 retry_at 保守保留；无效 checkpoint 导致整个迁移回滚。

Job checkpoint 是有界强类型调度状态，不存凭据明文或账号全集；记录两阶段到期、轮转位置、退避、人工请求版本与批次计数。新候选 metadata.credential_id / credential_account_key 绑定发现连接和经验证账号，metadata.author_name 在移除订阅目录后提供本地展示；metadata 合并解析标题/作者/标签，不丢绑定。Intake 唯一约束保持 owner/provider/source_key，其他表结构不变。


### `internal_events`（迁移 24；旧事件分支为 20）

新增持久化内部通知表；新安装按迁移链创建，已有0001等已发布迁移不改写。字段为 id、operation_id、kind、schema_version、actor_id、payload_json、occurred_at、trigger_at、next_attempt_at、status、retry_count、max_retries、consumers_json、lease_id、last_error_code、created_at、updated_at、finished_at。id为UUID主键，actor_id为诊断身份，无用户级联删除。事件时间使用UTC Unix毫秒，jobs仍使用秒。

status限于 pending/processing/retrying/waiting/succeeded/skipped/failed，max_retries限0–10，payload与消费者JSON分别限64/32 KiB。consumers_json由Rust类型读写，保存固定订阅者快照、各自状态/attempt_count/next_attempt_at/错误码。retry_count为各消费者已开始重试次数的最大值。事件同业务事务写入，按256项分块且共同回滚；无匹配代码消费者时不生成记录。

索引 idx_internal_events_due 为 (next_attempt_at,id) 的 pending/retrying/waiting 部分索引；idx_internal_events_finished 为 (finished_at,id) 的终态部分索引；idx_internal_events_operation 支持 operation_id 诊断；idx_internal_events_processing 为 processing 状态的 lease_id 部分索引，恢复不扫描历史终态记录。jobs新增 kind='dispatch_events' 的唯一部分索引 idx_jobs_dispatch_events，不新增jobs字段；固定Job ID为periodic-dispatch-events-0。事件领取与更新检查当前Job lease，终态按保留期分批清理，详见 [Internal Events](./events.md)。


### 渠道与事件扩展（迁移 25；旧事件分支为 21）

仅新增三张业务表：

| 表 | 字段与约束 |
| --- | --- |
| message_channels | id、provider（当前限telegram）、external_bot_id、name、owner_user_id、enabled、encrypted_credentials、config_json、state_json、version、deleted_at、created_at、updated_at；provider/external_bot_id唯一，管理员字符串ID列表在config_json |
| channel_rooms | id、channel_id（外键）、kind、external_id、sub_id、name、enabled、config_json、state_json、version、deleted_at、created_at、updated_at；channel/kind/external_id/sub_id唯一 |
| channel_subscriptions | id、room_id（非空外键）、name、creator_id、enabled、triggers_json、condition_json、template、media_mode、version、revision、deleted_at、created_at、updated_at；一个频道多条独立订阅，无中间表 |

`condition_json` 保存 `steps` 标签筛选数组；步骤按且组合，每步 `tag_ids` 按或组合，`include_descendants` 为该步骤独立设置。步骤可为 {thumbnail_ready:true}，要求整组缩略图可用；空数组匹配所有图片；旧的 `allow_all` 字段仅为兼容保留，不影响匹配。旧格式不自动迁移，读取时标记无效并停止匹配。

子表按活动 channel_id/room_id 建部分索引。外部 Bot/chat/thread/用户 ID 保持字符串。配置使用软删除和乐观版本，revision 仅随影响投递的订阅配置变化。来源采集 subscriptions 不变。

internal_events 增加 parent_event_id、dedupe_key（唯一）、expires_at、version、retain；状态增加 waiting。consumers_json 增加 progress/result 与独立 fault_retry_count。新增 send payload channel/room JSON 表达式索引。迁移重建表时完整拷贝旧记录且不改已发布0020。retained发送记录长期保留去重键，90天裁剪正文；没有发送、步骤、执行日志或管理员表。详见 [Internal Events](./events.md)、[Telegram Channels](./channels.md)。

`channel_chat_pacing` 以 `(channel_id, chat_id)` 为主键，保存下次发送时间、自适应消息间隔、连续成功次数和更新时间；多个话题和命令回复共用该状态。

## 0033 相似图片

item_fingerprints 以 item_id 为主键，存算法版本、初版 304 字节指纹（256 位低频结构、128 位横向梯度、16×16 灰度图）或解码失败后的 attempts 和 retry_at。item_similarity_pairs 使用有序 ID 对作联合主键，另建反向索引，存算法版本、score、discovered_at、ignored_at 和 ignored_by。重算更新分数时保留人工字段。

config.similarity_revision 用于结果失效。关系写入在事务中更新版本，items 的删改触发器负责回收站、恢复、换组和永久删除。恢复时撤销指纹，后台补算；永久删除清理两端关系。组内边和软删除边在读时过滤。集合不落表。

### 0034 相似分析范围

similarity_items 视图只含支持类型且 deleted_at 和 diff_cover_id 均为空的图片。首图和组员不生成新指纹或关系，历史关系及人工忽略保留但不可见。similarity_ungroup 在归属清空时撤销旧指纹，下次补算分组期间新增的匹配。

### 0035 缩略图分析

similarity_items 增加 file_path，排除当前缩略图生成器无法解码的 AVIF、HEIC。算法 v2 的 308 字节指纹追加 RGB 均值和灰度标准差。标准差低于 2 时不建立关系，低于 12 时任一通道均值差超过 12 也不建立关系。指纹为空、attempts 为 0 且 retry_at 大于 0 表示等待缩略图，retry_at 为 0 时已可调度。旧版指纹分批重算，推荐仅使用当前版本的关系，重算沿用已有忽略决定。

### 0036 相似分析重试调度

item_fingerprints_due 仅索引空指纹行，按算法版本、重试时间、Item ID 领取到期项。similarity_snapshot_failures 视图从唯一缩略图周期任务的 checkpoint 读取已放弃的 ID。分析任务的 checkpoint.retry_first 记录本轮是否优先重试，供下一轮交替使用。
