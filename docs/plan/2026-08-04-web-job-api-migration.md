---
name: Web Job API Migration
status: completed
completeness: complete
completed: true
created: 2026-08-04
updated: 2026-08-08
---

# Web Job API Migration

本文记录 `web/` 前端对后台 Job API 的已完成适配，不记录服务端实现细节。前端已切换到 `/api/jobs/*` 与 `/api/import/*`，服务端暂时保留旧接口兼容层。

## 1. Scope

前端需要适配以下新接口：

| 用途 | 方法 | 路径 |
| --- | --- | --- |
| Eagle 导入 | `POST` | `/api/import/eagle` |
| 不支持格式重导 | `POST` | `/api/import/unsupported` |
| 任务列表 | `GET` | `/api/jobs` |
| 任务详情 | `GET` | `/api/jobs/{id}` |
| 请求取消 | `POST` | `/api/jobs/{id}/cancel` |
| 删除任务 | `DELETE` | `/api/jobs/{id}` |

本方案不负责：

- SQLite `jobs` 表和迁移。
- Worker、JobService、JobHandler 和基于 `scheduled_at` 的动态领取机制；当前没有独立 scheduler 线程。
- 旧 `/api/task/*` 兼容路由的服务端实现。
- 服务端权限、重试、租约和幂等规则。

## 2. Response Contracts

任务创建接口返回：

```json
{
  "job_id": "uuid",
  "status": "queued"
}
```

任务详情使用以下字段：

```json
{
  "id": "uuid",
  "kind": "eagle_import",
  "status": "running",
  "trigger_type": "manual",
  "params": {
    "root_dir": "/library",
    "skip_tag_import": false
  },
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

任务列表返回分页对象：

```json
{
  "items": [],
  "page": 1,
  "page_size": 50,
  "total": 0
}
```

前端不依赖原始 `payload`。仅 `ADMIN` 可访问的 Job 接口返回移除内部 `creator` 字段后的 `params`，供任务详情展示；不得在其中加入凭据等秘密信息。

## 3. Frontend Changes

### 3.1 API calls

修改 [`web/src/pages/home/index.tsx`](../../web/src/pages/home/index.tsx)：

- Eagle 导入改用 `/api/import/eagle`，读取 `job_id`。
- 不支持格式重导改用 `/api/import/unsupported`，读取 `job_id`。
- 任务列表改用 `/api/jobs`，解析分页响应的 `items`。
- 取消改用 `POST /api/jobs/{id}/cancel`。
- 清理改用 `DELETE /api/jobs/{id}`，只对最终状态任务展示。
- 任务详情需要时使用 `/api/jobs/{id}`，不从列表响应推断缺失字段。

### 3.2 Types

修改 [`web/src/pages/home/types.ts`](../../web/src/pages/home/types.ts)：

- `TaskInfo` 重命名为 `JobInfo`，或增加兼容别名后逐步迁移。
- `id` 使用字符串 UUID。
- 增加 `trigger_type` 和 `retry_count`。
- 增加服务端脱敏后的 `params`，任务详情不得读取原始 `payload`。
- 支持状态：`queued`、`running`、`retrying`、`succeeded`、`failed`、`cancel_requested`、`cancelled`。
- 保留 `progress.current`、`progress.total`、`progress.message`。
- 增加 `JobListResponse` 表示分页列表。

### 3.3 Task settings UI

修改 [`web/src/pages/home/sections/SettingsSection.tsx`](../../web/src/pages/home/sections/SettingsSection.tsx)：

- 将文案从“任务”逐步调整为“后台作业”或继续使用用户可理解的“任务”。
- `cancel_requested` 显示为“取消中”，`cancelled` 显示为“已取消”。
- `retrying` 显示当前重试状态和重试次数。
- 运行中及取消中的 Job 不显示删除操作。
- 成功、失败和已取消的 Job 显示删除操作。
- `generate_missing_snapshots` 属于系统维护 Job，只展示详情，不提供取消或删除操作。
- 保持 Eagle 导入和不支持格式重导的结果详情展示。

### 3.4 Polling and refresh

- 设置页打开时请求 `/api/jobs?page=1&page_size=50`。
- 存在 `queued`、`running`、`retrying` 或 `cancel_requested` Job 时按固定间隔刷新。
- 没有活动 Job 时停止轮询，避免后台产生无意义请求。
- 取消或删除成功后立即刷新列表和当前详情。
- 列表响应异常时保留错误提示，不清空已有任务数据。

### 3.5 Formatting

修改 [`web/src/pages/home/utils.ts`](../../web/src/pages/home/utils.ts)：

- 增加 `reimport_unsupported` 的显示名称。
- 增加全部 Job 状态的显示名称。
- UUID 作为任务稳定 key，不使用数组索引覆盖真实 ID。
- Unix timestamp 继续按服务端约定格式化。

## 4. Migration Rules

1. 后端新接口和 `activity-api` 示例可用后，前端再切换路径。
2. 前端不同时维护新旧两套业务逻辑；兼容期只允许在 API 层做路径和响应转换。
3. 在确认新接口稳定前，不删除当前旧接口调用的兼容代码。
4. 不在前端实现 Job 重试、取消确认、超时、租约或幂等判断。
5. 不根据 `trigger_type` 分叉业务行为，只用于展示和筛选。

## 5. Validation

完成迁移后至少验证：

- Eagle 导入和不支持格式重导均返回 `job_id` 并出现在任务列表。
- 分页任务列表能正确显示 `items`、总数和活动状态。
- 任务从 `queued` 到最终状态的刷新过程正常。
- 取消操作显示 `cancel_requested`，最终更新为 `cancelled` 或服务端返回的最终状态。
- 已完成任务可以删除，活动任务不能删除。
- 任务详情包含结果和错误时，设置页能正确展示。
- 刷新页面或重新进入设置页后，已持久化任务仍能显示。

## 6. Dependency Boundary

本方案依赖后端提供以下稳定契约：

- 新接口已注册并在鉴权规则下可访问。
- `activity-api/import.http` 已包含新接口示例。
- `docs/server/api.md` 已记录实际响应和状态码。
- 旧接口兼容期和废弃时间已明确。

上述依赖已满足，前端已完成迁移；后续接口变更仍需同步更新本方案和 Web 实现。
