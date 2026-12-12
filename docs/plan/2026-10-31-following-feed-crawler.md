---
name: Following Feed And Unified Crawler
status: completed
completeness: complete
completed: true
created: 2026-10-31
updated: 2026-10-31
---

# 关注动态与全局统一爬虫方案

## 1. 决策与实施边界

全局爬虫重构已于迁移0022实施；通用加密KV模型在0020/0021实现。下文保留原设计及验收边界，当前精确实现与已验证范围见末尾实施记录和 docs/server/subscriptions.md。旧画师订阅、分平台 subscription_scan 和独立 fetch_intake 调度已移除，不能同时启动两套爬虫。前端改造独立见 [Web Plan](./2026-10-31-web-following-feed-crawler.md)。

最终目标：用户在 Pixiv 管理关注关系，Picfolio 使用已保存的 PHPSESSID 定时发现关注用户的新作品，下载到候选区，由人工确认后同步入库。

- 全系统只有一条爬虫周期 Job，不按 Cookie、用户、平台、画师、作品或阶段创建 Job。
- 一条 Job 内串行执行动态发现、作品解析、图片下载；发现和下载有独立周期、配额和检查点。
- 删除 subscriptions 和 subscription_intakes，不以改名建表、Job 中画师数组或隐藏订阅的方式保留旧体系。
- 复用 external_credentials、jobs 和 intakes，不再新增表，不新增 Pixiv 专属候选字段。
- 仍只开放已实现的平台。Connector 保留可扩展的关注动态、内容解析和安全下载边界，不能将未来平台描述为已支持。
- 保留待确认、部分选图、Tag、差分组、同步审核入库、历史和失败重试。
- 保留轻量 HTTP 客户端；不引入浏览器扩展、无头浏览器、账号密码登录或额外依赖。

## 2. 上游验证前置条件

Pixiv 官方说明关注动态可按时间展示相关作品，综合动态包含多种作品类型，且受浏览设置影响。参考 [Following feed 官方说明](https://www.pixiv.help/hc/en-us/articles/60505548259993-What-is-the-Following-feed)。本方案只消费“关注用户的插画／漫画”范围，不把综合推荐、小说、自己的投稿或系列动态自动视为目标来源。

官方产品说明不等于稳定的公开 API 契约。正式重构前用现有 Cookie 做只读最小验证，禁止记录凭据或上游全文：

1. 确认浏览器关注更新对应的 HTTP 入口、请求参数、分页方式、作品 ID 和作者信息；候选为网页关注更新 AJAX，端点以实测为准。
2. 对比第一页、第二页和重复读取；验证排序、置顶／重复项、空页和结束标记，确定有没有稳定续传令牌。
3. 用账号有权查看的受限作品验证列表可见性和后续原图获取；公开／非公开关注及账号浏览设置的影响分别记录。
4. 验证凭据所属的稳定平台账号 ID，不能仅从 Cookie 字符串猜测；确认 Cookie 失效和响应格式变化的判定方式。
5. 确认历史可访问范围、页大小、单页响应体积及过滤能力。验证不支持时明确缺口，不能静默切到推荐列表或匿名结果。

不承诺关注动态提供完整历史，不承诺新关注画师的旧作品自动补齐，也不跟踪旧作品换图。没有稳定分页时采用下文保守重扫策略，不能承诺绝对不漏。降低发现请求量不能替代线上 DNS、代理、TLS 和出口故障的排查。

## 3. 实体和持久化归属

| 实体 | 存储 | 职责 |
| --- | --- | --- |
| 已连接账号 | external_credentials，同一用户同一平台允许多条 | 每份凭据各自保存加密秘密、动态同步配置和状态；不是独立 Job |
| 全局爬虫 | jobs，固定一行 | 调度、暂停、租约、两阶段配额和全局退避 |
| 来源作品候选 | intakes，一条链接一行 | 去重、解析、逐图暂存、重试、审核和导入结果 |
| 正式媒体 | 现有 items、Tag、差分组关系 | 沿用现有原子入库和全局 hash 去重 |

### 3.1 删除的表

- 删除 subscription_intakes，然后删除 subscriptions。
- 不迁移旧画师启停、回溯数量、画师游标、头像和资料缓存为新同步配置。
- 不根据旧订阅自动在 Pixiv 添加关注；用户自行管理 Pixiv 关注列表。
- 旧订阅缓存不再读取；升级事务中不做递归文件清理。以后清理该独立缓存目录，不触碰 intake-staging 或正式图片。

### 3.2 扩展现有 external_credentials

迁移 0020/0021 已先行建立统一加密 KV 凭据模型，一份可包含多个 Cookie 或其他认证字段，用法由各平台代码固定解释。详见 [Data Model](../server/data-model.md#external_credentials)。本方案下一阶段只扩展同步属性，不再创建凭据表或增加 artist_id。同步目标为独立凭据 ID，任何凭据数量都只共用一个 Job。

| 字段 | 类型／默认 | 含义 |
| --- | --- | --- |
| id | 现有 TEXT 主键 | 稳定凭据身份；新建 UUID，删除重建得到不同 ID |
| owner_user_id | 现有 INTEGER，关联 users | 候选权限边界，同一 owner 可有多份凭据 |
| provider | 现有 TEXT | 平台标识；平台代码解释加密 KV 的认证用法，不存在用户可选类型 |
| display_name / is_default | 现有字段 | 凭据显示名及旧调用默认选择；同步显式选凭据，不只扫描默认项 |
| encrypted_secret | 现有 TEXT | 加密 KV 集合；Pixiv 包含多个 Cookie，其他平台按代码要求存字段，不回显值 |
| created_at / updated_at | 现有 INTEGER | 凭据创建／最近编辑时间；后台扫描不更新它们 |
| sync_enabled | 新 INTEGER NOT NULL DEFAULT 0 | 用户明确开启关注动态同步；CHECK 为 0 或 1 |
| sync_config_json | 新 TEXT NOT NULL DEFAULT '{"v":1,"initial_limit":0}' | 强类型、带版本的账号同步配置 |
| sync_state_json | 新 TEXT NOT NULL DEFAULT '{"v":1}' | 当前账号身份、动态边界和脱敏诊断 |
| next_sync_at | 新 INTEGER，可空 | 账号下次允许发现动态的时间；NULL 表示未开启或被认证／配置问题阻塞 |
| version | 现有 INTEGER NOT NULL DEFAULT 0 | 非负乐观版本；凭据、配置、启停和扫描提交均递增 |

JSON 字段增加 json_valid 和 object 类型 CHECK。增加 `(next_sync_at, id) WHERE sync_enabled=1 AND next_sync_at IS NOT NULL` 到期索引。没有新增逐凭据定时器或租约，实际执行权始终来自全局 Job。上述 sync_* 和 next_sync_at 尚未实现，不属于 0020。

sync_config_json 示例：

```json
{"v":1,"initial_limit":20}
```

- initial_limit 为首次收集的作品链接数，范围 0–1000，不是图片数量。默认 0 表示建立当前边界、只收集之后更新，不回溯全部关注历史。
- 只有未开始初始化时可直接修改首次数量；初始化中或完成后修改需要明确的“重新建立基线”操作，不因更新 Cookie 自动触发。
- 重设不删除已有候选，也不扩大 intakes 去重范围；不自动重试已拒绝、已隐藏或终态失败的旧候选。

sync_state_json 的职责分组：

| 属性 | 用途 |
| --- | --- |
| v | 状态版本 |
| account_key | 经验证的稳定平台账号 ID，无 Cookie；防止更换账号后沿用旧游标 |
| initial.complete / initial.remaining | 首次基线是否完成，以及剩余回溯链接数量 |
| cursor.committed | 上次完整同步的边界和有界重叠 ID 集合，由 Connector 强类型解释 |
| cursor.pending | 未完整完成的一轮状态，例如扫描起点、稳定续传令牌；不把普通页号当作可靠令牌 |
| scan.attempt_at / success_at | 最近尝试／完整成功时间；部分页提交不冒充完整成功 |
| scan.failure_count / error_code / error | 有界失败计数与脱敏分类、摘要 |
| scan.gap_detected | 已知历史范围不足或达到保护上限，不能确认是否补齐 |
| manual_requested | 用户显式请求提前发现，多个待执行请求合并 |

所有 ID 集合、令牌长度和序列化状态大小必须设置上限，建议每行状态不超过 64 KiB。不能保存全体已关注用户、全部历史作品 ID 或上游响应。详细上限由 Connector 验证结果确定并测试。

**Cookie 更新与账号切换：**保存新 Cookie 时递增 version，旧在途结果不得提交。对同一凭据、同一已验证账号保留游标；尚未验证新 Cookie 前不猜测身份。发现账号变化时进入 account_changed 阻塞，要求用户确认重新建立基线。只阻塞使用该凭据的远程工作，不影响其他凭据；删除凭据不删除 Intake 或 Item，也不自动换用其他凭据。迁入旧 Cookie 默认关闭动态同步，由用户选择首次数量后开启。稳定 id 和 version 防止删除重建的旧结果误提交，无需再增加 generation。

### 3.3 jobs：只保留一条爬虫任务

目标固定身份：`id=periodic-crawler-0`，`kind=crawler`，`trigger_type=periodic`。不是在内部再创建两个子 Job；旧 handler 中可复用的方法只是普通函数调用。

| 字段／属性 | 用途 |
| --- | --- |
| payload | 仅版本，如 {"v":1}；不保存账号列表、Cookie 或作品队列 |
| checkpoint.v | 调度状态版本 |
| checkpoint.next_discovery_batch_at | 全局下一次发现批次时间；账号积压不会触发立即续跑 |
| checkpoint.next_download_at | 全局下一次下载批次时间，不因队列积压持续提前 |
| checkpoint.last_scan_credential_id / last_download_owner_id | 发现按凭据轮转、下载按 owner 轮转，防止单一凭据／用户占满配额 |
| checkpoint.first_phase | 下次先执行哪个阶段，预算耗尽时避免长期饿死另一阶段 |
| checkpoint.provider_backoff | 按已注册平台保存有界 retry_at 和安全错误码，发现／下载共同遵守 |
| checkpoint.counters | 最近一轮与累计发现链接数、处理链接数等诊断；不是无限任务总体进度 |
| scheduled_at | 全局 Job 下次应被领取的时间 |
| paused | 暂停整个爬虫；不会影响已经暂存内容的本地人工审核 |
| worker_id / heartbeat_at | 沿用现有 Worker 租约和独立续约，防止多 Worker 同时运行 |

账号游标只在凭据行中，不把全部账号状态重新聚合到 checkpoint。旧扫描／下载 Job 的业务诊断留在历史日志或升级前备份，不伪造合并后的累计成功数。

### 3.4 intakes：不重建、不新增字段

| 字段 | 新流程含义 |
| --- | --- |
| owner_user_id | 候选属于哪位用户；查询与审核继续 owner 隔离 |
| provider / source_key | 平台和规范作品 ID；唯一键继续为 owner/provider/source_key |
| source_url | 作品页面链接，沿用安全规范化规则 |
| origin_job_id | 新发现固定关联全局爬虫 Job |
| origin_key | 新记录为 following_feed，表示发现入口；不再当作作者 ID |
| metadata_json | 标题、author_key、可得的 author_name、来源标签，以及发现时的 credential_id；无 Cookie |
| status / attempt_count / next_retry_at / error | 沿用链接处理状态与失败退避 |
| media_json / media_count | 沿用每张图的地址、暂存路径、成功状态和重试信息 |
| review_decision / import_options_json / reviewed_* | 沿用人工审核、选图、标签和分组选项 |
| state_version / fetched_at / history_hidden_at | 沿用并发提交、暂存完成时间和历史隐藏 |

旧 origin_key 保持历史值，不批量改写成 following_feed。作者过滤优先 metadata.author_key，不能再无条件把 origin_key 当作者。迁移前有必要时只为能明确确认的旧画师记录补齐 author_key；新动态候选没有作者时显示未知，不能请求全体作者资料或拿 owner ID 代替。

新候选通过 metadata.credential_id 记录发现凭据，下载前核对其 owner/provider；删除或身份变化时明确阻塞，不能静默回落其他账号。同一 owner 多 Cookie 发现同一作品仍只建一条 Intake，不覆盖已有来源凭据。旧候选没有引用时，统一爬虫迁移仅将它绑定到当时明确的同 owner/provider 默认项；无默认则保留阻塞，需显式选择。此绑定属于后续重构，本次 0020 不改变现有 Worker 按默认项读取的行为。

发现结果命中既有去重行时不清空审核、下载或历史状态，不复活 outside_backfill/before_start 等旧隐藏基线。保留现有基线的去重语义；若用户需要收集被旧基线忽略的作品，应另行明确支持受控恢复，不能借重构静默重排全部历史。

## 4. 单 Job 的调度

### 4.1 默认配置

以下均为目标配置，不代表已接入当前 config.toml：

```toml
[jobs.kinds.crawler]
max_batch_seconds = 60

[crawler]
discovery_interval_seconds = 3600
discovery_accounts_per_run = 10
discovery_pages_per_account = 2
discovery_budget_seconds = 30
download_interval_seconds = 1800
download_links_per_run = 10
download_budget_seconds = 30

[pixiv]
request_interval_ms = 3000
```

- 两阶段各最多 30 秒启动新单项，总批次最多 60 秒启动新单项；不是中断在途 HTTP 的硬超时。仍保留单请求超时和心跳续约。
- 每个账号每轮最多请求 2 页，整轮最多尝试 10 个账号；达到时间预算时实际可能更少。
- 下载配额是最多 10 个不同来源链接，不是 10 张图或 10 次 HTTP。多页作品支持逐图保存进度，在单张完成后检查预算，未完成的链接下批继续。
- 所有远程请求并发 1，默认上一次响应完成后再间隔 3 秒；不因 Worker 全局并发数为 2 而产生两个爬虫。
- 配置校验所有数量和间隔为正且在有界范围，时间加法防溢出；初始化 limit=0 是唯一特定零值语义。不安装新依赖。
- 废弃旧扫描／fetch_intake 配置块，不尝试把旧画师 24 小时频率误映射为动态同步周期。旧块存在时给出无秘密的明确弃用提示，目标默认值以新块为准。

### 4.2 每轮执行

1. 校验全局 Job 当前租约、暂停状态和 payload 版本，读取本轮预算。
2. 根据 first_phase 选择起始阶段，每轮翻转；某阶段尚未到期则跳过，不浪费另一个阶段预算。
3. 发现阶段按 next_sync_at 到期、轮转 credential_id 处理已开启的凭据。每凭据至多一次，不追着同一账号无限分页。
4. 下载阶段仅在 next_download_at 到期时运行，按 owner 轮转领取状态允许且重试已到期的 Intake，每个链接本轮至多一次。
5. 各阶段配额用尽后结束，不因为“刚好拉满 10 条”立即续跑。
6. 更新诊断和下一次全局执行时间，返回 Reschedule；不创建阶段 Job 或逐条任务。

账号发现尝试后将 next_sync_at 设为完成时间加发现间隔，包括部分分页和普通暂时失败。账号未被尝试则仍到期，但普通账号批次至少间隔 discovery_interval_seconds；通过 Job checkpoint 的 next_discovery_batch_at 控制，不让剩余到期账号触发立即续跑。初始化多页也在后续正常发现批次继续，手动“立即检查”例外。

发现需同时满足 next_discovery_batch_at 到期、账号到期和平台未退避；这保证“每小时最多 10 个账号”而不是每小时无限批次。

下载批次完成后将 next_download_at 设为完成时间加下载间隔；即使队列为空也如此。新发现、下载失败重试、服务重启都不提前重置下载批次时间，避免重启或新增记录形成突发请求。

### 4.3 全局唤醒时间

- 发现候选时间：存在可用开启账号时，为 max(下一发现批次时间、最早账号到期时间、相关平台退避时间)，多平台未来接入时分别计算再取最小值。
- 下载候选时间：存在可继续远程处理的候选时，为 max(下一下载批次时间、最早必要重试时间、对应平台退避时间)；已到期 queued 行不额外增加重试等待。
- 两类有效候选取最小值。没有可执行工作时按较短阶段间隔做一次轻量 DB 检查，不发网络请求，不用 30 秒持续空轮询。
- 批次时间、账号时间和人工请求并发更新时，最终调度在事务中合并；不能用旧结果覆盖人工写入的更早发现请求。
- 显式立即检查仅提前发现批次，不提前下载批次；全局暂停时拒绝，平台退避时返回阻塞原因，不绕过限制。
- 系统时钟回拨／前跳时校验未来时间是否超出当前配置允许窗口，告警并做有界重算；不得重置作品游标或重新回溯。进程内限速使用单调时钟。

## 5. 发现游标与首次回溯

### 5.1 首次开启

用户选择 N 条最近作品链接，默认 N=0。Connector 先建立本轮头部锚点，再按验证过的顺序处理：

- N=0：不下载头部历史，只保存有界边界；不枚举全站历史、不写海量隐藏 Intake。
- N>0：最多选择 N 个不同、支持的作品链接；命中已有 Intake 仍消耗本轮回溯名额，不为凑足 N 条新记录继续向更早历史扩大范围。
- 尚未达到 N 或已验证的列表结束时，保存部分状态，下轮继续；达到上游历史范围上限时显示实际数量和缺口，不伪称满足 N。
- 初始化期间的新投稿也要被后续头部重扫发现；pending 不能只向更老页移动而长期忽略新内容。

### 5.2 增量检查

- 每轮从最新页开始，过滤不支持的内容类型，按规范作品 ID 去重。
- 不仅凭最大作品 ID 或发布时间决定已处理；时间用于展示，不能作为可靠无遗漏保证。
- 使用上一完整成功轮次的有界锚点集合，并重读边界附近的完整页；不能遇到第一条已存在 Intake 就停止。
- 有稳定、经验证的续传令牌时，可以持久化 pending，在完成后将新轮次边界变为 committed。
- 只有易变页号时，跨轮从头重扫，并用有界窗口扩大方式尝试追到旧边界；页号仅为本轮提示，不作为可靠跨轮游标。
- 每次扩大仍受页数／时间配额限制。达到保护上限或旧锚点已超出上游历史范围则标记 gap_detected，显示同步可能不完整，不自动推进“完整成功”边界或无限追历史。
- 用户明确接受缺口、重新建立基线后才替换失效边界；已有 Intake 始终保留。

关注关系、过滤设置变化或上游重排可能改变结果集合，无法仅靠分页保证所有历史出现；最小验证需决定锚点和重叠窗口。发现和账号状态在同一事务提交；事务失败可重复请求，但不能只推进游标丢失链接。

## 6. 下载、错误与隔离

- 将现有 FetchIntakeJobHandler 的解析／暂存核心提取为普通服务；统一 handler 调用它，不能直接嵌套旧 execute 或保留旧 ensure_periodic_fetch_intake_job。
- 候选按 status 和 next_retry_at 领取，不使用“已完成最大 ID”跳过旧失败项；本轮已处理 ID 排除，owner 轮转保证公平。
- 保留已成功暂存媒体，失败只影响当前链接／媒体，最多三次自动尝试后终态失败。手动重试下载排队等待下一正常下载批次，不直接同步联网。
- 认证缺失／明确失效只阻塞所属账号；账号状态展示需更新 Cookie，不能把所有 403 都判成认证失效。
- 403／429 保守触发该平台统一退避，发现和下载都停止继续访问该平台；429 可采用合法且有界的 Retry-After。403 原因未明确时仍报访问拒绝，不能假定只是 Cookie 或限流。
- 普通网络失败不让其他账号／平台一起失败，也不阻止在退避允许范围内处理已有队列；连续网络失败达到保护阈值时给该平台本轮熔断，避免每条候选重复打同一故障出口。阈值和退避需有界、可配置，默认建议连续 3 次后等待至少下个下载周期。
- 不把因账号或平台阻塞而未真正请求的候选算作一次下载失败；不会批量耗尽后续候选的重试次数。
- 发现、作品解析、图片下载分别保留安全 error_code、HTTP 状态或 DNS／连接／TLS／超时／响应读取等可确定分类；不保存原始 URL、响应全文、Cookie、代理认证信息或未脱敏 source chain。
- transport 对可确定错误进行安全归类；不能靠未经检查的 error.to_string() 输出请求地址。已有“平台网络请求失败”历史无法追溯恢复具体原因。

人工确认始终是现有同步本地事务：Item、来源链接、Tag、分组和 Intake 结果一起提交；不等待爬虫、不新建 Job。暂停或暂时无 Cookie 不影响已经完整暂存内容的审核。保留爬虫标题命名、hash 复用不改名、回收站冲突、已有差分首图规则和暂存保护。

## 7. 并发、重启与资源

- 一个 Job 的 running/worker_id lease 确保只有一个有效爬虫执行者；继续每 15 秒独立续约，不能因网络 IO 或限速等待被误回收。
- 网络调用在数据库事务外。每页提交前在短 IMMEDIATE 事务内复核 Job lease、凭据 id/version、sync_enabled 和账号身份，再一起插入 Intake、更新账号游标和 version。
- 更新 Cookie、启停、重设基线与人工请求都递增 version；旧快照整体丢弃，允许少量幂等重扫，禁止旧响应覆盖新配置。
- 解析／下载同样复核 Job lease、Intake state_version 和凭据 id/version；凭据变化时旧结果不得覆盖当前状态。临时文件提交失败保留现有隔离／恢复策略。
- 重启保留发现边界、账号到期时间、next_discovery_batch_at 和 next_download_at；中断的下载按现有逻辑恢复，不从第一页回溯全部历史、不重下全部成功媒体。
- 重新保存同账号 Cookie 可以解除认证阻塞，但不自动绕过平台退避；已运行批次不会接收凭据明文作为 Job 参数。
- 一个爬虫不代表整个服务只有一个 Worker；缩略图等其他任务继续现有调度。本方案不改变图像解码内存上限或全服务 CPU 分配。
- 每页结果及时提交、逐图下载落盘、串行远程请求；仍可能整图缓冲和解码，不声称新增流式下载、硬性单图内存预算或强制批次超时。

## 8. API 契约与删除范围

现有 `/api/pixiv/session` 仅作默认 Pixiv 凭据兼容，通用多凭据管理已由 `/api/credentials` 提供。同步接口使用明确的凭据 ID，服务端核对 owner/provider；不继续用一位用户仅有一份会话的假设。更新／删除按版本使旧操作失效。

建议新增 ADMIN、owner 隔离接口（名称为目标契约，尚未注册）：

| 方法 | 路径 | 职责 |
| --- | --- | --- |
| GET | /api/credentials/{id}/sync | 当前用户该凭据的启停、首次数量、账号安全身份、扫描时间、缺口／错误与 version |
| PATCH | /api/credentials/{id}/sync | expected_version + enabled / initial_limit；校验平台支持能力和初始化状态 |
| POST | /api/credentials/{id}/sync/run | 为该凭据请求立即发现；合并请求，不创建 Job、不提前下载 |
| POST | /api/credentials/{id}/sync/reset | expected_version + 明确确认，重新验证账号／建立基线，保留候选和正式图片 |

版本冲突返回 409；缺凭据或不允许的初始化修改返回明确 4xx；暂停／退避返回 409 和安全原因。返回 pending 仅表示请求已登记，不能伪称已完成扫描。只有实际发现成功才更新成功时间。

删除 `/api/subscription/providers`、`/api/subscriptions` 全部路径及头像接口、`/api/pixiv/artists` 兼容 facade。Intake API 不再返回 subscriptions 数组，不接受 subscription_id 过滤；作者筛选可保留，来源改为动态／历史来源摘要。未知旧接口必须落入 `/api` 专用 404，不能落入前端 fallback。

Job API 将 crawler 派生为 background：可暂停／恢复、查看详情、失败重试和立即执行，不能取消／删除、不展示总体进度。全局立即执行只处理当前合法到期工作，不能绕过平台退避；若用户要提前发现，由 sync/run 明确登记。普通下载积压不提供隐式“全部立即下载”。

Connector 删除只服务于订阅的主体解析、画师配置、单画师资料／头像和全作品枚举入口；保留注册表和凭据解析边界，增加 discover_following + 强类型 state，继续复用 content、download 和 URL 安全策略。平台模块不访问数据库，也不自行创建 Job。

实施同步更新 main.rs、handler/service/worker 注册、权限与派生字段、activity-api 示例、前端类型、测试和当前实现文档。不要保留 dead handler、自动建旧 Job 的启动钩子或旧生产配置映射。

## 9. 升级与回滚

通用凭据与 KV 模型已先行使用 0020/0021，全局爬虫重构预计从 0022 开始，若已有新迁移必须顺延；不得改写已应用的旧迁移。

停止旧进程，备份完整数据库，启动新进程时在 Worker 运行前，以单一事务完成：

1. 增加凭据同步字段和索引，Cookie 密文、owner 和更新时间不变；默认关闭同步，状态为空，不继承画师基线。
2. 为能够明确确认作者身份的旧 Intake 补全必要摘要，不删除、重排或重新激活任何候选。
3. 创建全局 crawler Job，将关联旧 subscription_scan／pixiv_artist_scan／fetch_intake Job 的 origin_job_id 改指它；旧 origin_key 保留。只处理确定属于本爬虫体系的后台 Job，不删除一次性 Job 或其他业务任务。
4. 旧下载 Job 的暂停状态必须保留为全局暂停；旧扫描单独暂停的含义不能直接变为“禁止已有下载”，由默认关闭账号动态同步承接。任一旧平台退避在全局 checkpoint 中保守保留，下载批次时间不早于旧下载 Job 的有效 scheduled_at。
5. 初始化全局两阶段时间和有界 checkpoint；不拼接旧画师数组，不虚构旧累计计数；严格校验旧状态，无效数据导致事务回滚和明确错误，不静默清空所有队列。
6. 删除已替代的后台 Job 行，先删除 subscription_intakes、再删除 subscriptions，记录迁移版本。

迁移不删除正式媒体、Tag、差分组、待审文件、已下载媒体或隐藏去重记录。旧候选积压按原状态继续处理，管理员可暂停全局任务或使用现有历史管理；不能将“删除订阅”解释为“删除队列”。删除关联表后移除读它的所有 SQL。已有来源链接／作者信息仍供审核显示。

迁移成功后启动钩子只 ensure 全局 Job，重启不能恢复旧两种 Job。用户启用动态同步后按选择建立新边界。回滚必须恢复升级前数据库备份并配套旧二进制，不允许新旧进程同时写库或只回退程序。

## 10. 验收与验证

### 最小上游验证

- 只读验证入口、分页、受限内容和稳定账号身份；保存脱敏结论，不将真实媒体、Cookie 或生产路径写入仓库。
- 确认网页筛选与接口结果一致，不能把 HTTP 200 + 登录页／匿名结果当作有效动态。

### 数据库与调度

- 空库／真实结构升级后订阅两表不存在，全局爬虫只有一行；重复启动、多个 Cookie、多个 Worker 都不增加爬虫 Job。
- 迁移保留既有 Item、Intake、媒体状态、Cookie 密文和 Job 引用，故意失败时整体回滚；旧启动钩子不能再建扫描／下载 Job。
- 通过可注入时钟和 FakeConnector 验证小时发现／半小时下载独立到期，配额满不立即续跑、普通入队／重试不提前唤醒。
- 预算耗尽、多个账号积压、单账号多图、部分下载、认证失败、403／429 和网络故障下都无饥饿／忙循环，未请求项不增加失败次数。
- 暂停、立即检查、凭据更新、重设基线、lease 过期、重启均不丢游标／覆盖新状态；更新凭据不重新下载成功图。

### 游标与审核

- 首次 0／N、重复页、边界页重复作品、分页期间新投稿、跨轮续扫、旧锚点消失和历史范围不足均有验证。
- 每页数据库提交与游标更新原子；中途崩溃不会跳过链接；易变页号不冒充稳定游标，缺口明确展示。
- 相同链接唯一、已拒绝／隐藏不复活，旧失败仍可被领取；同步入库的命名、Tag、部分选图、hash 和差分事务规则不变。
- API／日志只含脱敏诊断，用户不能读写其他用户同步状态／候选，未知旧 API 为 JSON 404。

服务端执行 `cargo fmt --check`、`cargo check`、`cargo test`；前端联动执行对应测试、typecheck 和 build；提交前 `git diff --check`。无授权不安装依赖、不改 lockfile、不打 tag。

实施已完成并同步更新 Agents.md、docs/common/session-decisions.md、docs/server/{architecture,api,data-model,subscriptions,operations,development}.md 以及 Web 文档，当前实现边界以实施记录为准。

## 实施记录（2026-10-31）

0022 已实现全局 crawler、凭据同步状态、旧订阅移除与候选保留；Web 已切为收集和凭据动态设置。当前字段、API、配置和边界以 docs/server/subscriptions.md 及当前源码为准。上文为设计时记录，不再作为“尚未注册”的当前说明。

实际Pixiv接口为 follow_latest/illust，页号无稳定快照；每轮重读头部，头部变动时重新从第二页收敛，跨轮页号只作有限提示；边界重叠/终页/窗口上限单独处理，不能保证上游任意重排或删除下的完整历史。已实测身份、前两页、重复第一页、受限作品详情；没有穷尽公开/非公开关注和浏览设置组合，未遍历终页。未新增 Retry-After 响应解析，403/429 采用配置周期的保守共享退避。旧候选未明确绑定凭据时显示阻塞，尚无重新绑定凭据的UI。当前这些边界不应描述为已验证或已支持。

## 2026-11-01 简化扫描起点

最新决定：最后扫描作品 ID 只读，取消 ID／页码编辑，通过重新建立基线重新开始；0只建立当前起点，N回溯最近N个作品，候选和图片保留并去重。增量遇到已保存 ID 即停止，完整后保存本轮首页首个 ID，内部有限分页接续保留。旧 anchors 数组兼容首项读取，新写入单项，overlap_page 仅保留序列化兼容。接口与当前行为见 docs/server/subscriptions.md。

## 2026-11-01 统一执行周期（覆盖原独立计时方案）

同一轮固定先发现再立即下载，不保留独立下载时间或 first_phase 交替。interval_seconds 默认3600，整轮完成后计算下次执行；阶段数量配额/预算、账号轮转、平台退避仍保留。checkpoint v2 使用 next_run_at，兼容读取旧v1但不再输出旧计时字段。配置兼容旧 discovery_interval_seconds，旧下载间隔不再生效。详情仅展示下次收集，当前准确行为以 docs/server/subscriptions.md 为准。
