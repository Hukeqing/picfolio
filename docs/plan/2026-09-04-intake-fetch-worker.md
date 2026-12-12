---
name: Intake Fetch Worker and Destination-Based Archiving
status: in_progress
completeness: complete
completed: false
created: 2026-09-04
updated: 2026-10-17
---

# Intake Fetch Worker and Destination-Based Archiving

> 本文为旧版单媒体/插件输入设计。固定 `fetch_intake` Job 和 cache 暂存思想继续使用，但一个媒体一行、插件自动入库及入队立即唤醒已废弃。当前一条来源链接一行，完整暂存后人工选择部分媒体、可选差分组及 Tag，再由确认请求同步本地入库；解析/下载仍为每小时固定批次，迁移 0013 直接废弃旧 Intake 行。当前实现见 [Subscriptions And Intake](../server/subscriptions.md)，不要将下文旧流程作为兼容要求。

## 1. 背景与目标

当前 Browser Bridge 的图片导入是同步直写：扩展请求携带来源信息，服务端在同一 HTTP 请求中下载媒体、写入正式媒体目录并创建 `items` 记录。这不适合上游下载慢、临时失败、服务重启、多图作品和后续自动监听来源。

本方案将外部图片处理统一为持久化 Intake 队列，由启动时固定存在的 `fetch_intake` Job 消费。不同入口共用下载、重试、去重和元数据处理；下载完成后再根据该 Intake 的归档目的地决定自动创建正式 Item 或进入审核区。

目标：

- Browser Bridge、未来渠道输入和自动监听只负责创建 Intake，不直接创建 `items`。
- `fetch_intake` 是固定周期 Worker，而不是每个 Intake 一个 Job。
- 手动插件导入可自动入库；自动监听默认进入审核区。
- 暂存文件使用 `cache/intake-staging/`，但不得被普通缓存清理误删。
- 复用现有持久化 Job 的批次、租约、重试、重启恢复与可见进度能力。

非目标：

- 本期不实现完整审核 UI、Tag 映射、频道分发或自动 Pixiv 监听。
- 不在 Job payload、checkpoint、日志或 API 响应中保存设备 token、第三方 Cookie 或密码。
- 不让任意 URL 成为服务端下载目标；Provider URL 白名单继续由 crawler/Intake 层校验。

## 2. 总体链路

```text
Browser Bridge / Channel / Source Poller
  -> intakes (每张媒体一条记录，快速提交)
  -> wake fixed fetch_intake worker
  -> download + parse + hash to cache/intake-staging
  -> destination policy
      -> auto_import: create Item
      -> review: retain staged item for review
```

HTTP 入口只创建记录并返回 `202 Accepted`，包含 Intake 标识；不等待外部下载或正式入库完成。

## 3. 领域模型

使用单表 `intakes`。每个 Intake 代表一张外部媒体；不按 Pixiv 作品、帖子或消息聚合。

```text
id
owner_user_id
source_kind              browser_bridge / channel / source_poll
provider                 pixiv / future provider / null
trigger_type             manual / channel / scheduled
destination              auto_import / review
source_url               外部作品页或消息页 URL；最终 Item 的来源
external_post_id         可空；用于展示和自动监听去重
external_media_id        可空；平台媒体稳定标识
original_url             已校验的下载 URL
ordinal                  可空；多图作品中的页码，仅作元数据
staging_path
filename
mime_type
width
height
content_hash
item_id                  可空；自动入库成功后关联正式 Item
status                   queued / downloading / staged / review / importing / imported / duplicate / failed / rejected
metadata                 Provider 特有元数据 JSON
error                    脱敏且可面向用户展示的错误摘要
created_at
updated_at
```

`destination` 是服务端规则，不由扩展任意指定。初始规则：

| source_kind / trigger | destination |
| --- | --- |
| Browser Bridge 用户显式右键导入 | `auto_import` |
| 明确配置为自动入库的受信渠道 | `auto_import` |
| 自动监听来源 | `review` |
| 未配置策略的新来源 | `review` |

右键图片创建一条 Intake。未来作品页解析、多图和渠道消息也为每张媒体创建独立 Intake；它们可共享 `source_url` 和 `external_post_id`，但没有父子关系、没有批次状态。

必须建立媒体级幂等索引：自动监听使用 `(provider, external_post_id, external_media_id, destination)`；平台缺少媒体 ID 时使用规范化后的 `original_url`。手动右键可以允许用户重复提交，但 Job 层仍通过内容 hash 识别正式文件重复。

## 4. 文件暂存与清理

暂存目录：

```text
<storage.cache_dir>/intake-staging/<intake_id>/original
```

选择 `cache/intake-staging` 的原因是暂存文件不是正式媒体，且从源 URL 可重新抓取；但它不是普通缩略图缓存。

约束：

1. `queued`、`downloading`、`staged`、`review`、`importing` 状态的文件受到保护，常规缓存清理不得删除。
2. `imported`、`rejected`、`duplicate`、终态 `failed` 的文件按独立保留期清理。
3. 若受保护文件意外丢失，状态回退为可重试下载，不创建不完整 Item。
4. 开发环境的“重置系统”清空 cache 时同步清理 Intake 记录或明确标记其暂存文件缺失，不能留下伪 `staged` 状态。
5. 正式导入成功后，优先原子移动到正式数据目录；无法移动时复制并在事务完成后删除暂存副本。

## 5. `fetch_intake` 固定 Worker

现有 `generate_missing_snapshots` 已采用启动时 `ensure_*` 创建固定周期 Job 的模式。`fetch_intake` 按同一模式实现。

### 启动与调度

1. 服务启动时调用 `ensure_periodic_fetch_intake_job()`，通过稳定 Job ID `periodic-fetch-intake-0` 和 `INSERT OR IGNORE` 确保恰好一个固定任务存在。
2. 该 Job 的 `trigger_type` 为 `periodic`，由 `jobs.kinds.fetch_intake` 配置 `batch_size`、`max_batch_seconds` 和 `schedule_interval_seconds`；不进行 Intake 分片。
3. 创建 Intake 后显式唤醒现有 Worker；因此常见手动导入无需等待下一次周期。
4. 队列为空时 Handler 返回 `JobStep::Reschedule`；有剩余工作时按批次返回 `JobStep::Continue`。
5. Worker 领取记录时使用数据库条件更新，将 Intake 从 `queued` 原子转为 `downloading`，避免多个分片重复下载。

### Job payload 与 checkpoint

固定 Worker 的 payload 仅描述 shard，例如：

```json
{ "shard_index": 0, "shard_count": 2 }
```

checkpoint 只记录可恢复的 Intake 游标、计数和时间边界。不得保存设备 token、Cookie、认证状态或媒体二进制。

## 6. 单个 Intake 的处理

`FetchIntakeJobHandler` 对每个领取的 Intake 执行：

1. 读取 provider、已验证 `original_url` 和归档目的地。
2. 通过对应 crawler 下载指定媒体；crawler 只负责上游请求、解析和 URL 安全校验。
3. 下载到 staging 临时文件，校验大小和媒体类型，计算 hash，解析尺寸/时长。
4. 持久化 `staging_path`、hash、元数据，将 Intake 标记为 `staged`。
5. `destination = auto_import` 时调用专用 `ImportIntakeService`，复用现有 Item 文件分析、来源 URL、创建者和事务规则，完成后标记 `imported`。
6. `destination = review` 时标记为 `review`，保留暂存文件，不写入 `items`。
7. 可重试的网络、限流和临时上游错误交给现有 Job retry；不可重试的 URL、文件类型和解析错误标记该 Intake 为 `failed`。

媒体文件与来源 URL 的关系：`original_url` 只用于下载；`source_url` 是最终 Item 保存和向用户展示的外部页面来源。两者不能混淆。

## 7. Browser Bridge API 变化

现有：

```text
POST /api/browser-intake/pixiv?... -> { item_id }
```

目标：

```text
POST /api/browser-intake/pixiv?... -> 202 { intake_id, job_hint }
GET  /api/intakes/{id}             -> Intake 状态（设备 token 或所属管理员）
```

入口仍校验设备 Bearer token，并根据 token 决定 `owner_user_id`。Pixiv 页面与图片 URL 继续严格限制为 `https://www.pixiv.net/` 和 `https://i.pximg.net/`。设备 token 只用于创建 Intake，不传入 Job。

浏览器扩展收到 `202` 后显示“已加入导入队列”；若后续需要展示完成结果，可查询 Intake 状态或由 Picfolio 网页通知。

## 8. 状态机

```text
queued / retrying -> downloading -> staged
staged -> importing -> imported       (auto_import)
staged -> review                      (review)

下载失败先保留为 `retrying`，按退避时间重新领取；达到 `max_attempts` 后才进入 `failed`。管理员可将 `failed` 明确重置为 `queued`，因此不会因后续 Intake ID 已完成而遗忘较早的失败记录。

queued/downloading/staged/importing -> failed
staged -> duplicate
review -> rejected / importing
```

状态转换只能由 Service / Job Handler 执行。终态状态需要记录脱敏错误摘要、时间和必要的结果 ID；若自动入库成功，保存对应 `item_id`。

## 9. 实施顺序

1. 数据模型与迁移：创建 Intake 表、索引和枚举约束；更新数据模型文档。
2. `IntakeService`：创建 Browser Intake、来源策略解析、查询和状态转换。
3. staging 文件设施：基于 `AppConfig.cache_dir()` 的受保护 `intake-staging` 路径、原子写入和清理策略。
4. Job：实现 `FetchIntakeJobHandler`、启动时 ensure、配置和测试其 lease / retry / restart 行为。
5. 导入：提取 `ImportIntakeService`，将已 staged 的媒体写入正式 Item；确保 hash 去重和失败清理。
6. Browser Bridge：入口从同步导入改为创建 Intake 并返回 `202`；扩展更新成功与失败提示。
7. Web：添加 Intake 状态入口；首期至少能查看 queued / failed / review / imported，审核 UI 在后续阶段完成。
8. 运维：更新 `docs/server/api.md`、`docs/server/data-model.md`、`docs/server/architecture.md`、`docs/server/operations.md`、`activity-api/` 与配置示例。

## 10. 验收标准

- 右键 Pixiv 图片请求在不等待下载的情况下返回 `202` 与 Intake ID。
- 服务重启后，queued / retrying Intake 能由固定 Worker 继续处理。
- 同一自动监听媒体不会生成重复 Intake；重复媒体不会生成重复正式 Item。
- 手动 Browser Bridge Intake 下载成功后自动进入 `items`，来源 URL 为作品页面 URL。
- 自动监听 Intake 下载成功后只进入 `review`，不存在正式 `items` 记录。
- 上游下载失败可见、可重试，且不会留下半成品正式文件。
- 清理 cache 不会删除仍在审核或处理中的 staging 文件。
- Job payload、checkpoint、日志、API 响应和数据库错误字段中不含设备 token、Cookie 或平台密码。
