# Server API Reference

## 通用约定

API 前缀、字段命名、ID、会话、时间和前后端共享响应约定见 [Common Project Knowledge](../common/README.md)。以下内容只记录服务端实际注册的路由和实现细节。

各角色可用的接口及资源归属限制见 [角色权限表](./permissions.md)。

- Base URL：`http://127.0.0.1:4510`
- 需要登录的接口通过 Cookie `session-id` 鉴权。
- 成功的无内容修改接口返回 `200 OK` 且响应体为空。
- JSON 错误由 HTTP 状态码和错误文本表示。
- `401`：未登录；`403`：权限不足；`400`：参数或资源错误；`404`：资源或 API 路由不存在；`409`：状态、重复订阅、分组或入库冲突；`429`：并发资源暂时不可用；`500`：内部错误；`502`：文件、外部请求或派生媒体处理失败。

## 用户与权限

### `POST /api/user/login`

匿名可访问。请求体：

```json
{ "username": "admin", "password": "REPLACE_LOCALLY" }
```

成功后设置 `session-id` Cookie，并返回 `username`、`role`、`menu`、`allowed_actions`。响应中的 `role` 使用 `ADMIN`、`MANAGER`、`USER`、`VISITOR` 等枚举字符串；用户角色修改接口仍接收对应的整数值。

### `GET /api/user/check`

返回当前用户的 `username`、`role`、`menu` 和 `allowed_actions`。

账号级 `allowed_actions` 使用 snake_case 字符串；具体角色映射及媒体、绑定级动作见 [前端动作提示](./permissions.md#前端动作提示)。

### `POST /api/user/register`

仅 `ADMIN`。创建用户。用户名会去除首尾空白且不能为空，密码不能为空。

### `PUT /api/user/password`

`ADMIN` 可修改任意用户密码；非 `ADMIN` 只能修改自身，并必须提供旧密码。新密码不能为空。

### `PUT /api/user/role`

仅 `ADMIN`。修改用户角色。

### `PUT /api/user/username`

仅 `ADMIN`，其他角色不能修改自己或他人的用户名。请求 `{ "username": "current_name", "new_username": "new_name" }`，成功返回 `{ "username": "new_name" }`。目标按原用户名查找；输入去首尾空白，新用户名为 1–64 个 Unicode 字符且不能含控制字符。缺失目标/非法输入返回 400，已占用名称返回 409；事务内检查唯一性并更新。大小写保持 SQLite 现有精确比较规则。

只更新用户名，保留用户 ID、角色、密码、会话、创作者关联及订阅/凭据；旧名不再用于登录，已有会话后续请求读取新用户名。管理员修改自己后前端更新当前用户显示，其他已登录窗口通过后续 `/api/user/check`/刷新看到新名。登录和 check 响应仅为 ADMIN 增加 `update_username`。空用户库首次启动时创建 ID 为 1 的管理员。改名后重启保留该账号。首次启动与旧默认密码升级见 [运维说明](./operations.md#管理员初始化)。

## Item 接口

### `POST /api/item/daily-added`

`VISITOR` 及以上。请求 `{"boundaries":[1735689600,1735776000,1735862400]}`，为连续本地日期的零点 Unix 秒边界；传入 2–367 个递增边界，相邻间隔 20–28 小时以支持夏令时。返回按相邻半开区间排列的整数数组，如 `[3,0]`。统计全库当前未删除的图片 Item，包含差分组成员，不含视频；软删除减少计数，恢复后重新计入原入库日。迁移前图片的入库日期使用创建时间估算，迁移后以真实插入时间为准；重复引用已有图片不会新增一条记录。

### `POST /api/item`

`MANAGER` 及以上。请求体为原始文件二进制。

### `GET /api/item/list`

`VISITOR` 及以上。分页查询媒体，只返回普通图片和差分组首图。支持 `page`、`page_size`、`order`、`file_type`、`file_kind`、`tag_ids`、`start_time`、`end_time` 查询参数。未知格式（`file_type=0`）属于未知类别，不会被图片类别筛选命中。

### `GET /api/item/{id}`

`VISITOR` 及以上。返回单个 item 和 `diff_items`。

### `PUT /api/item/{id}`

`MANAGER` 及以上。修改 item 名称，请求体为 `{ "name": "..." }`。

### `DELETE /api/item/{id}`

`MANAGER` 及以上。将 item 移入回收站，并维护差分组。原始文件、快照、cover、图片 Tag 关系和 Intake 关联都会保留；普通 Item、媒体文件和图片 Tag 接口不再返回该项目。

### `GET /api/item/trash`

`MANAGER` 及以上。返回当前所有回收站项目，按删除时间倒序。每条记录包含正常 Item 展示字段，以及 `deleted_at` 和可为空的 `deleted_by`。

### `GET /api/item/trash/{id}/preview`

仅 `ADMIN` 和 `MANAGER` 可访问已软删除的图片或视频。图片默认返回已有缩略图；缺失时使用已有 PSD 封面或原文件。传入 `full=true` 时返回详情预览文件，优先使用已有 PSD 封面。视频返回原文件。读取不生成派生文件，响应禁止缓存。活动、已彻底删除的条目、不支持的格式或缺失文件返回 404。

### `POST /api/item/{id}/restore`

`MANAGER` 及以上。恢复回收站中的 item，并保留原 ID、文件、Tag 与 Intake 关联。恢复后不会自动重建此前的差分组关系。

### `DELETE /api/item/{id}/purge`

`MANAGER` 及以上。永久删除回收站中的 item；删除图片 Tag 关系与原始文件、快照、cover，并将引用它的 Intake `item_id` 置空。该操作不可恢复。

### `PUT /api/item/{id}/source-url`

`MANAGER` 及以上。请求体：

```json
{ "source_url": [{ "url": "https://example.com/a.png" }] }
```

### `GET /api/item/detail/{id}`

`VISITOR` 及以上。返回媒体展示文件；PSD 等类型可能按需生成并返回 cover。

### `GET /api/item/download/{id}`

`VISITOR` 及以上。返回原始文件并设置下载响应头。

### `GET /api/item/snapshot/{id}`

`VISITOR` 及以上。返回图片快照，缺失时回退原图。快照由后台任务生成。

### `PUT /api/item/merge`

`MANAGER` 及以上。请求 `{ "target_item_id": 12, "item_ids": [12, 13, 18] }`；去重后至少两张活动图片，保留目标必须在集合内。返回空响应。

服务端在 IMMEDIATE 事务内读取所有所选图片，将未删除 Tag 按 ID 求并集、来源链接去首尾空白后按完整字符串精确去重（保留目标链接优先），再将其余所选图片软删除到回收站，记录操作人。保留图片继续使用原文件、hash、名称及其他元信息；源图片的文件、Tag/来源和 Intake 引用随回收站保留，可恢复。恢复源图片不会撤销已汇入目标的标签或链接。

仅处理 `item_ids` 明确选择的图片，不自动展开差分组。服务端复用软删除规则维护各组首图，未选成员保留，组不足两张时解散；保留图片所得 Tag 按既有约定追加到它当前组的全部活动成员，链接仅汇入保留图片。来源已删除、缺失、非图片或保留目标非法时返回 400；数据库失败时标签、链接、删除和分组调整全部回滚，不允许部分合并。重复提交遇到源图片已入回收站会拒绝，不自动恢复。

## 差分组接口

以下接口均要求 `MANAGER` 及以上：

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| `PUT` | `/api/diff-group/create` | 创建差分组，至少两张图片，首图必须在成员列表中 |
| `PUT` | `/api/diff-group/merge` | 合并至少两个差分组及可选普通图片，共同首图必须是所选组的现有首图 |
| `PUT` | `/api/diff-group/assign/{id}` | 将单张未分组图片加入指定首图的分组 |
| `DELETE` | `/api/diff-group/remove/{id}` | 移出图片；移出首图时可能重选首图或解散 |
| `DELETE` | `/api/diff-group/dissolve/{id}` | 解散整个差分组并返回被解散项目列表 |
| `PUT` | `/api/diff-group/{id}/order` | 管理员或管理者调整组内顺序，路径 ID 为首图。提交 `expected_item_ids`（读取时的完整顺序）和 `item_ids`（目标顺序）。首图须在首位且成员集合完整无重复，否则返回 400；当前顺序或成员已变返回 409。成功返回空响应 |
| `PUT` | `/api/diff-group/change/{id}/cover` | 切换差分组首图 |

`PUT /api/diff-group/create` 可附带 `X-Picfolio-Trace-Id` 作为诊断关联 ID；不提供时服务端生成。响应格式不变。服务端日志按该 ID 记录请求的 `item_ids`、提交后实际成员及失败原因，便于区分请求遗漏与持久化问题。

### `PUT /api/diff-group/merge`

`MANAGER` 及以上。请求 `{ "cover_item_id": 10, "group_cover_ids": [10, 20], "item_ids": [30] }`。`group_cover_ids` 去重后至少两个，`cover_item_id` 必须在其中；`item_ids` 可省略或为空，只允许未分组的活动图片。服务端在 IMMEDIATE 事务内验证所有目标、展开各组全部活动成员，再统一指向共同首图，成功返回空响应。普通图片可一并加入；旧首图成为成员。目标不再是首图、组已失效或普通图片已被分组返回 409；缺失/非图片或非法首图选择返回 400。任何失败均不部分写入；前端不能自行展开成员或分次移组。

## 图片 Tag 接口

### `GET /api/item/{id}/tags`

`VISITOR` 及以上。返回单个图片的 Tag 数组。

### `POST /api/item/tags/batch/list`

`VISITOR` 及以上。请求体：

```json
{ "item_ids": [12, 13, 18] }
```

响应为每个 item 独立的结果，顺序与请求保持一致：

```json
[
  { "item_id": 12, "tags": [] },
  { "item_id": 13, "tags": [] }
]
```

### `PUT /api/item/tags/batch`

`USER` 及以上。请求体：

```json
{
  "item_ids": [12, 13, 18],
  "final_tag_ids": [7, 8, 9]
}
```

处理规则：

- 先计算目标图片当前共有的 Tag。
- 公共 Tag 不在 `final_tag_ids` 中时，从所有目标图片删除。
- `final_tag_ids` 中不在公共 Tag 时，添加到所有目标图片。
- 只存在于部分图片的 Tag 不会删除。
- 差分组图片会同步到同组所有项目。
- 请求中同时出现同一差分组的多个成员时，该组只处理一次。
- 单个 item 也可调用。
- `final_tag_ids` 可以为空，表示移除目标图片当前共有的全部 Tag。

接口成功返回空响应。旧的 `PUT /api/item/{id}/tags/{tag_id}` 和 `DELETE /api/item/{id}/tags/{tag_id}` 不再注册。

`USER` 可添加现有标签，只能移除自己创建的绑定。移除操作包含差分组同步涉及的所有绑定；任一条归属其他用户，整笔请求返回 `403` 并回滚，包含同一请求中的添加操作。`ADMIN` 和 `MANAGER` 可以移除任意绑定。

## Tag 本身接口

### `GET /api/tag/list`

封面通过独立的 `POST /api/tag/covers` 读取，避免缓存的标签树因图片关系变化而过期：请求 `{"tag_ids":[1,2]}`（最多 1000 个），返回 `[{"tag_id":1,"item_id":42,"manual":true}]`；有效手动封面优先；自动封面从标签自身和所有活动后代的关联图片中，按创建时间和 ID 倒序取最新一张。子标签的手动设置只作用于它自己。无有效图片时 `item_id` 为 null。VISITOR 及以上可读取。`PUT /api/tag/{id}/cover` 接受必须提供的 `item_id`（整数或 null），null 恢复自动封面；非空值须为该标签直接关联的活动图片。仅管理员、管理者或标签创建者可修改。封面图片使用现有 `/api/item/snapshot/{id}`。

`VISITOR` 及以上。返回未软删除的树形 Tag，每个节点包含 `aliases: string[]`，无别名为 `[]`。图片 Tag 查询同样返回别名。

### `POST /api/tag/add`

`USER` 及以上。请求体：`{ "name": "TagName", "parent_id": null, "aliases": [] }`。`aliases` 可省略；新建默认空数组，恢复同名已删除标签时省略则保留原别名，显式 `[]` 清空。父级必须存在且未删除；Tag 名称全局唯一。若同名 Tag 已软删除，则复用该记录并更新为本次请求的父级和创建者。

### `PUT /api/tag/parents/batch`

`USER` 及以上。请求 `{ "tag_ids": [7,8], "parent_id": 3 }`；`parent_id` 必填，显式 `null` 表示移到顶层。选择 1–1000 个不同的正整数 ID，重复 ID 去重。ADMIN/MANAGER 可操作全部标签，USER 只能操作自己创建的标签。

服务端在同一事务内检查所有标签及新上级存在且未删除、每个目标的权限及原树层级，禁止使用任一目标本身或其后代作为上级；任一失败整批回滚。所选标签均直接成为新上级的子节点；未选子标签保持原关联并随原标签移动。只修改父级和更新时间，保留名称、别名与图片绑定，成功后清除标签树缓存。

### `PUT /api/tag/merge`

`USER` 及以上。请求 `{ "tag_ids": [7,8], "target_tag_id": 7 }`，选择 2–1000 个不同的活动标签，目标必须属于所选集合，重复 ID 去重。ADMIN/MANAGER 可合并全部标签；USER 必须是全部所选标签（包括目标）的创建者，否则整批 403。

同一 IMMEDIATE 事务内将其他所选主名称和全部别名合并为目标别名（去除首尾空白、精确去重，排除目标主名称，合计不超过 100 个，每项最多 200 字）、迁移全部图片绑定（包括回收站项目，重复绑定仅保留一份）、迁移未合并子标签、软删除其他所选标签并清理它们的旧图片绑定。目标 ID、主名称、创建者不变，来源主名称转为目标别名。来源行以 `merged_into_id` 标记合并去向，合并来源的已删除名称不再阻止别名校验；普通软删除名称同样可用作别名。目标可把自己的合并来源旧名提升为主名称，活动名称仍唯一。目标上级通常保留；若目标位于来源标签子树内，先提升到最高被合并祖先的原上级，再迁移子标签以避免循环。

已保存的 Intake `selected_tag_ids` 中来源 ID 同步替换为目标并去重，保留其他导入选项、更新 state_version，避免已批准重试引用失效标签。任一目标无效、权限不足、别名超限或写入失败，所有修改回滚；成功后清除标签树缓存，空响应 200。迁移 `0018_tag_merge_target` 增加合并来源标记，重启自动应用。

### `PUT /api/tag/{id}`

`ADMIN`/`MANAGER` 或创建者本人。请求为 `{ "name": "TagName", "parent_id": null, "aliases": ["別名"], "expected": {"name":"TagName", "parent_id":null, "aliases":[]} }`，完整定义和 expected 三字段均必填。事务内校验原定义一致、父级合法、主名称唯一及名称/别名互斥，再原子保存；并发修改返回 409，任一失败不修改任何字段。

### `POST /api/tag/{id}/aliases`

权限同编辑。请求 `{ "alias": "別名" }`；读取最新定义并原子追加，不覆盖其他字段。同标签已拥有该词（含自身主名称）时幂等成功；允许其他标签共享此别名，但不能与其他标签主名称重名。

### `POST /api/tag/match`

`VISITOR` 及以上。请求 `{ "terms": ["TagName", "別名"] }`，最多 100 项，每项去空白后非空且不超过 200 字符。只去除首尾空格，随后精确匹配活动标签名称和别名，保留大小写、全半角和内部空格。响应为与输入顺序一致的数组：

```json
[{"term":"別名","status":"matched","candidates":[{"id":1,"name":"TagName","matched_by":"alias"},{"id":2,"name":"AnotherTag","matched_by":"alias"}]}]
```

状态为 `matched`（至少一个候选，包含一对多）或 `unmatched`（candidates 为空），不再返回 `ambiguous`。主名称和别名命中合并返回，不因主名称命中排除其他别名命中；候选按 Tag ID 去重，`matched_by` 为 `name` 或 `alias`。重复输入保留位置。前端模糊/拼音搜索不能替代此精确匹配 API。

别名最多 100 个、每项 1–200 字符；去首尾空格、去重且不保留与自身名称相同的项，非法输入 400。允许跨标签别名重复，但别名与其他活动标签的主名称重名返回 400；正式名称与其他现存或普通软删除标签同名仍沿用 400；合并目标可将指向自身的已合并来源旧名提升为主名称。软删除标签不参与匹配，恢复后重新参与；expected 不一致仍返回 409。所有 Tag 定义接口不直接修改图片绑定。

### `POST /api/tag/delete/{id}`

`ADMIN`/`MANAGER` 或创建者本人。软删除 Tag。

## Job 与导入接口

### Persistent Jobs

服务端使用 SQLite 持久化 Job，Eagle 导入按固定批次执行并通过 checkpoint 续跑。创建 Eagle Job 前仅校验根目录、`metadata.json` 和 `images` 目录可读，不枚举库内图片；结构或权限不符合要求时直接返回 `400`，不会创建失败 Job：

| 方法 | 路径 | 权限 | 说明 |
| --- | --- | --- | --- |
| `POST` | `/api/import/eagle` | `ADMIN` | 创建可续跑 Eagle 导入 Job |
| `POST` | `/api/import/unsupported` | `ADMIN` | 创建可续跑 `.bin` 重导 Job；`day` 需要同时提供 `month`，年月日必须有效 |
| `POST` | `/api/snapshots/refresh` | `ADMIN` | 创建手动 `refresh_thumbnails` Job，强制重建缩略图；可选 `start_item_id`、`end_item_id`、`created_at_start`、`created_at_end`（Unix 秒），同类条件取交集 |
| `POST` | `/api/file-index/scan` | `ADMIN` | 创建一次性 `scan_file_index` Job，按正式文件的存储日期核对磁盘和数据库 |
| `GET` | `/api/jobs` | `ADMIN` | 分页查询 Job 列表，支持 `status`、`kind`、`category`、`page`、`page_size`（默认 20，最大 100） |
| `GET` | `/api/jobs/{id}` | `ADMIN` | 查询 Job 详情 |
| `PUT` | `/api/jobs/{id}/config` | `ADMIN` | 更新该任务的执行配置，下次领取生效 |
| `POST` | `/api/jobs/{id}/cancel` | `ADMIN` | 请求取消 Job |
| `POST` | `/api/jobs/{id}/retry` | `ADMIN` | 手动重试失败 Job，从 checkpoint 继续 |
| `POST` | `/api/jobs/{id}/run-now` | `ADMIN` | 将 queued/retrying Job 立即调度并唤醒 Worker |
| `POST` | `/api/jobs/{id}/pause` | `ADMIN` | 暂停后台周期 Job 的后续批次，保留进度；返回 JobRecord |
| `POST` | `/api/jobs/{id}/resume` | `ADMIN` | 恢复后台周期 Job，queued/retrying 立即到期；返回 JobRecord |
| `DELETE` | `/api/jobs/{id}` | `ADMIN` | 删除已完成 Job |

### 手动文件索引扫描

`POST /api/file-index/scan` 接收 `{"start_date":"2025-01-01","end_date":"2025-01-07"}`。日期对应正式目录的 `YYYY/MM/DD` 分区，含起止日，单次最多 366 天。成功返回 `200 { "job_id": "…", "status": "queued" }`。每批按日期顺序核对目录中的普通文件与 `items.file_path`，包括回收站记录，不扫描缓存或符号链接，不移动或删除文件。

任务进度以天计。通过 `GET /api/jobs/{id}` 查看结果：`files_checked` 是检查的文件数，`indexed_paths_checked` 是检查的不同索引路径数，`unreferenced_count`／`missing_count` 是两类差异的完整计数，`unreferenced_samples`／`missing_samples` 各保留最多 20 条相对路径。运行中或失败时，`checkpoint.report` 显示已保存批次的结果。扫描期间同时入库或删改文件可能影响诊断结果。

### 手动重刷缩略图请求

`POST /api/snapshots/refresh` 的请求体可以为空；四个筛选字段都可选，填写多个字段时取交集：

```json
{
  "start_item_id": 120,
  "end_item_id": 260,
  "created_at_start": 1777305600,
  "created_at_end": 1777391999
}
```

- `start_item_id`、`end_item_id` 必须为正整数，且起始 ID 不得大于结束 ID。
- `created_at_start`、`created_at_end` 是 `items.created_at` 的 Unix 秒闭区间，必须为正整数，且起点不得晚于终点。
- 成功时返回 `200 { "job_id": "…", "status": "queued" }`。服务端在创建时将命中集合的最高 ID 固化到 Job payload；没有任何命中项时仍会创建并正常完成一个空 Job。

`generate_missing_snapshots` 固定只有一个周期 Job，按 ID 顺序检查 snapshot 文件。每次按自身 `execution_config` 控制批次数量和调度间隔，默认每批 10 项、600 秒。迁移 0023 将旧分片的游标按安全最小值合并，缺失分片时从零检查；保留失败项和暂停状态。单图片生成错误连续失败 3 次后标记为 `abandoned`。访问图片不会触发缩略图生成。

`refresh_thumbnails` 是管理员手动创建的一次性 Job，不替代上述周期 Job。它选择当前未软删除、可生成缩略图的图片，并无条件覆盖已有 snapshot（PSD 同时重建 cover）。创建时服务端把符合筛选条件的最大 ID 写入 payload，扫描期间新入库的图片不会改变该任务的目标集合；按 ID 游标分批处理。单图失败会写进 checkpoint；扫描完成但仍有失败项时 Job 进入 `failed`，管理员调用 `POST /api/jobs/{id}/retry` 后会先重试这些失败项，再继续未完成扫描，因而不会被游标遗漏。时间参数按 `items.created_at` 的 Unix 秒闭区间解释。

Job 列表和详情返回 `params`、`progress`、`result`、`error`、`retry_count`、`scheduled_at` 和 `heartbeat_at` 及时间字段，并包含布尔 `paused`（默认 false）。`scheduled_at` 表示 queued/retrying Job 的下一次可执行时间；`heartbeat_at` 表示最近一次 Worker 活动时间，queued Job 重新排队后通常为空。`params` 来自提交参数但会移除内部 `creator` 字段；Job 接口仅允许 `ADMIN` 访问，payload 中仍不得存放凭据。处理失败且尚有重试次数时进入 `retrying`，到达 `scheduled_at` 后重新领取；运行中取消在当前批次内协作生效并最终进入 `cancelled`。`POST /api/jobs/{id}/retry` 只接受 `failed` Job，将其重新排队、清除终态字段并保留 checkpoint；其他状态不能手动重试。

Job 列表和详情额外返回派生的 `category`：`background` 为后台周期任务（`generate_missing_snapshots`、`similarity`、`crawler`、`dispatch_events`），`one_off` 为一次性任务。分类以服务端任务类型为准，不根据进度或当前状态推断，也不因手动“立即执行”而改变。两类仍共用 `jobs` 表，`category` 不是数据库新列。


`GET /api/jobs?category=background` 与 `category=one_off` 分别筛选并分页，`total` 也是筛选后的数量；不传参数保留混合列表行为，非法分类返回 400。后台周期任务在服务端固定为不可取消或删除；前端不展示这些操作，也不展示总体进度条。未暂停的 queued/retrying 时允许“立即执行”，failed 时允许从 checkpoint 重试；“立即执行”只提前该 Job 的下一批，不强制所有画师重新到期或改变后续周期。

| 方法 | 路径 | 权限 | 说明 |
| --- | --- | --- | --- |
| `POST` | `/api/import/eagle/check` | `ADMIN` | 检查 Eagle 目录，并统计删除项目、缺失/损坏 metadata 和缺失媒体文件 |

## 通用外部凭据

`/api/credentials` 仅 ADMIN 可访问且 owner 隔离；其他用户的 ID 返回 404。每条凭据的 secret 是一个字符串 KV 对象，平台接入代码决定各键用途，不接受 credential_type 选择。响应为 `id,owner_user_id,provider,display_name,is_default,created_at,updated_at,version,field_names`；只回显字段名，不返回值或密文。Pixiv 需要 PHPSESSID，可同时存 device_token 等其他 Cookie，全部字段组合为一个主站 Cookie 头。其他平台可存自己的认证字段，但存储不等于已实现抓取。

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | /api/credentials/providers | 已接入平台的 key/label/instructions/suggested_fields/supports_following，前端按说明编辑 KV，无类型下拉 |
| GET | /api/credentials | 可选 provider，page 默认 1，page_size 默认 25、范围 1–100；返回 items/page/page_size/total，按创建时间、ID 升序 |
| POST | /api/credentials | provider、display_name、secret 字符串 KV 对象、可选 make_default=false；首条自动默认，返回元数据 |
| GET | /api/credentials/{id} | 当前用户的一条凭据元数据 |
| PATCH | /api/credentials/{id} | expected_version + display_name / secret / remove_fields，至少提供一项；secret 合并指定键、其余保留，remove_fields 显式移除，不可同时更新和删除同一键；owner/provider/id 不可改 |
| PUT | /api/credentials/{id}/default | {"expected_version":0}；在事务中切换当前用户当前平台默认项 |
| DELETE | /api/credentials/{id}?expected_version=0 | 删除单条，版本过期 409；删除默认不会自动激活其他账号 |

provider 为小写字母开头，允许小写字母、数字、下划线和连字符，最长 64 字节；display_name 去首尾空白后为 1–100 字符且无控制字符。KV 为 1–100 项，每个键 1–256 ASCII 可打印字节，每值最多 16384 字节，总名和值最多 65536 字节；具体平台再校验用法。Pixiv 仅允许安全 Cookie 键值、请求头最多 16384 字节且 PHPSESSID 必须有效。移除后仍需满足平台校验，失败整体回滚。兼容旧 Pixiv 请求时仍接受 secret 字符串，规范新调用应提交对象。未知字段拒绝，版本不匹配 409，默认切换递增双方 version。

Web 设置页“平台凭据”使用本节接口管理多凭据；示例见 activity-api/credentials.http。动态收集和手工收集按明确的凭据 ID 执行，默认项在手工收集表单中优先选中。

## 关注动态与外部候选

全系统只有一条 crawler 周期 Job；逐凭据启停、基线、账号身份和游标在 external_credentials，配置、调度与升级细节见 [Following Feed And Intake](./subscriptions.md)。以下同步接口均 ADMIN、owner 隔离，未知／他人 ID 返回404，版本冲突409，响应不含凭据秘密。

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | /api/credentials/{id}/sync | credential_id/provider/enabled/config/state/next_sync_at/last_scanned_id/version；安全状态、无秘密 |
| PATCH | /api/credentials/{id}/sync | expected_version、enabled、initial_limit（0–1000）；last_scanned_id只读，提交会被拒绝；已尝试后改 limit 需先重设；返回更新状态 |
| POST | /api/credentials/{id}/sync/run | expected_version；提前同一轮发现→下载；暂停、退避、关闭或账号阻塞409 |
| POST | /api/credentials/{id}/sync/reset | expected_version、confirm=true；明确清除发现边界，重新验证账号，保留候选和 Item |


| 方法 | 路径 | 权限 | 说明 |
| --- | --- | --- | --- |
| `GET` | `/api/intakes` | `ADMIN` | 分页，参数 `page`、`page_size`、可选 `status`、`q`、`artist_id`、`artist`、`provider`；`artist`（去首尾空格、最多 200 字）按本地画师名称或 ID 字面包含搜索，`q`（去首尾空格、最多 200 字）按作品标题/来源作品 ID/URL 的字面包含搜索，`artist_id`（最多 32 字节）精确筛选 Pixiv 作者（metadata.author_key，兼容 expected_author_key）；组合条件在分页前过滤，仅当前用户且未隐藏的记录；`status=staged` 按爬取完成时间升序、同秒 ID 升序，其他查询保持 ID 降序；每条记录新增可空 `fetched_at`（全部媒体暂存完成的 Unix 秒）；返回 `{ items, page, page_size, total }` |
| `POST` | `/api/intakes` | `ADMIN` | `{ "source_url": "https://x.com/example/status/12345" }`；按域名识别 Pixiv 作品、X 帖子、B 站公开动态或图片直链并加入 `queued`。只有 Pixiv 需要提供本人的 `credential_id`。按平台和来源 ID 去重（包含已隐藏记录，重复返回 409），返回新 Intake |
| `POST` | `/api/intakes/batch` | `ADMIN` | `{ "source_urls": ["https://www.pixiv.net/artworks/12345", "https://x.com/example/status/12345"], "credential_id": "凭据ID" }`；每批 1–1000 条，可混合平台。存在有效 Pixiv 链接时必须提供本人的 Pixiv 凭据，仅用于 Pixiv。有效新来源原子入队，返回 `{ "results": [...] }`，每项与输入位置一一对应 |
| `GET` | `/api/intakes/{id}` | `ADMIN` | 返回单条来源链接及逐媒体状态、审核选择、结果 Item ID |
| `GET` | `/api/intakes/{id}/media/{index}/preview` | `ADMIN` | 读取暂存媒体预览；不公开缓存目录 |
| `POST` | `/api/intakes/{id}/approve` | `ADMIN` | `{ "selected_media_indexes": [0, 2], "create_diff_group": true, "selected_tag_ids": [7, 8] }`；Tag 字段可省略或为空，表示导入时不加 Tag；仅待审记录可用，请求内同步本地入库，成功返回 `status=imported` 及逐媒体结果 |
| `POST` | `/api/intakes/{id}/reject` | `ADMIN` | 拒绝整条来源链接，不创建 Item |
| `POST` | `/api/intakes/{id}/reopen-review` | `ADMIN` | 仅本人未隐藏且无结果 Item 的记录。已批准但入库失败可重新选择。已拒绝可恢复，暂存完整返回 staged，缺失或损坏返回 queued |
| `POST` | `/api/intakes/{id}/retry` | `ADMIN` | 仅允许本人 `failed`。普通重试只处理可见记录，`?restore_hidden=true` 只处理隐藏记录，在领取重试的同一事务中恢复历史可见性。未审核的下载失败排队到下一轮，已批准的入库失败在请求内同步重试 |
| `DELETE` | `/api/intakes/{id}` | `ADMIN` | 隐藏单条 `imported` / `rejected` / `failed` 历史；不删除去重记录、Item 或暂存文件 |
| `POST` | `/api/intakes/batch/retry` | `ADMIN` | 对选择快照逐条重试，仅处理 failed；返回成功/跳过/失败明细 |
| `POST` | `/api/intakes/batch/hide` | `ADMIN` | 在事务内批量隐藏 imported/rejected/failed，其他状态跳过 |
| `DELETE` | `/api/intakes/imported` | `ADMIN` | 隐藏全部 `imported` 历史，返回 `{ deleted_count }`；不删除候选行 |

`backfill_count` 按作品链接计数，一件多图作品算一件；首次从作品 ID 最大的链接开始选择，它是近期作品的近似顺序，并非精确发布时间排序。未入选的旧链接只保留隐藏的去重标记，不解析详情或下载。旧版按时间订阅的未解析积压会在迁移 0014 中暂停并隐藏，管理员设置新回溯量后才重新扫描；已暂存、已审核及已入库内容不受影响。订阅响应中的扫描时间和 Intake 时间为 UTC Unix 秒。Intake 仅在全部媒体暂存完成后可审核。只选一张不能创建差分组；多张默认由前端选中并请求建组。审核可选 `selected_tag_ids`，这些未删除 Tag 会在同步入库事务中添加到所选媒体；差分组创建后 Tag 同步到组内所有成员。若审核后、入库前某个 Tag 被删除，任务会失败并保留审核状态，需重新审核后移除该 Tag 再重试。状态不符、重复审核和 Item 分组冲突返回 409。批量入库失败时不会留下部分 Item、Tag 绑定或半成品差分组；已批准的选择保留，可同步重试或重新审核。批准事务直接置为 `importing`，后台不能重复领取。新 Item 的 `name` 取作品标题，空标题回退“来源内容 #ID”。新文件按服务端本地入库日期和当天序号命名，如 `2026-09-10 002.png`，与普通上传共用序号；hash 复用保留已有名称和路径。

订阅确认勾选差分时，hash 复用命中唯一已有差分组则固定沿用该组首图，即使首图不在本次选择中；本次新图片和已有普通图片加入原组，未选原成员保留。全部命中同组（包括多页命中同一成员）可正常复用；本次选中 Tag 仍追加到全组。命中多个已有组返回409并整体回滚，提示先合并组或取消差分选项；不自动跨组合并。没有已有组时仍按原规则创建，至少两个不同 Item。回收站 hash 冲突规则不变。

## 其他接口

- `GET /api/system/version`：获取版本。

### 周期任务暂停与恢复

`POST /api/jobs/{id}/pause`、`/resume` 无请求体，返回最新 JobRecord。仅 ADMIN、后台周期 kind 且 status 为 queued/running/retrying/failed 时允许；缺失返回 404，非周期类型返回 400，其他状态返回 409。操作幂等；`paused` 独立于 status，running+paused 表示当前批次结束后暂停，queued/retrying/failed+paused 表示已暂停。暂停不撤销 worker lease，当前批次仍正常写 checkpoint、重新排队或记录错误，后续领取严格排除 paused Job。服务重启、lease 回收和周期 Job 初始化不会清除既有暂停标记。

恢复时保留 checkpoint、错误及重试计数；queued/retrying 调整为当前时间并唤醒 Worker，从原进度继续。running 继续当前批次；failed 保持失败状态，需要恢复后再显式重试。暂停期间 `run-now`/`retry` 返回 409；画师的“立即扫描”同样返回 409，不能绕过后台扫描任务暂停。暂停以单条 Job 为单位；只影响周期调度，人工审核的同步入库不依赖该开关。

### 订阅历史批量选择

单条和批量添加均支持完整 HTTPS URL 及省略协议的链接，例如 `pixiv.net/artworks/12345`、`x.com/example/status/12345` 和旧域名 `twitter.com` 上的单帖链接。Pixiv 保存为 `https://www.pixiv.net/artworks/{作品ID}`，X 保存为 `https://x.com/i/web/status/{帖子ID}`。X 的 `/photo/N` 链接按整帖收集静态图片。

B 站动态接受 `t.bilibili.com/{动态ID}` 和 `www.bilibili.com/opus/{动态ID}`，按动态 ID 去重。图片直链接受 `i0.hdslb.com`、`i1.hdslb.com`、`i2.hdslb.com` 和 `album.biliimg.com` 的 `/bfs/new_dyn/`、`/bfs/album/` 和 `/bfs/article/` 静态图片。HTTPS、HTTP 和省略协议的图片直链统一规范化为 HTTPS CDN 原图链接，同一地址的缩放版本按规范化 CDN 地址去重，`i1/i2.hdslb.com` 统一到 `i0.hdslb.com`，`album.biliimg.com` 保留原域名。动态和直链使用不同来源键。

详情的 `history_hidden` 表示记录是否已隐藏。批量添加结果包含四种状态。 `{"status":"added","id":123}` 表示新入队，`{"status":"existing","id":123,"intake_status":"failed"}` 表示当前管理员已有该作品的收集记录（含已导入和隐藏的记录），`{"status":"duplicate"}` 表示同一平台和规范化来源 ID 在本批此前已出现，`{"status":"invalid"}` 表示不支持的链接格式（单条最多 2048 字节）。有效新作品全部写入同一事务，数据库错误回滚；已有记录、批内重复和无效链接不影响新作品入队。入队不验证远程作品是否存在，仍由内容收集周期任务处理。

`POST /api/intakes/batch/retry|hide` 接受以下互斥选择结构（拒绝未知字段）：

```json
{"mode":"ids","ids":[41,42]}
```

```json
{"mode":"filter","filter":{"q":"example","status":"failed","artist_id":"12345"},"excluded_ids":[42]}
```

显式 IDs 必须非空且为正数，自动去重；filter 的字段均可省略，搜索规则与 GET /api/intakes 完全一致（包含 `artist` 和 `provider`）。服务端只解析当前管理员所属、未隐藏的记录；不存在、他人或已隐藏的 ID 不计入 matched_count。filter 模式在请求开始时固定所有符合条件且未被排除的目标，不分页，不受重试引起的状态变化影响；执行后新出现的匹配行不纳入当前批次。

返回 `{"matched_count":10,"success_count":7,"skipped_count":2,"failures":[{"id":41,"error":"…"}]}`。重试只对 failed 调用既有重试链路：下载失败排队等待下一 crawler 下载周期，已批准入库失败同步重试。success_count 表示成功触发重试（下载并非已经完成）；其他初始状态跳过，单条失败保留明细并继续处理剩余目标，已成功操作不回滚。重试请求应等待完整响应，不因批量操作新增 Job 或绕过暂停/小时调度。暂停 crawler 时下载重试仍排队等待恢复。

批量隐藏在一个事务内完成，逐条重新校验状态，状态已变化的跳过，仅隐藏 imported/rejected/failed；运行、排队、退避、待确认等状态跳过，已并发隐藏的记录也跳过。仅更新 history_hidden_at/updated_at，保留候选、媒体暂存、Item 与来源去重；已隐藏的失败记录不能通过单条重试接口重新排队。旧 DELETE /api/intakes/imported 仍只隐藏全部 imported，不受当前筛选影响。

标签名称/别名互斥：新主名称不得等于其他活动标签的别名；新别名不得等于其他活动标签的主名称，软删除名称可用作别名。自身主名称从别名列表中去重移除；交换主名称和别名仍可原子保存，但共享别名不能直接升为主名称。既有冲突数据不自动删除，读取与匹配保留；修改或恢复时须满足当前校验。

## 候选响应补充

Intake 返回 author_name（metadata 本地摘要）和 blocked_reason（来源凭据缺失、已删除或账号变化等），不再返回 subscriptions 数组；列表／批量 filter 不再接受 subscription_id。原作者筛选、审核、选图、Tag、差分组、同步入库、隐藏和批量操作不变。新来源 origin_key=following_feed，不能用作作者ID。完整字段见 [Data Model](./data-model.md)。

Job 返回 `execution_config`；PUT 接受完整配置对象，包含 `batch_size`（1–100）和 `max_batch_seconds`（1–600）。缩略图周期任务还需 `schedule_interval_seconds`（1–604800）；爬虫任务还需 `crawler` 对象；事件调度还需 `telegram_pacing` 对象，包含 chat_interval_ms、bot_interval_ms、max_chat_interval_ms、retry_margin_ms、recovery_successes，字段范围见 [Operations](./operations.md)。运行中修改不影响本批，也不会立即修改已有的计划时间。

事件调度复用现有 Job API，固定 ID periodic-dispatch-events-0，category=background，网页名称“事件调度”。暂停不丢弃事件，恢复后按到期时间处理；run-now只触发扫描，不绕过事件截止时间。渠道事件管理API见下文；消费者失败及重试次数保存在事件表，不等于Job自身的retry_count。


## Telegram 渠道 API（0021）

全部要求 ADMIN，权限码 manage_channels；非管理员403。没有用户级Bot自助管理。外部平台ID使用字符串，分页 GET 支持 page（1）、page_size（20，上限100），以及适用的 channel_id/room_id/subscription_id/status。列表返回 {items,page,page_size,total}。

| 方法 | 路径（/api/channel 前缀） | 行为 |
| --- | --- | --- |
| GET | /providers | 当前仅telegram，返回频道类型、发送模式与命令能力 |
| GET / POST | /connections | 分页查询 / 创建并getMe验证Bot |
| GET / PUT | /connections/{id} | 详情 / 带expected_version编辑，Token留空不变 |
| POST | /connections/{id}/check | 检查连接与接收冲突 |
| POST | /connections/{id}/takeover | 显式deleteWebhook，保留待处理updates |
| GET / POST | /rooms | 分页查询 / 新建频道，公开用户名创建时解析为数字ID |
| GET / PUT | /rooms/{id} | 详情 / 带expected_version编辑名称及启用，地址不可改 |
| POST | /rooms/{id}/verify | 检查chat类型及Bot权限，话题还需测试或可信命令 |
| POST | /rooms/{id}/test | {request_id}；幂等排队显式测试消息，不同步发送 |
| GET / POST | /subscriptions | 分页查询 / 新建独立推送订阅 |
| GET / PUT | /subscriptions/{id} | 详情 / 带expected_version编辑，单目标room_id |
| POST | /preview | {subscription:完整表单,item_id,subscription_id?}；仅普通图片/差分首图；只读匹配/渲染/步骤及去重预览，返回整组 item_ids |
| GET | /events | 渠道事件分页，返回脱敏目标、消费者progress/result、version、allowed_operations、display_status、archived 及 queued_sends（频道/订阅筛选范围内 pending/retrying 发送事件数量，不受状态筛选影响） |
| POST | /events/clear | 隐藏筛选范围内成功或跳过且无未知发送步骤的记录；保留去重键与发送证据，返回 `{cleared}` |
| POST | /events/{id}/{action} | {expected_version,confirm?}；retry/cancel/resolve_sent/resolve_retry，resolve须confirm=true |
| DELETE | /{kind}/{id}?expected_version=N | kind为connections/rooms/subscriptions，软删除与停用关联配置 |

渠道表单 {name,token?,enabled,admin_user_ids:[字符串],expected_version?}；管理员ID为空拒绝全部命令，响应只给credentials_configured，不回显Token。生产凭据密钥未配置时不能保存凭据。

频道表单 {channel_id,kind,external_id,sub_id,name,enabled,expected_version?}；kind为private/group/channel/topic，sub_id默认空字符串，topic需正数message_thread_id。频道响应含验证与健康state。

订阅表单 {room_id,name,enabled,triggers,condition,template,media_mode,expected_version?}；triggers支持item_tags_changed/items_imported_created/items_imported_reused/items_imported_restored/thumbnail_generated。condition 为 {steps:[{tag_ids,include_descendants}]}；步骤之间为且，每一步的标签为或；步骤可使用 {thumbnail_ready:true} 检查整组缩略图可用；无步骤时所有图片通过。新图片入库触发强制原图模式。旧的 allow_all 字段仅为兼容保留，不影响匹配。media_mode为preview/original。响应含version/revision及invalid_reason。严格拒绝未知表单字段与非法条件。

版本过期、重复活动Bot/地址、无效恢复动作返回409；非法参数400。平台错误只返回受控错误码，不返回带Token的URL。事件状态waiting可能需要人工恢复；display_status额外标识partial/unknown。示例见 activity-api/channel.http，执行与恢复边界见 [Telegram Channels](./channels.md)。

渠道事件的 `send_pacing` 表示本地发送间隔排队；`rate_limited` 表示 Telegram 返回429。记录中的 `next_attempt_at` 是下次检查时间而非保证送达时间，真实429的 consumer result 包含脱敏的 `retry_after_seconds`。

## 相似图片

登录和会话检查对 VISITOR 以上返回 similar 菜单，MANAGER 以上另有 manage_similarity。权限见[角色权限表](./permissions.md)。

### GET /api/item/similar

所有查询和进度统计排除差分组首图及成员，指定已入组的 reference 返回 404。每页 20 个集合，page 从 1 开始。minimum 取 70（默认）、85、95，按最低匹配分筛选。recent=true 按最新边排序，默认按最高边分数。翻页携带首次返回的 revision，过期返回 409。reference 指定未分组的活动图片 ID 时只列直接相似对，按分数排序。ignored=true 在全库按忽略时间列出实际图片对，不受分数限制，指定 reference 时仅列当前版本达到阈值的已忽略直接命中。

可选参数 `part` 默认为 `all`，返回完整响应。`part=groups` 只返回 revision、total 和 groups，跳过全库分析统计。`part=stats` 只返回 stats、waiting_snapshots 和 failed_snapshots，忽略列表筛选与分页参数。两次请求使用各自的读取快照。

完整响应包含 revision、total、waiting_snapshots（等待缩略图数）、failed_snapshots（缩略图周期任务已放弃且分析仍在等待的数量）、stats（依次为支持类型活动数、已分析数、解码失败待重试数）和 groups。每组有 score（全库已忽略页为 0）和 items。每个对象返回 id（实际命中）、cover（首图或 null）、count（组大小，普通图为 0）、width、height、format（文件类型编码）和 bytes。分数仅用于排序，间接相连不代表任意两张都匹配。

### PUT /api/item/similar

JSON 必填 action、ids、revision、minimum。成功返回 true，目标或版本过期返回 409。每次写入在同一事务内完成。

- ignore 提交当前集合全部普通图片 ID，忽略满足当前等级的实际跨对象边。ignore_pair 和 restore 提交两个实际 Item ID，分别忽略、恢复一条边。
- merge_set（兼容旧客户端的 keep 操作）仅接受完整普通图集合，keep 字段指定保留 ID。校验完整集合和版本后复用图片合并事务，标签与来源链接去重汇入保留图片，其余项移入回收站。任一步失败全部回滚。
- assign 提交一个已有首图和若干普通图，keep 字段指定该首图，整批移入。创建、合并差分组以及合并图片继续使用原接口。

从相似页调用 `PUT /api/item/merge` 和 `DELETE /api/item/{id}` 时，查询参数 `similarity_revision` 传列表返回的 revision。写事务内核对版本和所有目标的分析资格，过期、已删除或已分组返回 409，整批不写入。普通图库不传该参数，沿用原行为。
