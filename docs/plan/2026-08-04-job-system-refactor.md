---
name: Background Job System Refactor
status: completed
completeness: complete
completed: true
created: 2026-08-04
updated: 2026-08-05
---

# Background Job System Refactor

本文记录的后台任务系统核心重构已经完成。下载图片和 Telegram 属于后续业务接入场景，接入时只需新增对应的 Trigger 和 JobHandler，不再改造任务基础设施。

当前实现细节以 [Server Operations](../server/operations.md)、[Server Architecture](../server/architecture.md) 和 [Server API](../server/api.md) 为准；本文的目标架构和接口草案保留作为设计记录，不代表尚未注册的 API 已经存在。

## 1. Background

当前服务端存在两套相互独立的后台执行机制：

- `TaskManager`：用于 Eagle 导入和不支持格式文件重新导入，任务状态保存在内存中。
- `ItemDerivativeWorker`：用于生成图片 snapshot 和 PSD cover，使用独立线程及固定容量队列，不提供统一任务查询能力。

未来还需要支持定时生成 snapshot、扫描网页地址下载图片、Telegram 机器人触发任务等场景。继续为每种来源增加独立实现会导致任务状态、取消、重试、并发和错误处理不一致。

## 2. Goals

- 使用一套统一的 Job 模型承载所有后台作业。
- 将任务来源与任务执行逻辑解耦。
- 支持 HTTP 手动触发、定时触发、系统触发和 Telegram 触发。
- 任务状态、进度、结果和错误持久化到 SQLite。
- 支持取消、超时、重试、崩溃恢复和任务幂等。
- 支持按任务类型控制并发和资源占用。
- 长任务以短批次运行并持久化 checkpoint，服务重启或 Worker 退出后可从最近 checkpoint 继续。
- 保留旧任务 API 的兼容层，降低前端迁移成本。

## 3. Non-goals

- 第一阶段不引入 Redis、RabbitMQ 或其他外部消息队列。
- 不把领域业务逻辑移动到 Worker 中；Worker 只负责调度和生命周期。
- 不让前端或 Telegram 处理任务内部的差分组、文件入库等业务规则。

## 4. Target Architecture

任务系统分为四层：

```text
Trigger -> JobService -> Queue/Repository -> Worker -> JobHandler -> Domain Service
```

### 4.1 Trigger

Trigger 只负责校验来源请求、构造 payload 和提交 Job，不直接执行耗时业务。

计划支持：

- `ManualTrigger`：HTTP API 或管理后台。
- `ScheduleTrigger`：定时器。
- `SystemTrigger`：服务启动或修复流程。
- `TelegramTrigger`：Telegram 消息和机器人命令。

### 4.2 JobService

JobService 负责：

- 创建 Job。
- 校验 Job 类型和 payload。
- 写入任务记录。
- 投递任务。
- 请求取消。
- 查询任务。
- 清理历史任务。

### 4.3 Worker

Worker 负责：

- 从持久化队列领取任务。
- 使用领取锁避免重复执行。
- 更新 `running`、`retrying`、`succeeded`、`failed` 等状态。
- 更新心跳和进度。
- 响应取消和超时。
- 根据错误类型决定重试或永久失败。

### 4.4 JobHandler

JobHandler 实现具体作业，但通过现有领域 Service 完成实际业务。

计划的任务类型：

```text
eagle_import
reimport_unsupported
generate_missing_snapshots
download_image
```

后续 Telegram 任务应根据实际业务拆成明确的任务类型，不建议使用一个包含大量分支的 `telegram_command`。

## 5. Data Model

建议新增 `jobs` 表：

| 字段 | 说明 |
| --- | --- |
| `id` | Job UUID |
| `kind` | 任务类型 |
| `status` | 当前状态 |
| `trigger_type` | 触发来源 |
| `payload` | JSON 参数 |
| `priority` | 优先级 |
| `progress_current` | 当前进度 |
| `progress_total` | 总进度 |
| `result` | 成功结果 |
| `error` | 最终错误 |
| `retry_count` | 已重试次数 |
| `max_retries` | 最大重试次数 |
| `scheduled_at` | 计划执行时间 |
| `started_at` | 开始时间 |
| `finished_at` | 完成时间 |
| `worker_id` | 当前 Worker |
| `heartbeat_at` | 最近心跳 |
| `checkpoint` | 可恢复执行位置和任务私有状态 |
| `parent_job_id` | 父任务 |
| `created_by` | 创建用户 |
| `created_at` | 创建时间 |

状态建议为：

```text
queued
running
retrying
succeeded
failed
cancel_requested
cancelled
```

`cancel_requested` 表示已发出取消请求，`cancelled` 表示执行器已经确认取消，避免把请求状态和最终结果混为一谈。

## 6. Resumable Batch Execution

后台任务不应依赖一个持续运行到结束的线程。统一采用固定时间或固定批量的短执行模型：

```text
Worker claims a due job
    -> execute one bounded batch
    -> persist checkpoint and progress
    -> completed: succeeded
       unfinished: queued / retrying
    -> next trigger continues from checkpoint
```

每个可续跑 Job 必须定义可序列化 checkpoint：

- Eagle 导入：当前扫描目录、文件游标、已处理文件 hash 或导入批次标识。
- 不支持格式重新导入：当前扫描路径和已经处理的文件路径。
- Snapshot：固定分片编号、分片总数和最后处理的 item ID。
- 网页下载：下载队列中的 URL、已完成 URL 和失败重试信息。

checkpoint 必须写入 `jobs.checkpoint`。每个批次完成后，在同一事务中更新 checkpoint、进度和已产生的业务结果。

Job Handler 至少支持以下执行结果：

```text
Continue  -> 保存 checkpoint，Job 回到 queued 并立即重新领取下一批
Complete  -> 保存结果，Job 变为 succeeded
Retry     -> 保存错误和退避时间，Job 变为 retrying
Cancel    -> Job 变为 cancelled
```

每类 Job 需要配置 `batch_size`、`max_batch_seconds` 或等效的单次运行上限。当前使用全局 `[jobs]` 默认值，并支持 `[jobs.kinds.<kind>]` 覆盖；达到上限后不得继续占用 Worker，必须返回 `Continue`。

周期任务在服务启动时以固定 ID 确保存在。一次扫描完成后返回 `Reschedule`，把自身写回 `queued` 并设置未来的 `scheduled_at`；不再依赖独立 Scheduler 线程，也不为每轮扫描创建新的临时 Job。每次领取受 `jobs.batch_size` 和 `jobs.max_batch_seconds` 双重限制，到达任一限制即写入 checkpoint 并重新排队。服务重启后，超过 lease 的 `running` Job 回退为 `queued`，从 checkpoint 继续；所有运行态写入都校验领取 lease，避免旧 worker 覆盖已回收 Job。

checkpoint 只能减少重复范围，不能替代幂等设计。入库、Tag 关系、下载记录和生成文件仍必须使用唯一约束、事务或原子重命名防止重复结果。

## 6. Reliability Rules

### 6.1 Persistence

当前内存 `HashMap` 应迁移到 SQLite。服务重启后：

- `queued` 任务继续等待执行。
- `running` 任务根据心跳和租约判断是否需要恢复或标记失败。
- 已完成任务保留结果，直到清理策略删除。

### 6.2 Claiming and Lease

Worker 必须在事务内领取任务并写入 `worker_id`、`started_at` 和租约时间。Worker 崩溃后，超过租约且没有心跳的任务可以重新入队。

### 6.3 Retry

错误需要区分：

- `Retryable`：网络暂时失败、外部服务限流等。
- `Permanent`：参数错误、文件格式不支持等。
- `Cancelled`：收到取消请求。

默认策略：

- Eagle 导入：默认不自动重试，避免重复入库。
- Snapshot：允许有限次数重试。
- 网页下载：网络错误使用指数退避。

### 6.4 Idempotency

- Eagle 导入：按文件路径或内容 hash 防止重复导入。
- Snapshot：目标文件有效时跳过生成。
- 网页下载：按 URL、内容 hash 或目标路径去重。
- Telegram：使用消息更新 ID 防止重复提交。

### 6.5 Concurrency

任务类型应有独立并发策略：

- Eagle 导入：同一时间只允许一个。
- Snapshot：有限并发。
- 网页下载：限制并发数和带宽。
- Telegram 接收：快速入队，不阻塞消息处理。

可使用 `resource_key` 或任务类型级别的并发信号量实现。

## 7. API Design

### 7.1 Common Job Response

所有创建任务的接口统一返回 Job 标识，不等待耗时操作完成：

```json
{
  "job_id": "018f5c7e-7d7b-7b3c-9d31-2f5d5f1f2a10",
  "status": "queued"
}
```

Job 详情统一返回：

```json
{
  "id": "018f5c7e-7d7b-7b3c-9d31-2f5d5f1f2a10",
  "kind": "eagle_import",
  "status": "running",
  "trigger_type": "manual",
  "progress": {
    "current": 120,
    "total": 500,
    "message": "Importing items"
  },
  "result": null,
  "error": null,
  "retry_count": 0,
  "created_at": 1785724800,
  "started_at": 1785724810,
  "finished_at": null
}
```

时间字段继续使用服务端现有的 Unix timestamp 约定。`payload` 默认不返回给普通用户，避免泄露本地路径、机器人凭据或其他敏感参数；管理员调试接口可按权限单独返回脱敏后的参数。

### 7.2 Job Query API

新增统一任务查询接口：

```http
GET /api/jobs
```

建议查询参数：

```text
status=queued,running
kind=eagle_import
trigger_type=manual
page=1
page_size=50
```

响应：

```json
{
  "items": [],
  "page": 1,
  "page_size": 50,
  "total": 0
}
```

```http
GET /api/jobs/{id}
```

返回单个 Job 详情。不存在时返回 `404`，ID 格式错误时返回 `400`。

### 7.3 Job Lifecycle API

请求取消：

```http
POST /api/jobs/{id}/cancel
```

成功返回最新任务状态：

```json
{
  "job_id": "018f5c7e-7d7b-7b3c-9d31-2f5d5f1f2a10",
  "status": "cancel_requested"
}
```

任务已经完成时不应改变结果，返回当前最终状态；任务不存在返回 `404`。

删除任务记录：

```http
DELETE /api/jobs/{id}
```

只允许删除 `succeeded`、`failed` 或 `cancelled` 任务。运行中任务必须先取消，避免删除仍被 Worker 使用的记录。成功返回 `204 No Content`。

### 7.4 Manual Trigger APIs

Eagle 导入：

```http
POST /api/import/eagle
Content-Type: application/json
```

```json
{
  "root_dir": "/path/to/eagle",
  "folder_prefix": "Images",
  "skip_tag_import": false
}
```

服务端校验路径和权限后创建 `eagle_import` Job，返回 `202 Accepted` 和通用创建响应。

不支持格式重新导入：

```http
POST /api/import/unsupported
Content-Type: application/json
```

```json
{
  "year": 2026,
  "month": 8,
  "day": 4
}
```

`month` 和 `day` 仍遵循现有校验规则。服务端创建 `reimport_unsupported` Job，不在请求线程执行扫描和入库。

两类手动导入接口当前均要求管理员权限。

### 7.5 Scheduled Trigger API

第一阶段定时任务建议由服务端配置驱动，不开放普通用户创建任意调度规则。管理员可通过配置或管理接口维护已知计划：

```http
GET /api/admin/job-schedules
PUT /api/admin/job-schedules/{kind}
```

示例配置：

```json
{
  "enabled": true,
  "interval_seconds": 600,
  "max_concurrency": 2
}
```

上述 `job-schedules` API 仍是设计草案，当前代码不注册该路由。当前周期配置使用 `config.toml` 的 `[jobs.kinds.generate_missing_snapshots]`，包括 `shard_count` 和 `schedule_interval_seconds`。

缩略图使用 `generate_missing_snapshots` 固定周期 Job：服务启动时按 `[jobs.kinds.generate_missing_snapshots].shard_count` 创建分片，未配置时回退到 `jobs.worker_concurrency`；每个分片按 `item_id % shard_count` 分页读取候选图片，并以 snapshot 文件是否存在为唯一依据生成缺失缩略图。每次最多处理配置的 `batch_size` 个 item，完成后按 kind 配置的 `schedule_interval_seconds` 设置下一次 `scheduled_at`，当前配置为 600 秒，不创建子 Job，也不存在独立 Scheduler 线程。服务重启时保留 `last_item_id`，仅重置 `processed/total` 统计。

### 7.6 Download and Telegram APIs

网页地址下载应提供领域触发接口：

```http
POST /api/item/download
Content-Type: application/json
```

```json
{
  "url": "https://example.com/image.jpg",
  "final_tag_ids": [7, 8]
}
```

接口创建 `download_image` Job，下载完成后由 Handler 调用现有 Item 入库流程；缺失缩略图由固定的 `generate_missing_snapshots` 周期 Job 在后续扫描中处理。

Telegram 不应直接暴露内部 Job API。机器人接收到消息后应经过：

```text
Telegram webhook -> 身份映射和权限校验 -> JobService.submit -> 回复 job_id
```

Telegram webhook 的具体 URL、签名校验和用户绑定方式在 Telegram 功能确定后单独设计；本方案只规定其必须使用 JobService。

### 7.7 Compatibility APIs

当前接口与目标接口的对应关系：

| 当前接口 | 目标处理 | 迁移策略 |
| --- | --- | --- |
| `GET /api/task/list` | `GET /api/jobs` | 保留兼容层，内部查询 JobRepository |
| `POST /api/task/{id}/kill` | `POST /api/jobs/{id}/cancel` | 保留兼容层，响应转换为旧格式 |
| `POST /api/task/{id}/clear` | `DELETE /api/jobs/{id}` | 保留兼容层，限制已完成任务 |
| `POST /api/task/import/eagle/do` | `POST /api/import/eagle` | 保留旧路由，改为提交 `eagle_import` Job |
| `POST /api/task/import/unsupported/do` | `POST /api/import/unsupported` | 保留旧路由，改为提交 `reimport_unsupported` Job |
| 内部 `ItemDerivativeWorker` | `generate_missing_snapshots` 周期 Job | 不提供旧内部 API，直接替换实现 |

兼容期内，旧接口可以继续返回 `task_id`，但新接口只返回 `job_id`。两者都指向同一条 Job 记录时，服务端应明确转换字段，避免前端同时维护两种任务模型。

旧接口完成迁移后应标记为 deprecated，并在 `activity-api` 中同步更新为新接口示例。

## 8. Interface and Module Changes

服务端预计修改：

- `server/src/task/mod.rs`：拆分或替换为 `server/src/job/`，不再以进程内 `HashMap` 作为任务事实来源。
- `server/src/handlers/task.rs`：改为兼容 Handler，新增 Job 查询和生命周期 Handler。
- `server/src/handlers/import.rs`：导入执行接口改为创建 Job；检查接口保持同步预检语义。
- `server/src/service/item_derivative_worker.rs`：移除独立队列，改为 Job Handler 或 JobService 的唯一入队入口。
- `server/src/service/item_service.rs`：访问缺失缩略图时降级返回原图；周期 Job 负责扫描和生成。
- `server/src/main.rs`：注册 `/api/jobs/*`、新的领域触发路由及兼容路由。
- 数据库建表和迁移：新增 `jobs`、必要的索引和调度配置表。

接口文档和示例预计修改：

- `activity-api/import.http`：新增 `/api/import/*`、`/api/jobs/*` 示例，旧 `/api/task/*` 标记兼容。
- `docs/server/api.md`：更新路由、权限、请求响应和状态码。
- `docs/server/data-model.md`：增加 jobs 表、索引、租约和清理策略。
- `docs/server/architecture.md`：增加 Trigger、JobService、Worker、Handler 分层。
- `docs/server/operations.md`：增加 Worker 数量、任务保留时间、重试和失败恢复配置。
- `docs/common/README.md`：补充前后端共用的 Job 状态和 API 响应约定。

前端预计修改：

- 统一使用 `job_id` 和 `/api/jobs` 查询任务。
- 将轮询逻辑从旧 `/api/task/list` 迁移到按 Job 查询或分页查询。
- 根据 `status`、`progress`、`result` 和 `error` 展示任务状态。
- 取消操作改用 `/api/jobs/{id}/cancel`。
- 不在前端区分 HTTP、定时器和 Telegram 任务来源，只根据 `kind` 和权限展示任务。

## 9. Migration Plan

1. 新增 `job` 模块和统一类型：`JobRecord`、`JobStatus`、`JobKind`、`JobContext`。
2. 新增 SQLite jobs 表、索引和迁移逻辑。
3. 将 `TaskManager` 的创建、查询、取消和清理能力迁移到 `JobService`。
4. 将 Eagle 导入和不支持格式重新导入改为 JobHandler。
5. 实现统一 Worker、领取锁、心跳、取消、超时和重试。
6. 将 `ItemDerivativeWorker` 改造为 `generate_missing_snapshots` 固定周期 JobHandler，按稳定分片执行。
7. 不引入独立 Scheduler；周期 Job 通过 `scheduled_at` 自行等待和续跑。
8. 增加网页下载 JobHandler。
9. 增加 Telegram Trigger，并通过权限和幂等校验后提交 Job。
10. 更新 `activity-api`、服务端文档和前端任务查询逻辑。
11. 保留旧 API 兼容期，完成迁移后再删除旧路由。

## 10. Acceptance Criteria

- 服务重启后，已持久化的排队任务不会静默丢失。
- 同一 Job 不会被两个 Worker 同时执行。
- 任务可以查询进度、结果和错误。
- 可取消的任务能区分“请求取消”和“已取消”。
- 可重试任务只对可重试错误执行重试。
- Eagle 导入、Snapshot 生成和网页下载共用同一套 Job 生命周期。
- HTTP、定时器和 Telegram 只负责提交任务，不直接执行耗时业务。
- 任务类型可以单独配置并发、重试和幂等策略。
- 相关 API、数据库文档和 `activity-api` 示例保持同步。

## 11. Current Implementation Boundary

本方案完成前，当前实现仍以以下文件为准：

- `server/src/task/mod.rs`
- `server/src/handlers/task.rs`
- `server/src/service/item_derivative_worker.rs`
- `server/src/service/item_service.rs`

实施过程中不得仅修改设计文档后宣称任务系统已经完成。每个迁移阶段都需要同步更新当前实现文档和验证命令。
