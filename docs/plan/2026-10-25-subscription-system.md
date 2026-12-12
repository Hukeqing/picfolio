---
name: Multi-platform Subscription System
status: completed
completeness: complete
completed: true
created: 2026-10-25
updated: 2026-10-25
---

# 多平台订阅系统方案

## 1. 目标

建立独立、统一的订阅模型。平台、外部主体、配置及单条状态属于订阅；Job 只负责调度；平台接口和解析规则由 Connector 提供。以后增加平台主要增加接入实现与能力声明，不再复制订阅表、订阅服务和审核页面。

当前只有 Pixiv 实现。本次以它作为第一个 Connector 迁入通用模型，但通用表、接口、调度及前端均不得以 artist_id、画师或 Pixiv 命名。其他平台只有完成真实 Connector 和验证后才展示为可用。

本方案已实施：统一订阅表、Connector、调度、API、迁移与前端均已接入；当前真实平台仍仅有 Pixiv。前端方案见 [Web Plan](./2026-10-25-web-subscription-system.md)。

## 2. 分层与职责

```text
统一订阅 API / 页面
  → SubscriptionService：权限、订阅、到期领取、事务提交
  → ConnectorRegistry：按 provider 选择已注册的平台实现
  → 平台 Connector：主体解析、资料、发现、内容解析、下载策略
  → 通用 Intake：去重、暂存、审核、入库
```

- 订阅表统一保存各平台数据，不增加每个平台专用的订阅表。
- 每个平台共用一个扫描 Job，其所有订阅由该 Job 分批处理。平台间可独立设置频率与暂停，避免一个平台的限流阻塞其他平台。
- 保留一个共享 fetch_intake Job，通过 provider 分派解析/下载；人工审核继续同步本地入库。
- Connector 不访问数据库或自行创建 Job/Item/Tag；业务事务归通用服务。
- 不为每个作者、作品或名称请求创建 Job。

## 3. 精简订阅表：13 个字段

表名：`subscriptions`。只把身份、筛选/调度和并发必需的数据独立成列；每条订阅自己的配置和运行详情分别归组，不再为每个诊断值增加列。

| 字段 | 用途 |
| --- | --- |
| id | 内部主键，API 操作使用它 |
| owner_user_id | 所属用户，关联 users，隔离权限和凭据 |
| provider | 平台标识，由注册表校验 |
| subject_type | 平台支持的主体类型，如 author |
| external_id | 平台内稳定 ID，TEXT，不假定纯数字 |
| display_name | 展示与名称搜索使用，失败保留旧值 |
| enabled | 用户启停状态 |
| config_json | 有版本、强类型的平台订阅配置，无凭据 |
| state_json | 有版本的单条扫描状态、平台游标及诊断，无凭据 |
| next_scan_at | 可空 UTC Unix 秒；NULL 表示配置未完成等不可调度状态 |
| version | 单行乐观版本，人工修改及成功提交扫描均递增 |
| created_at | 创建时间，UTC Unix 秒 |
| updated_at | 最近更新时间，UTC Unix 秒 |

唯一身份：`UNIQUE(owner_user_id, provider, subject_type, external_id)`。相同裸 ID 的不同平台、主体类型或 owner 不得混淆。Connector 将链接/用户名解析为稳定身份，改名不产生新订阅。

索引：

- 上述唯一索引，兼顾 owner 范围查询。
- `(provider, next_scan_at, id) WHERE enabled = 1 AND next_scan_at IS NOT NULL`，按平台领取到期项并稳定排序。
- 列表使用 `(owner_user_id, created_at, id)`，按创建时间和 ID 升序；名称搜索先采用有界分页查询，不引入全文搜索依赖。

### config_json：只保存用户配置

采用有版本的 Rust 类型和平台子类型，创建/修改时校验默认值、范围、长度和未知字段，不接受任意 JSON。

例如 `{"v":1,"initial_import":{"mode":"latest","limit":20}}` 可映射首个平台的回溯方式；limit=0 仍建立去重基线。其他平台自行声明支持的模式和限制，不能把 1000 条、完整枚举或数字 ID 排序写成通用假设。

旧订阅缺少配置时保留不完整配置，next_scan_at=NULL；API 从配置校验结果派生 needs_configuration，不再另存同义布尔列。用户 enabled 与配置完整性相互独立。

### state_json：按职责分组的单条运行状态

建议结构，字段可按需要缺省：

```json
{
  "v": 1,
  "initial_scan_complete": false,
  "platform": {},
  "scan": {
    "attempt_at": null,
    "success_at": null,
    "failure_count": 0,
    "discovered_count": 0,
    "error": null
  },
  "profile": {
    "attempt_at": null,
    "success_at": null,
    "error": null
  },
  "manual_scan_requested": false
}
```

- platform 是由 Connector 版本化类型解释的游标/基线，不能含其他订阅的状态。
- scan/profile 分别保存内容扫描与资料诊断，保留问题定位能力，不再把每个值展开成表列。
- canonical_url 由 Connector 根据身份生成；确实无法从稳定 ID 本地构造的平台，可将已解析链接缓存到 profile 内。列表读取不得为生成链接联网。不单独占一个固定列。
- 手动扫描只保留一个待执行布尔值，多次点击合并为一次待执行请求；并发隔离交给 version，不再存两套请求序号。
- 不保存 Cookie、Token 或第三方响应全文，所有错误为脱敏摘要。
- API 可将 state 内容转换成清晰的 scan/profile 对象及既有兼容字段，Web 不需要理解数据库 JSON 存储格式。

这仍是一条订阅一行，更新范围只涉及该订阅；不是把全体订阅再次塞回同一份 Job JSON。没有筛选/索引需求的诊断值先归组，未来出现实际查询需求再增加有依据的列或索引。

## 4. 与 Intake 的关联

继续保留 `intakes`，去重键保持 `(owner_user_id, provider, source_key)`。同一平台同一作品可被作者订阅、合集订阅等多个来源发现，但仅下载/审核一份。

新增关联表 `subscription_intakes(subscription_id, intake_id)`：

- 两列均为外键，联合主键去重，并为反向 intake_id 查询建索引。
- 同一作品被第二个订阅发现时追加关联，不重复建立 Intake 或再次下载。
- 订阅内容数通过关联表聚合未隐藏 Intake，固定数量 SQL，不做逐订阅 N+1。
- origin_job_id / origin_key 保留首次发现来源和旧历史，不将它们继续作为跨平台订阅身份。
- 暂停订阅不删除已发现内容；隐藏历史不删关联或破坏去重。
- 新平台可能一条内容包含多个媒体，继续采用现有媒体数组和人工选图。

## 5. Connector 能力契约

注册表按 provider 提供对应实现。第一版抽取下列职责，接口名可依当前 Rust 模块组织调整，语义必须明确：

| 能力 | 输入 / 输出 |
| --- | --- |
| descriptor | 平台名称、支持的主体类型、认证方式、首次导入选项与限制、默认扫描策略 |
| resolve_subject | 用户输入的链接或 ID → subject_type、稳定 external_id、canonical_url |
| validate_config | 请求配置 → 平台强类型配置；不合法则明确拒绝 |
| fetch_profile | 主体身份与认证上下文 → 名称、规范链接或独立资料错误 |
| discover | 主体、配置、旧平台状态、时间预算 → 完整/部分发现结果、规范内容 key/链接和新状态 |
| resolve_content | 平台内容身份 → 标题、作者身份、来源标签、媒体列表 |
| media_transport_policy | 允许的域名、认证头作用域、Referer、响应限制及重定向策略 |
| credentials | 从对应凭据实现取得请求所需上下文，不向业务层回显秘密 |

### 发现结果必须区分完整与部分

分页平台支持返回 continuation；单次 HTTP 成功不表示完整枚举成功。首次回溯只能在基线完整建立后标记完成，失败/部分页不能当成“没有新作品”。

可把已验证的发现条目及下一页游标在同一事务中提交，下一轮续扫；没有稳定续传能力的平台保留旧状态并允许幂等重扫。Connector 声明哪种方式可用，不能由通用层猜测。

规范内容 source_key、排序和去重基线由平台实现负责；统一服务负责 owner/provider 范围去重及 Intake/订阅状态原子提交。外部作者身份同样带 provider，不比较不同平台的裸 ID。

### 认证和错误

- 首个实现继续复用现有加密凭据存储，通过通用凭据解析边界接入，不因本次重构强行改写已有密钥和密文。
- 后续平台根据其实际机制接入公开访问、API Token 或平台登录态；认证存储实现可不同，统一服务只取得作用域受限的请求上下文。
- 未完成凭据功能的平台不能假装可用。descriptor 只描述已实现的认证能力，前端不根据 provider 名称硬编码输入控件。
- 错误统一为认证缺失/失效、限流（可带 retry_at）、暂时网络错误、来源不存在/不可访问、解析不兼容等安全类型；平台原文和秘密不进入日志/接口。
- 凭据不可用时记录阻塞原因，不伪造未发起的资料请求时间；不同阶段错误分开保存。

## 6. 调度与并发

统一 kind 建议为 `subscription_scan`，Job payload 仅含版本和 provider，例如 `{"v":1,"provider":"pixiv"}`；checkpoint 仅保留有界批次诊断，不再随订阅总数增长。

- 每平台一条周期 Job；首次迁入保留原扫描 Job ID，以免破坏旧来源记录，只迁 kind/payload/checkpoint 的职责。新增平台按稳定 provider 创建其共享 Job。
- Job 分类、注册、设置页任务说明/分组和配置映射必须同时适配通用 kind，旧平台的配置值无损映射，不能回退到意外默认频率。
- 首个平台默认仍每小时最多 10 位、单订阅尝试后 24 小时到期，fetch_intake 仍按当前链接批次处理。其他平台的频率、批次、退避由能力和配置决定，不共享固定 240/天假设。
- 各平台运行时保留低资源限制，不因为平台增加就启动无限并发 Worker。共享下载队列未来多平台并存时需加入按 provider 的配额/轮转，首期只有一个真实平台时维持现有领取语义。
- 平台限流仅推迟该平台后续请求，认证错误按凭据归属影响对应订阅，不能让其他平台一并失效。

### 使用一个 version 控制并发

每个平台只有一个共享扫描 Job，其有效 Worker lease 已提供平台内串行执行保证。因此不再为每条订阅保存一套 scan_lease_id。

1. 在短事务中核对 Job 的 running/worker_id，按 provider、next_scan_at 选择订阅，读取完整快照和 version；网络请求在事务外执行。
2. 完成时在同一 IMMEDIATE 事务内重新检查 Job lease、订阅 enabled、配置完整性及 version。均匹配才提交发现条目、关联、状态与下一次扫描时间，并递增 version。
3. 暂停/恢复、改配置和立即扫描均递增 version。扫描期间发生任何人工修改，旧结果整体丢弃、不创建 Intake、不覆盖新状态；下一次扫描重新执行。接受这类少量重复 HTTP 请求，避免再增加专门的配置版本、行租约和请求序号。
4. Job lease 过期即不得提交；新 Worker 按订阅现有状态重试。不额外引入单条订阅租约恢复定时器。
5. 同一批次同一订阅至多尝试一次。单条结果提交后更新的 version 不影响其他订阅。

新增/恢复等待对应平台下一批，普通积压不提前启动。显式“立即扫描”检查平台 Job 未暂停，设置 state.manual_scan_requested=true、next_scan_at=现在、递增 version 并通知 Worker；同一订阅多次待执行请求合并。

成功提交本次尝试（包括记录失败诊断）时清除快照中的手动标记。期间有新操作则 version 不一致，旧尝试不提交，新的手动标记和到期时间保留。批次收尾仅在存在启用、配置有效且有待执行手动标记的订阅时允许提前下一轮，不能被普通 Reschedule 覆盖；否则按平台原批次间隔调度。该检查可在当前平台到期范围内读取 JSON 标记，无需常驻扫描全表或新增序号列。

资料请求与发现请求各自保存成功/失败；支持独立资料请求的平台即使发现失败也可更新名称。失败不清空旧名称，不伪造历史资料时间，资料失败不增加内容扫描的 failure_count。不支持独立资料请求的平台可从内容响应更新资料，API 必须表达其能力，不补一个必然失败的请求。

## 7. 通用 API

新入口以内部订阅 ID 操作：

| 方法 | 路径 | 职责 |
| --- | --- | --- |
| GET | /api/subscription/providers | 当前已注册、可用平台及能力声明，无秘密 |
| POST | /api/subscriptions | provider、subject_type、subject 输入、config；解析身份后创建 |
| GET | /api/subscriptions | 当前 owner 的分页列表，支持 q、provider、enabled 过滤 |
| GET | /api/subscriptions/{id} | 单条配置与状态 |
| PATCH | /api/subscriptions/{id} | 启停、合法配置更新，提交 expected_version，冲突返回 409 |
| POST | /api/subscriptions/{id}/scan | 显式提前扫描 |

首次实施仍保持 ADMIN 及 owner 隔离，不顺便扩大权限。分页 `{items,page,page_size,total}`，默认 24、最大 100；q 去首尾空白、最长 200 字，按名称或 external_id 字面包含匹配；排序 created_at ASC、id ASC，所有筛选先执行再分页。

已有平台专用路由暂作兼容适配层：固定 provider 和 author 主体，解析其旧 artist ID 路径后调用同一 SubscriptionService，原列表数组和响应旧字段可保留。新前端使用通用 API；兼容层不保留第二套写入逻辑，后续删除需单独决定。

Intake 列表/详情响应增加本地解析的订阅/作者展示信息，前端不得为显示一页历史先下载全量订阅。既有 artist_id 过滤保留兼容，新增 provider、subscription_id 过滤；subscription_id 通过关联表过滤，不擅自改变内容去重或历史隐藏范围。

## 8. 迁移与兼容

当前最新迁移 0018，实施时使用下一空闲编号，预计 `0019_subscriptions`。原子建表、导入和切换，不修改旧迁移。

1. 停止旧进程并备份完整数据库；受控 Rust 数据迁移 hook 在同一 SQLite 事务内完成建表 SQL、v1 JSON 校验导入、关联回填、Job 切换和迁移记录，在启动服务/Worker 前执行。
2. 旧 watches 每项导入 provider=pixiv、subject_type=author；artist_id 经现有规则规范化写 external_id，旧回溯配置转换为该 Connector 的版本化 config；缺 backfill_count 的记录保留不完整 config，next_scan_at=NULL，由 API 派生 needs_configuration，不猜测配置。
3. 按 owner:artist 联结旧 checkpoint，保留名字、enabled、首次完成标志、state 中的扫描时间、错误、计数及独立 next_scan_at；缺 checkpoint 沿用旧默认。历史 created_at 优先取最早关联 Intake.created_at，回退旧扫描尝试时间，再回退共享 Job.created_at，注明是估计值；不使用来源作品发布时间。
4. 仅匹配相同 owner、provider、旧来源 Job/画师标识的 Intake 回填关联；无法匹配的记录保留为历史，不虚构订阅或删除内容。旧 Intake 去重键、媒体和审核结果不变，不重新首次回溯。
5. 旧 Job 保留 ID、paused、status、scheduled_at 和生命周期数据，仅迁移到通用职责；Job 租约恢复沿用原机制。不额外创建另一个同平台扫描 Job。
6. 新名称诊断字段留空，旧作品成功时间不能冒充资料请求时间。孤立 checkpoint 不生成订阅，输出脱敏数量，由升级前备份保留原文。
7. 非法 JSON、重复规范化身份、无效 owner/计数/版本均整批回滚并停止启动；不能悄悄当成空订阅。无旧 Job 的新库正常创建空表及首平台 Job。
8. 成功后只有订阅表是事实来源，不做 JSON/表长期双写、重启回填或读空即降级。迁移记录保证幂等。

回退须停止新服务并恢复升级前完整备份，不能仅退二进制或新旧服务并行写同库。备份后产生的新业务写入须单独评估，不自动覆盖。

## 9. 以后增加一个平台需要做什么

1. 实现 Connector 的身份解析、配置类型、资料/发现/内容解析及请求安全策略。
2. 注册 descriptor、实际认证方式和平台速率策略，接入相应凭据实现。
3. 为该 provider 创建一条共享扫描 Job，配置配额；共享发现、Intake 和审核逻辑复用。
4. 增加伪传输测试、认证/分页/限流/域名安全测试，取得可用条件后再开放平台入口。
5. 如需特殊输入或媒体展示，增加受能力约束的局部组件；不另做一套订阅页面。

通常无需新增订阅表、改公共主体 ID 类型、改通用 CRUD 或再建一套导入审核服务。若新平台具有现有契约无法表达的真实能力，再扩展契约，不预建大量空插件、无业务含义字段或任意脚本配置。

## 10. 实施阶段和验收

1. 通用身份/表/关联与迁移测试。
2. ConnectorRegistry 和首个平台适配，抽取 SubscriptionService、通用扫描 Handler；接通共享 fetch_intake 的 provider 分派，不只把数据库改成通用列名。
3. 通用 API、分页与兼容适配层；名字和内容诊断分离。
4. 前端按能力创建/展示订阅，待确认与历史不再依赖全量画师列表。
5. 文档和 AGENTS.md 在实现后同步当前事实；更新方案完成状态。本阶段只有首个平台对用户开放。

验收必须包含：

- 原数据/无 checkpoint/缺回溯/暂停/空库/非法旧 JSON/重复身份/事务失败/幂等；不重复回溯，不改变既有待确认或已入库结果。
- 第二个测试用 FakeConnector（不访问外网、不在产品列出）使用非数字 ID、不同认证需求、分页续扫和不同频率；证明服务层、表、API 与前端无需平台分支即可处理。
- 相同裸 ID 的不同 provider/subject_type/owner 隔离；链接与 ID 解析为同一稳定身份。
- 多订阅发现同一内容只生成一个 Intake，但都有可查询关联；不同平台相同 source_key 不冲突。
- 过期租约、扫描中暂停/恢复/改配置/手动扫描，旧结果不能覆盖新操作。
- 资料/内容成功失败组合、限流不牵连别的平台、认证/下载域名和头部不泄漏。
- 首个平台现有小时批次和暂停行为不退化；新增平台独立策略、队列公平性在真实接入时验收。
- 大量订阅时到期查询使用索引，分页和聚合统计无 N+1；只展示实测规模/环境，不声称低配生产峰值已有保证。

验证：cargo fmt --check、cargo check、cargo test；Web 单元测试、类型检查、构建；git diff --check。新增真实平台的在线验收单独执行，不把 FakeConnector 或跳过网络测试视为真实平台可用。

## 实施验证

2026-10-25：服务端格式、编译检查及测试通过（226 通过、2 忽略）；前端类型检查、41 项单元测试及生产构建通过。使用隔离示例数据检查分页、创建表单和历史订阅筛选，未迁移实际业务数据库。升级前备份数据库，启动时自动执行 0019；回退需要同时恢复升级前数据库，不能只回退程序。
