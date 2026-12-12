---
name: Pixiv Artist Watch and Reviewed Intake
status: in_progress
completeness: complete
completed: false
created: 2026-10-02
updated: 2026-10-17
---

# Pixiv 画师订阅与按链接审核导入

当前实现已提交：固定扫描/导入 Job、来源链接级 Intake、人工部分导入、可选差分组及内部 Tag 已完成；本轮服务端 169 项测试通过、3 项网络测试跳过。`completed: false` 保留线上权限/会话失效验收边界，不表示下文所有原始设想仍应继续实施。

当前完整实现及每个数据库属性的解释已统一维护在 [Subscriptions And Intake](../server/subscriptions.md)。最终配置为首次回溯作品链接数（0–1000），扫描每小时最多 10 位到期画师，每位画师尝试后 24 小时再次到期，解析/下载每小时最多 10 个链接；积压不立即续跑，新发现/下载重试不提前唤醒。人工确认及已批准入库重试改为同步执行，成功即已入库；新 Item 名称取爬虫标题。审核标签写入现有 `import_options_json`，不新增表或标签专属列。

> 下文是原始设计归档，不是当前实施规范。其中 `start_at` 时间回溯、订阅立即扫描、按最早画师到期时间调度共享 Job、入队即唤醒、单次按媒体数计批、待实现发布时间解析等描述已被替换；`source_not_before_at` / `before_start` 只保留旧格式兼容。Cookie 在线有效性保障、多平台订阅抽象及资源峰值控制不能视为已实现，详见现行文档的边界说明。

Web 交互见 [Web 方案](2026-10-02-web-pixiv-artist-watch.md)。本文是设计与验收记录；当前路由和数据库结构以源码、`docs/server/`、`activity-api/` 为准。所有画师订阅由 **一个固定的 Pixiv 扫描 Job** 调度，不为每个画师创建 Job；导入下载由**一个通用 `fetch_intake` Job** 处理，不为每条候选创建 Job。导入候选仍称 `intakes`，旧单媒体表和旧行在迁移 0013 中直接废弃并重建，不做数据搬迁；新表一条来源链接一行，可包含多张媒体。不新增 Pixiv 专属表或列。浏览器插件、无头浏览器和 Pixiv 密码均不参与此功能；继续使用管理员手动保存的加密 Cookie。

## 1. 业务单位

管理员输入 Pixiv 画师 ID 和带时区的开始时间，在固定扫描 Job 的订阅列表中添加一项；**添加几百位画师，Pixiv 扫描 Job 仍只有一行**。新增订阅应尽快首次扫描，之后每个启用的画师分别约每天完整列举一次当前可见作品。每件作品的规范链接在同一管理员下最多对应一条 Intake，无论有多少页。每页下载/暂存状态、审核选择和最终 Item ID 存在该行的 `media_json`。审核可拒绝整个链接，或选择至少一张图片导入；选择两张及以上时“创建差分组”默认勾选，只剩一张时关闭。差分组首图为选中页码最小的 Item。

开始时间是作品发布时间的**包含下界**，不是扫描游标；首期创建后不可修改。已发现作品后续编辑/换图不重新审核。暂停订阅只停止新发现，不取消已生成 Intake。首期订阅/审核仅限 `ADMIN`。Cookie 只在执行时从 `pixiv_credentials` 解密，不进入 Job payload/checkpoint、Intake、日志或 API 响应。

```text
jobs: periodic-pixiv-scan-0（唯一 Pixiv 扫描 Job，内部管理所有画师）
  -> 分批扫描到期画师，入队通用 intakes（一个来源链接一行）
  -> jobs: periodic-fetch-intake-0（已有的通用 Job）解析详情并逐媒体下载到 cache
  -> 人工拒绝或选择部分/全部媒体批准
  -> 一次批量写入选中 Item，可选原子创建差分组
```

## 2. 旧系统废弃与迁移边界

当前 `intakes` 是**单媒体**队列，父行的 `original_url/staging_path/content_hash/item_id` 和 `enqueue_pixiv_media` 均属于旧模型。此前文档中“新作品级分支必须兼容 `source_kind='pixiv_artist'` 旧行”的要求**取消**。新实现不再调用旧入队方法，也不保留旧领取、重试、清理语义；旧 Intake 数据可全部丢弃。已入库 `items`、正式媒体文件、`pixiv_credentials`、`jobs` 及其他表**不在删除范围**。

不可变迁移 `server/migrations/0013_rebuild_intakes.sql` 已注册到 `server/src/db.rs` 的 `MIGRATIONS`，未改写已发布的 0001–0012。迁移在一个事务内 `DROP TABLE intakes`、重新创建同名通用表及索引，并写入 `schema_migrations`。新库依次应用旧迁移和 0013；旧库升级后旧 Intake 行数为零，**不做任何数据搬迁或回填**。这是破坏性变更，升级前应备份数据库；本轮未对实际使用中的数据库执行迁移。旧 Worker 与旧 API/Web 结构已和新 schema 一起替换。旧 `cache/intake-staging` 文件与表行脱钩，升级时应单独盘点并受控清理，不触碰 Item 正式文件。

当前 `PixivCrawler::discover_artwork_ids` 能得到作品 ID，`fetch_artwork` 尚未解析发布时间。实现前必须实测发布时间、作者 ID、完整页数和受限内容，不能用作品 ID 或抓取时间推断发布时间。

## 3. 通用数据结构

数据库时间用 UTC Unix 秒；新增 API 的时间输入/输出使用 RFC 3339。Provider 适配器负责把原始标识规范化为非空 `source_key`（Pixiv 可以使用作品 ID），数据库只理解 `owner_user_id + provider + source_key` 的唯一性，不理解画师/作品。规范页面链接存在 `source_url`；来源 Job 由通用 `origin_job_id` 关联，同一 Job 下的具体来源由通用 `origin_key` 区分（Pixiv 扫描器写规范化画师 ID）；作者、标题、标签等限长展示快照在 `metadata_json`。发布时间和起始下界是通用字段，其他来源亦可使用。

### 3.1 一个 Pixiv 扫描 Job，多个订阅配置

只创建一个固定 `jobs` 行：`id='periodic-pixiv-scan-0'`、`kind='pixiv_artist_scan'`、`trigger_type='periodic'`。它是全局调度器，不属于某位管理员，`created_by=NULL`。启停**单个画师**只修改该行 `payload` 中对应订阅的 `enabled`，不能把整个 Job 标为 `cancelled`；整个 Job 仅在系统停用此功能时终止。固定的 `fetch_intake` Job 是另一行通用导入队列任务，数量也不随画师数增长。

`payload` 是此 Job kind 私有的版本化订阅列表，以下为虚构示意；服务层将 `owner_user_id + artist_id` 规范化后保证列表内唯一，`start_at` 创建后不可改：

```json
{"v":1,"watches":[{"owner_user_id":1,"artist_id":"123456","start_at":1790812800,"enabled":true},{"owner_user_id":1,"artist_id":"789012","start_at":1790812800,"enabled":false}]}
```

`checkpoint` 以同一复合键保存**每个画师**的 `last_scan_attempt_at`、`last_successful_scan_at`、`next_scan_at`、`failure_count`、本轮发现统计；新订阅未有 checkpoint 时视为立即到期，不能只存一个全局“最后画师 ID”游标。`jobs.scheduled_at` 取所有启用画师最早的 `next_scan_at`。扫描 Job 每一步只处理有限位到期画师和有限时间，保存进度后让出 Worker；单画师抓取失败作为该画师 checkpoint 的错误与退避处理，**不向 JobWorker 返回会把整个 Job 标为 failed 的错误**，也不能阻塞其余到期画师。其余画师的成功记录不因这次失败回滚。数百位画师会分批完成，单 Job 串行请求也提供了天然的 Pixiv 访问速率上限；若将来需要并发，可在同一 Job 内有界并发并保证按画师提交，仍不创建数百个周期 Job。实施前至少用 1000 位模拟订阅验证 payload/checkpoint 大小、更新开销及 24 小时扫描完成能力；若积压超出一天，显式展示滞后，不静默跳过。

增删/启停订阅时只改 `payload`，Worker 更新单独的 `checkpoint`；两者的版本化结构和短事务避免互相覆盖。Worker 可持有旧 `payload` 快照，因此在提交某画师新候选及其 checkpoint 前，必须在事务内重新确认该订阅仍存在且启用，避免暂停/移除后继续产生候选。新增订阅时在同一事务提前 `scheduled_at` 并通知 Worker；Worker 让出时不得把并发写入的更早唤醒时间覆盖掉。若将来提供移除订阅，只移除配置及其扫描状态，不删除已发现 Intake 或 Item；再次订阅同一画师仍由 Intake 唯一键避免重复候选。管理员降级/删除前先停用或移交其订阅。Cookie 不进入 `payload` 或 `checkpoint`。

### 3.2 重建 `intakes` 的目标 schema

以下为迁移目标草案，**不含任何 `pixiv_*` 字段**。保留通用 `intakes` 表名，而非新建第二张来源表：

```sql
DROP TABLE intakes;

CREATE TABLE intakes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    owner_user_id INTEGER NOT NULL REFERENCES users(id),
    provider TEXT NOT NULL,
    source_key TEXT NOT NULL,
    source_url TEXT NOT NULL,
    origin_job_id TEXT REFERENCES jobs(id) ON DELETE SET NULL,
    origin_key TEXT,
    source_published_at INTEGER,
    source_not_before_at INTEGER,
    metadata_json TEXT NOT NULL DEFAULT '{}'
        CHECK (json_valid(metadata_json) AND json_type(metadata_json) = 'object'),
    media_count INTEGER CHECK (media_count IS NULL OR media_count > 0),
    media_json TEXT NOT NULL DEFAULT '[]'
        CHECK (json_valid(media_json) AND json_type(media_json) = 'array'),
    review_decision TEXT CHECK (review_decision IN ('approved', 'rejected')),
    import_options_json TEXT NOT NULL DEFAULT '{}'
        CHECK (json_valid(import_options_json) AND json_type(import_options_json) = 'object'),
    reviewed_by INTEGER REFERENCES users(id) ON DELETE SET NULL,
    reviewed_at INTEGER,
    status TEXT NOT NULL,
    attempt_count INTEGER NOT NULL DEFAULT 0,
    next_retry_at INTEGER,
    error TEXT,
    history_hidden_at INTEGER,
    state_version INTEGER NOT NULL DEFAULT 0 CHECK (state_version >= 0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE (owner_user_id, provider, source_key)
);

CREATE INDEX idx_intakes_claim_due ON intakes(status, next_retry_at, id);
CREATE INDEX idx_intakes_owner_status ON intakes(owner_user_id, status, id DESC);
CREATE INDEX idx_intakes_origin ON intakes(origin_job_id, origin_key, id DESC);
CREATE INDEX idx_intakes_review_queue ON intakes(id DESC)
    WHERE status = 'staged' AND review_decision IS NULL AND history_hidden_at IS NULL;
```

`origin_job_id` 对所有 Pixiv 候选均指向同一个固定扫描 Job；`origin_key` 是该 Job 下的来源标识，支持按画师筛选/统计，不是 Pixiv 专用列。它只记录首次发现来源；将来若同一内容需关联多个频道，不能把它误当多对多来源表。`source_published_at` 是来源发布时间，`source_not_before_at` 是该候选允许进入审核的时间下界；二者都非 Pixiv 专用。尚未解析详情时 `media_count=NULL`、`media_json=[]`，解析后 count 必须等于数组长度。`import_options_json` 记录批准时的 `selected_media_indexes` 与通用 `group_mode`（`diff` / `none`）。`status` 表示下载/入库阶段，`review_decision` 独立保存人工决定，保证批准后的导入失败仍可恢复原选择。父行不再有单媒体 `original_url/staging_path/content_hash/item_id`。

SQLite CHECK 只能验证 JSON 容器类型，无法验证每媒体 schema、索引连续或 Item 引用。服务层每次读写都需校验版本化结构、序列化字节数和媒体数上限；超限明确失败，不截断。整行 JSON 重写缺乏逐媒体外键/查询索引，是“不增加表数量”的明确代价。`state_version` 随 JSON 或审核状态变更递增，使用 `BEGIN IMMEDIATE` 和条件更新防止 Worker、审核、重试互相覆盖。

### 3.3 `media_json`

数组按 `media_index` 从 0 连续排序。以下 URL/hash/ID 均为**虚构示意**：

```json
[
  {"media_index":0,"original_url":"https://example.invalid/0.png","status":"staged","staging_path":"intake-staging/81/0/original","content_hash":"<sha256>","file_size":123,"mime_type":"image/png","width":1000,"height":1200,"attempt_count":0,"next_retry_at":null,"error":null,"selected":null,"item_id":null},
  {"media_index":1,"original_url":"https://example.invalid/1.png","status":"staged","staging_path":"intake-staging/81/1/original","content_hash":"<sha256>","file_size":456,"mime_type":"image/png","width":1000,"height":1200,"attempt_count":0,"next_retry_at":null,"error":null,"selected":null,"item_id":null}
]
```

逐媒体 `status` 为 `queued/downloading/staged/retrying/failed/skipped/imported`；`selected=null` 表示未审核，批准后固定布尔值。不同媒体 hash 相同且不建组时可指向同一 Item。`content_hash` 与 `items.hash` 使用同一 SHA-256 算法。失败次数/重试时间按媒体保存，父 `next_retry_at` 汇总最早到期项。不得在事务外缓存旧 JSON 后无条件整行回写。

### 3.4 历史与 Item 删除

“清理已导入历史”仅设置 `history_hidden_at`，不物理删除新 Intake，否则下一次完整扫描可能重新建候选。`items.hash` 仍全局唯一，不按来源强制生成新 Item。JSON 内 `item_id` 无 SQLite 外键：永久删除 Item 时须在**同一事务**用 `json_each(media_json)` 查找引用、清空对应媒体的 `item_id` 并增加 `state_version`；前端结果链接也需确认 Item 仍存在。这是低频 JSON 扫描，不能字符串替换。开发重置与用户删除路径需适配新 schema。

## 4. 发现、下载和恢复

对每位到期画师，扫描器在事务外请求 Pixiv **完整**作品 ID 列表；仅完整且校验过的响应才能入队。适配器产出 `provider='pixiv'`、规范 `source_key/source_url`，写通用 `origin_job_id='periodic-pixiv-scan-0'`、`origin_key=<规范画师 ID>`，并从该画师订阅配置复制 `source_not_before_at`。该画师的所有新候选 `INSERT ... ON CONFLICT DO NOTHING`，与**该画师**的 checkpoint/下次扫描时间在同一事务提交；一个画师失败不回滚其他画师已完成的扫描。每位画师每天完整列举，不用最大 ID/时间戳游标；同秒、晚公开和上次失败不会被跳过。超过完整列表大小上限时该画师明确失败并退避，不能只取部分并记成功；Cookie 缺失/失效不能回退公开访问后误记完整扫描。

固定 `fetch_intake` Job 按 `provider` 选择适配器解析详情，校验 Pixiv 作者、发布时间和完整页数；若 `source_published_at < source_not_before_at`，标记 `before_start` 并保留去重记录，不下载。时间缺失/详情失败保留同一行退避。合格时一次写入完整 `media_json`，每批至多处理配置的媒体数/时间预算。每媒体下载到 `cache/intake-staging/<intake_id>/<media_index>/original`，先写 `.part`、校验/hash 后原子 rename，再短事务更新 JSON。已暂存媒体不重下，失败媒体单独退避；全部成功才将父状态设为 `staged` 待审；终态失败则父 `failed`，允许重试同一行。`reset_interrupted` 需核对真实文件、大小/hash，而非只信 JSON 路径。

入队/批准时，和 Intake 更新同事务将固定 `fetch_intake` Job 的 `scheduled_at` 提前并在提交后通知 Worker；空队列休眠时保留并发入队的更早唤醒时间，不能让三小时周期覆盖新任务。失败 Intake 根据 `status/next_retry_at` 领取，不靠已完成 ID 游标。唯一 Pixiv 扫描 Job 只负责发现；暂停单个订阅不取消已生成 Intake。

## 5. 按链接审核、部分选择和差分组

仅 `status='staged' AND review_decision IS NULL` 且所有暂存文件可验证的候选可审核。批准请求包含非空、互不重复且存在的 `selected_media_indexes` 与 `create_diff_group`。只选一张却要求建组应拒绝；两张以上也要满足 Item 分组约束。前端默认全选、默认建组，可逐张取消或关闭建组。批准短事务写 `review_decision='approved'`、`import_options_json`、审核人/时间、逐媒体选择，未选媒体改为 `skipped`，父状态改为 `approved` 并唤醒固定 Job；HTTP 成功只表示“批准，等待入库”。拒绝时设 `review_decision='rejected'`，全部媒体跳过，不创建 Item。并发/重复审核用 `state_version` 和原状态返回 409。

Worker 批量处理**全部选中媒体**，不多次调用旧单张函数：事务外核对暂存并准备正式文件；同一 SQLite 写事务里复核 hash/回收站/`diff_cover_id`、创建或复用活跃 Item、去重追加 `source_url`、写回各媒体 `item_id`，可选以最小选中序号为首图原子建组，最后父状态 `imported`。任何失败整笔回滚，不能留下部分 Item 或差分组。旧 `create_diff_group` 另开事务，须抽取可在此事务调用的 helper。hash 命中回收站 Item 不自动恢复；建组去重后不足两个不同 Item、或复用 Item 已在其他组时返回 409，允许用户改选/关闭建组。不建组时相同 hash 可复用同一 Item。批准后出现冲突，父状态 `failed` 但决定与选择保留；无 Item 结果提交时允许“重新审核”。

文件系统不参与 SQLite 事务：提交前准备正式文件、回滚清理本次新文件、启动后清理崩溃孤儿；不能提交指向不存在文件的 Item。重试根据 hash 和 JSON 结果幂等。受保护预览 API 仅供 `ADMIN` 读取暂存文件；待审/批准未入库文件不得被普通缓存清理，终态文件另设保留期与空间告警。

## 6. API 设计（已注册；当前细节见服务端 API 文档）

- `POST /api/pixiv/artists`：`{artist_id, start_at}`，RFC 3339；在唯一扫描 Job 的 `payload.watches` 添加订阅，不新建 Job。`GET /api/pixiv/artists`、`GET /api/pixiv/artists/{id}` 组合 payload、对应 checkpoint 和按 `origin_key` 聚合的 Intake 计数；`PATCH /api/pixiv/artists/{id}` 只启停该画师，`POST /api/pixiv/artists/{id}/scan` 只把该画师提前到期。首期不编辑开始时间。
- `GET /api/intakes`：按来源 Job/状态分页，一行一个来源链接，返回媒体数、暂存/选中数量、结果 Item ID 列表；旧接口全量数组须替换。`GET /api/intakes/{id}` 返回各媒体状态与结果；`GET /api/intakes/{id}/media/{media_index}/preview` 鉴权预览。
- `POST /api/intakes/{id}/approve`：`{selected_media_indexes:[0,2],create_diff_group:true}`；`POST /api/intakes/{id}/reject`；`POST /api/intakes/{id}/reopen-review` 仅无结果 Item 的批准失败记录可用；`POST /api/intakes/{id}/retry` 只补未完成媒体或失败详情。

仅 `ADMIN` 可用，服务端校验 owner、状态、媒体集合和路径安全。路由、示例和当前实体文档已同步；具体请求与响应以 `server/src/main.rs`、`docs/server/api.md` 和 `activity-api/` 为准。

## 7. 验证与范围限制

自动化测试至少覆盖：旧 Intake 被丢弃但 Item/正式文件保留、新表唯一约束/JSON CHECK、**数百位画师仍只有一个 Pixiv 扫描 Job**、订阅重复创建/重启/并发编辑、运行中暂停不再入队、单画师失败不阻塞其他画师、按画师到期时间公平分批、完整扫描事务回滚、开始时间边界/同秒作品、媒体失败不重下成功媒体、JSON 版本竞争、默认全选/部分选择、单选不成组、同 hash 媒体、已有差分组/回收站冲突、批量入库与建组回滚、文件/DB 崩溃窗口、永久删除 Item 清理 JSON 引用、隐藏历史、权限/预览路径安全。先实测 Pixiv 发布时间和大画师完整列表；若不可靠就暂停实现，不用近似值上线。

仅按画师主页发现有天然限制：Pixiv 官方说明 URL 限定作品不会出现在主页，仅画师 ID 无法发现它们，见 [URL 限定说明](https://www.pixiv.help/hc/en-us/articles/900002308986-What-is-URL-restriction)。首期不追踪作品后续编辑，见 [作品编辑说明](https://www.pixiv.help/hc/en-us/articles/235645887-I-want-to-edit-a-work-I-posted-to-pixiv)。实施顺序：验证爬虫契约 → 破坏性重建通用 Intake → 扫描 Job/适配器 → 逐媒体暂存与审核 → 批量 Item/差分组事务 → Web 接入和端到端回归。`completed: false` 表示仍待完成登录态失效检测与完整上线验收。
