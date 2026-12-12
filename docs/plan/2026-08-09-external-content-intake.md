---
name: External Content Intake and Distribution
status: draft
completeness: complete
completed: false
created: 2026-08-09
updated: 2026-10-17
---

# External Content Intake and Distribution

> 历史总体规划。认证方案现已改为管理员手动复制 `PHPSESSID` 并加密持久化，不再采用 Browser Bridge、插件或账号密码登录；首次回溯改为作品链接数。当前已实现 Pixiv 订阅、按链接暂存和人工审核后入库；Telegram / X / QQ、外部 Tag 自动映射和分发仍未实施。下文原始设计保留作为历史背景，不作为当前接口或开发规范。当前链路见 [Subscriptions And Intake](../server/subscriptions.md)，跨阶段决定见 [Session Decisions](../common/session-decisions.md)。

本文设计外部平台内容采集、人工审核、正式入库和渠道分发能力。方案面向后续大版本，不要求第一迭代一次性完成全部平台接入。

## 1. 目标

- 分阶段监听 Pixiv、Twitter/X 指定用户的新帖子和图片。
- 接收 Telegram Bot 消息，识别白名单平台链接并采集内容。
- 所有外部内容先进入独立暂存区，人工审核通过后才进入正式图片仓库。
- 管理员通过 Browser Bridge 扩展配对本机浏览器；在 Pixiv 官方页面登录后，由用户显式同步登录状态。首期状态仅保存在服务端内存，后续再加密持久化。
- 将 Pixiv 外部 Tag 自动匹配到现有 Tag；无法匹配的 Tag 进入审核流程。
- 根据图片导入和 Tag 修改事件，异步同步到 Telegram 频道、QQ 机器人等渠道。
- 复用当前持久化 Job 系统，支持短批次、checkpoint、重试、租约和服务重启续跑。

## 2. 分期原则

六期按以下顺序实施，每期都应形成可独立验证的后端能力：

1. Pixiv 自动监听和完整人工审核闭环。
2. Telegram Bot 输入渠道。
3. Twitter/X 自动监听。
4. 外部 Tag 自动匹配和映射管理。
5. 内部消息通知机制和 Telegram 频道同步。
6. QQ 机器人渠道。

前一期的基础设施稳定后再开始下一期。后续阶段复用已有的 Intake、Job、审核和事件模型，但不能绕过审核流程直接写入正式仓库。

## 3. 非目标

- 第一迭代不同时完成 Pixiv、Twitter、Telegram、QQ 全部接入。
- 第一阶段不引入 Redis、RabbitMQ 等外部消息队列。
- 外部 Connector 不直接创建正式 Item，也不直接修改正式 ItemTag。
- 前端不复制来源解析、去重、Tag 映射和入库规则。
- 不保存 Pixiv 明文密码，也不要求管理员从浏览器开发者工具复制 Cookie。

## 4. 总体架构

```text
Source Connector
  -> External Post / Message
  -> Intake Batch
  -> Fetch and Parse Job
  -> Staging Files
  -> Tag Resolution
  -> Human Review
  -> Import Service
  -> Item / ItemTag / Source Event
  -> Outbox
  -> Channel Delivery Job
  -> Telegram / QQ / Other Channels
```

模块边界如下：

- Connector：发现外部内容、提取来源 ID 和 URL。
- Fetcher：下载文件、解析元数据和来源 Tag。
- Intake：保存暂存内容及审核状态。
- ImportService：将审核通过的内容写入正式仓库。
- TagResolver：处理外部 Tag 到内部 Tag 的映射。
- Outbox：在本地事务内记录待分发事件。
- Channel Adapter：调用 Telegram、QQ 等外部渠道。

外部平台的失败、限流或暂时不可用不能回滚已经完成的正式入库事务。

## 5. 暂存领域模型

建议新增以下表。具体字段以实施阶段的数据模型评审为准。

### `source_accounts`

记录被监听的来源账号或 Bot：

```text
id
platform              pixiv / twitter / telegram
account_key
display_name
enabled
cursor
last_polled_at
config
created_at
updated_at
```

`cursor` 保存来源平台的最后处理位置，避免周期扫描每次全量读取。

### `browser_connections`（后续持久化）

记录 Browser Bridge 设备同步的平台认证状态；一条设备与 Provider 组合至多有一个当前有效状态：

```text
id
device_id
provider
encrypted_session         仅保存加密后的平台会话资料
encryption_key_id         用于轮换部署侧加密密钥
status                    connected / expired / verification_required / failed
platform_account_id
platform_display_name
expires_at
last_verified_at
last_error
created_at
updated_at
```

Picfolio 不接收 Pixiv 账号密码，也不要求用户复制 Cookie。扩展仅在用户点击同步并授权 Pixiv 域名后，发送 Provider 白名单中的认证资料。认证资料不得写入 Job 参数、日志、错误文本、审计事件或 API 响应。后续持久化时，`encrypted_session` 使用部署环境提供的主密钥加密；缺少主密钥时，服务不得启用持久化认证状态。

登录可能遇到验证码、二次验证或 Pixiv 改变登录流程。此时连接标记为 `verification_required`，提示用户回到 Pixiv 官方页面完成验证后重新同步；不能降级为要求用户输入密码或 Cookie。

### `intake_batches`

一次外部采集或 Telegram 消息对应一个批次：

```text
id
source_account_id
trigger_type           scheduled / telegram / manual
external_post_id
source_url
status                 pending / fetching / review / approved / rejected / failed
created_at
updated_at
error
```

### `intake_items`

批次中具体的媒体文件：

```text
id
batch_id
external_media_id
original_url
local_path
filename
mime_type
width
height
content_hash
metadata
status
```

暂存文件独立存放在：

```text
storage/staging/<batch_id>/<intake_item_id>/
```

暂存记录不是正式 `items`。审核通过后，ImportService 才将文件移动或复制到正式媒体目录。

## 6. Intake 状态机

正常流程：

```text
discovered -> fetching -> staged -> needs_review -> approved -> importing -> imported
```

异常状态：

```text
rejected
duplicate
failed
```

状态转换必须由服务端控制。审核通过时允许人工提交最终名称、来源 URL 和最终 Tag 集合。

正式入库必须保持幂等：

1. 检查暂存文件是否仍存在。
2. 计算或校验文件 hash。
3. 判断正式仓库是否已经存在相同文件。
4. 创建 Item 和来源信息。
5. 按最终 Tag 集合写入 ItemTag。
6. 写入导入事件。
7. 将 Intake 标记为 `imported`。

## 7. Job 类型

### `poll_source`

周期读取 Pixiv/Twitter 账号：

1. 读取 `source_accounts.cursor`。
2. 请求外部平台并获取新帖子。
3. 使用平台和外部帖子 ID 去重。
4. 创建 Intake 批次。
5. 更新 cursor。
6. 到达时间预算时保存 checkpoint，下一轮继续。

### `fetch_intake`

处理暂存内容：

1. 下载原始文件到 staging 目录。
2. 计算 hash 和媒体元数据。
3. 解析来源 URL。
4. 解析平台 Tag。
5. 生成待审核记录。

### `approve_intake`

执行审核通过后的正式入库。该 Job 必须复用现有媒体入库、差分组、来源 URL 和图片 Tag 事务逻辑。

### `publish_event`

读取 Outbox 事件，为各个目标渠道创建或执行投递记录。

所有 Job 遵循当前后台任务约束：固定批次、单次最长约 30 秒、checkpoint、重试、租约校验和重启续跑。单个文件下载或解析不能被强制 kill，应通过批次边界协作退出。

`poll_source` 和 `fetch_intake` 在需要 Pixiv 登录态时读取 Browser Bridge 的当前认证状态。认证失败须停止该来源的后续抓取、标记会话失效并创建可见告警；不得把会话内容复制到 Job checkpoint 或错误信息中。

## 8. Pixiv Tag 归一化

建议新增 `external_tags` 映射表：

```text
id
platform
external_name
normalized_name
tag_id
status                 mapped / unmapped / ignored
```

处理规则：

1. 读取 Pixiv 原始 Tag。
2. 按平台和标准化名称查找映射。
3. 已映射 Tag 自动加入候选结果。
4. 未映射 Tag 进入审核列表。
5. 审核人员可以绑定现有 Tag、创建正式 Tag 或忽略外部 Tag。
6. 保存映射，后续同名外部 Tag 自动处理。

四期建议采用保守策略：只要存在未映射 Tag，内容整体进入人工审核，不自动创建正式 Tag。一期至三期只保存原始外部 Tag，不能自动绑定正式 Tag。

## 9. Telegram Bot

推荐使用 Webhook：

```text
Telegram webhook
  -> 校验 secret
  -> 保存原始消息
  -> 提取白名单 URL
  -> 创建 Intake Batch
  -> 创建 fetch_intake Job
  -> 快速返回 200
```

需要保存 `chat_id`、`message_id`、`user_id`、原始文本和接收时间。使用 `chat_id + message_id` 保证 Telegram 重试不会创建重复批次。

链接解析器只支持明确的白名单平台 URL。未知链接应标记为 `unsupported_link`，不能直接交给通用爬虫。

## 10. 事件和渠道分发

建议引入 Outbox，至少支持以下事件：

```text
ItemImported
ItemTagsChanged
ItemDeleted
IntakeApproved
```

新增 `outbox_events`：

```text
id
event_type
aggregate_type
aggregate_id
payload
status
created_at
published_at
```

正式业务事务内同时写入业务数据和 Outbox：

```text
BEGIN
  创建 Item 或修改 ItemTag
  写入 outbox_events
COMMIT
```

渠道投递记录建议单独保存：

```text
event_deliveries
  event_id
  destination_id
  status
  retry_count
  scheduled_at
  last_error
  delivered_at
```

Telegram 和 QQ 应实现为独立 Channel Adapter。一个渠道失败不能影响其他渠道，也不能影响正式仓库事务。

## 11. 预期后端 API

一期只实现 Pixiv 监听、暂存和审核闭环所需的接口。其他接口作为后续阶段契约，不在一期实现。

### 一期：Pixiv 监听和审核

| 方法 | 路径 | 作用 |
| --- | --- | --- |
| `GET` | `/api/source-accounts` | 查询监听来源 |
| `POST` | `/api/source-accounts` | 创建监听来源 |
| `PUT` | `/api/source-accounts/{id}` | 启停或修改来源 |
| `POST` | `/api/browser-pairings` | 创建一次性 Browser Bridge 配对 |
| `POST` | `/api/browser-pairings/claim` | 扩展领取配对并取得设备令牌 |
| `PUT` | `/api/browser-connections/{provider}/sync` | 扩展显式同步白名单认证状态 |
| `POST` | `/api/browser-connections/{provider}/verify` | 验证当前同步状态是否仍有效 |
| `DELETE` | `/api/browser-connections/{provider}` | 断开连接并删除认证状态 |
| `GET` | `/api/intake` | 分页查询暂存内容 |
| `GET` | `/api/intake/{id}` | 查看暂存详情、文件和 Tag 候选 |
| `POST` | `/api/intake/{id}/approve` | 审核通过并创建正式 Item |
| `POST` | `/api/intake/{id}/reject` | 拒绝暂存内容 |
| `POST` | `/api/intake/{id}/retry` | 重试失败采集 |
| `PUT` | `/api/intake/{id}/tags` | 保存审核后的最终 Tag 集合 |

一期前端应提供“Browser Bridge 设备”页面：创建配对码、展示已配对设备与各 Provider 的连接中/已连接/需验证/已失效状态，并提供验证、断开与撤销设备操作。Pixiv 登录仅在用户浏览器的官方页面完成；任何读取接口都不能回显密码、Cookie 或加密会话资料。Browser Bridge 的完整协议见 [Browser Bridge 方案](2026-08-22-browser-bridge.md)。

### 四期：外部 Tag 管理

| 方法 | 路径 | 作用 |
| --- | --- | --- |
| `GET` | `/api/external-tags` | 查询未映射外部 Tag |
| `PUT` | `/api/external-tags/{id}/mapping` | 绑定、忽略外部 Tag |

### 五期：消息通知和 Telegram 频道

| 方法 | 路径 | 作用 |
| --- | --- | --- |
| `GET` | `/api/deliveries` | 查询渠道投递状态 |
| `POST` | `/api/deliveries/{id}/retry` | 重试渠道投递 |

这些接口的具体权限、响应结构和是否拆分到管理 API，需要在第一迭代实现前补充到 `docs/server/api.md` 和 `activity-api/`。

## 12. 分阶段实施

### 一期：Pixiv 自动监听和审核闭环

- 建立 Pixiv 来源账号配置，只支持 Pixiv 用户监听。
- 增加 Pixiv 周期轮询 Job，使用 cursor 记录上次扫描位置。
- 按 Pixiv 帖子 ID 和媒体 ID 去重。
- 抓取帖子元数据、原图 URL 和原始 Tag，下载到 staging 目录。
- 建立 Intake 列表和详情审核接口。
- 支持审核通过、拒绝、重试、修改名称、来源 URL 和最终 Tag 集合。
- 审核通过后复用正式 Item 入库事务。
- 完成 hash 去重、失败清理和孤儿暂存文件清理。
- 一期不接入 Telegram Bot、Twitter/X、外部 Tag 自动匹配、Outbox 和渠道分发。

一期验收标准：

- 配置 Pixiv 用户后，可以周期发现新帖子。
- 同一个 Pixiv 帖子重复轮询不会生成重复 Intake。
- 下载失败不会创建半成品正式 Item，且可以从 Intake 重试。
- 未经人工确认的内容不会出现在正式 Item 列表。
- 审核通过后图片、来源 URL、最终 Tag 在一次事务中完成入库。
- 服务重启后轮询和下载 Job 可以从 checkpoint 继续。

### 二期：Telegram Bot 输入

- 增加 Bot Webhook。
- 保存原始消息并使用 `chat_id + message_id` 去重。
- 提取 Pixiv 和 Twitter/X 白名单 URL。
- 创建对应的 Intake 和 `fetch_intake` Job。
- 复用一期的人工审核和正式入库流程。
- 二期不实现 Telegram 频道主动推送。

### 三期：Twitter/X 自动监听

- 增加 Twitter/X 来源账号配置。
- 增加 Twitter/X 周期 `poll_source` Job。
- 实现 Twitter/X 帖子、媒体和来源 URL 解析。
- 实现平台 ID、媒体 ID 和内容 hash 去重。
- 复用 Pixiv 的 Intake、审核、导入和失败重试能力。
- 平台解析逻辑必须与 Pixiv Connector 隔离。

### 四期：Tag 自动匹配

- 增加外部 Tag 映射表。
- 对 Pixiv Tag 进行标准化和已有 Tag 匹配。
- 已确认映射的外部 Tag 自动生成候选绑定。
- 未映射 Tag 进入独立审核流程。
- 支持绑定已有 Tag、创建正式 Tag 或忽略外部 Tag。
- 保存映射后，后续采集自动复用。
- 保留人工最终确认，不允许模糊匹配直接创建正式关系。

### 五期：内部消息通知和 Telegram 频道

- 建立内部领域事件和 Outbox 表。
- 在 Item 导入、Tag 修改等事务中写入事件。
- 增加事件订阅和投递记录。
- 增加 Telegram Channel Adapter，将符合规则的内容同步到频道。
- 实现渠道限流、失败重试、投递去重和投递状态查询。
- Telegram Bot 输入和 Telegram 频道输出使用不同的模块和权限配置。

### 六期：QQ 机器人渠道

- 增加 QQ Channel Adapter。
- 复用 Outbox、事件订阅、投递记录和重试机制。
- QQ 发送失败不影响 Telegram 或正式仓库。
- 增加 QQ 机器人配置、启停和渠道级发送策略。
- 完善多渠道投递顺序、频率限制和失败告警。

## 13. 关键风险

- Twitter/Pixiv 页面结构或访问策略变化，因此平台解析必须隔离在 Connector 中。
- 外部下载必须限制文件大小、请求超时、重定向次数和允许的域名，避免 SSRF 和资源耗尽。
- 外部帖子、媒体 URL、Telegram 消息和正式 Item 必须建立幂等键。
- 暂存文件长期无人审核时需要过期清理策略，但清理前不能删除仍在运行 Job 使用的文件。
- 外部 Tag 自动绑定必须以显式映射为准，不能只依赖模糊名称匹配。
- 出站渠道必须有频率限制、失败重试和投递去重。

## 14. 验收标准

- 外部内容不会绕过审核直接出现在正式 Item 列表。
- 同一来源帖子重复采集不会产生重复 Intake 或重复 Item。
- 服务重启后采集、下载和导入 Job 能从 checkpoint 继续。
- 审核通过后 Item、来源 URL 和 Tag 关系一次性完成或全部失败。
- 未映射 Pixiv Tag 不会自动创建错误的正式 Tag。
- 一个渠道投递失败不会阻塞其他渠道或正式入库。
- 暂存文件、正式文件和数据库记录不会留下无法追踪的孤儿数据。
