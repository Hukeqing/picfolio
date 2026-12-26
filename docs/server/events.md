# 持久化内部事件与延迟 Hook

`server/src/events/` 提供事务内记录、延迟处理、有限重试的内部事件。事件保存于 SQLite `internal_events`，由唯一的 `dispatch_events` Job（`periodic-dispatch-events-0`）批量处理，不按事件或 Hook 创建 Job，不为渠道单独创建 Job。当前注册 Telegram 的规划、发送、命令与通知 Hook；没有匹配代码内消费者时不写事件。

## 处理链路

```text
业务事务执行校验与写入，记录实际变化 Item ID
  → 在同连接同事务写 internal_events 并提前待运行的分派 Job
  → commit 成功后唤醒 Worker
  → 唯一 Job 按 next_attempt_at 和状态选择到期事件
  → 持久记录消费者本次尝试，释放数据库连接
  → Hook 查询当前图片、Tag、规则及权限，判断并执行
  → 保存消费者结果，结束事件或安排重试
```

每次实际修改独立 event_id，不合并、不因后续修改重新计时。批量操作每条最多256项，按块写入、共用 operation_id，各块在业务同一事务内全部成功或全部回滚。TagChanges 仅在一次操作内去重 Item，不采集历史标签快照。

事件写入失败会使业务回滚；增加数据库写入和请求耗时，不能声称对主操作零影响。Hook 的失败、跳过或重试耗尽不影响已提交业务。普通上传的 Item INSERT、重复 hash 的复用/恢复也采用显式事务；Eagle 仍按原逐项事务，审核入库仍原子提交所有 Item、来源、Tag、分组与 Intake 结果。

## 配置与时间

```toml
[events]
delay_ms = 3000
max_retries = 3
terminal_retention_days = 7
failed_retention_days = 30

[jobs.kinds.dispatch_events]
batch_size = 32
max_batch_seconds = 5
```

- delay_ms 范围1–60000；max_retries 范围0–10；保留天数1–365。修改需重启，新配置只影响新事件的延迟/重试上限；保留策略用于现存终态记录。
- occurred_at、trigger_at、next_attempt_at 和事件生命周期时间使用 UTC Unix 毫秒。trigger_at 在事务尾部记录时计算为 occurred_at+delay_ms，之后不变。精确起点是记录时刻，长事务提交时可能已到期，不宣称提交后再等待完整3秒。
- Job scheduled_at 沿用 Unix 秒，事件截止时间向上取整，可能额外等待不足1秒；回调前仍检查毫秒截止时间，不提前执行。系统时钟跳变、Worker 忙和外部请求都可能改变实际等待时长。
- 批次默认32条事件、5秒协作预算；显式配置复用 Job 的1–100条、1–60秒校验。每次事件结束才检查预算，不能强制中断单个回调。
- 旧 events.worker_concurrency / max_pending_events 已移除。复用现有 Job Worker，并保持整体只有一个分派 Job 的活跃 lease；每次最多两个独立事件并发，单事件内消费者串行。分派批次使用有界执行线程桥接异步网络 Hook，等待在途执行结束后才归还 Job lease；不会为每个 Bot 或每条订阅创建线程。

无活动事件时每60秒兜底；事件入队事务可提前 queued/retrying Job 的计划时间，提交后用内存通知唤醒。运行 Job 的最后 requeue 用原子 SQL 重查最早事件时间，避免并发入队被旧计划覆盖。JobService 对未暂停的事件 Job 允许最小100ms等待，其他 Job 保留原有30秒最低等待策略；全局等待可能因事件 Job 更频繁，但其他任务的可领取时间不变。

## 消费者契约

在 main 构建 EventSystem 时 register，build 后注入 ItemService、ItemTagService，并把 EventDispatcher 注册到 JobWorker。消费者 key 是最多64字符的稳定 ASCII 标识，最多64个消费者，不按频道规则或收件人注册。类型、event_id、operation_id、actor_id 和 occurred_at 保持不变；actor_id 只用于诊断，不能替代当前权限检查。

消费者快照、状态、attempt_count、下次时间和受控错误码保存为类型化 consumers_json。事件 payload 最大64 KiB，消费者状态最大32 KiB。不跨消费者统一重试：A 成功、B 失败时只再次调用B。缺少原消费者、版本不兼容或无效存储进入失败状态，新注册消费者不追溯旧事件。

Hook 返回：

| 结果 | 行为 |
| --- | --- |
| Succeeded | 成功，不再调用 |
| Skipped(code) | 当前条件不满足，终止该消费者 |
| Retryable(code) | 未耗尽则退避重试 |
| PermanentFailure(code) | 立即终止该消费者 |
| Continue(at) | 保存进度后在指定毫秒时间继续，不消耗故障重试 |
| Defer(at, code) | 因限流/资源等待延期，不消耗故障重试 |
| Suspend(code) | 挂起等待显式处置，存在未来有效期时可到期检查 |

默认最多首次+3次重试，间隔5秒、30秒、120秒；第n次重试（n>=4）等待 min(5×6^(n-1),3600)秒。尝试次数在调用前持久增加，因此记录后、实际调用前崩溃也消耗一次机会。fault_retry_count 独立累计故障重试，retry_count 为消费者故障重试数的最大值，Continue/Defer不增加它；旧记录兼容按attempt_count恢复；max_retries=0时首次失败即结束。重试改变 next_attempt_at，不改变 trigger_at。

任一消费者失败且其余都结束，事件 failed；否则有成功则 succeeded，全跳过则 skipped。异常 panic 按可重试失败处理；Rust 默认 panic hook 仍可能输出 panic 文本，回调不能在 panic 中包含秘密。不隔离 abort、OOM 或无限阻塞，网络 I/O 必须设置超时。

## 租约、重启与关闭

每次 Worker 领取使用新的 lease 标识，沿用现有15秒心跳和60秒失效回收。事件领取、尝试记录、结果写入及维护都检查当前 running Job 的 lease，旧线程不能覆盖新持有者的结果。新 lease 只恢复属于旧 lease 的 processing 事件，保留已完成消费者与已消耗次数；网络 Hook 读取 sending/unknown 证据后挂起，不能当作明确失败盲目重发；活跃持有者不被另一实例随意重置。

数据库记录可跨重启保留，关闭不清空积压；没有新的阻塞式事件排空流程，沿用 Job 生命周期。已开始的外发不能靠数据库 lease 中断，重启后也可能重复调用。基础设施错误走 Job 自身的3次重试，失败可在设置页重试，服务启动也恢复终态分派 Job，保留 paused；不会因基础设施重试统一增加事件消费者次数。

队列不再按内存容量丢弃事件。活动积压保存在磁盘，磁盘写满会影响业务事务。成功/跳过默认保留7天、失败30天，每批最多清理200条，不删活动记录。暂停或失败期间不会清理。尚无容量上限或独立指标服务；渠道网页提供受限事件记录与恢复操作。发送记录 retain 保留长期去重证据，90天后分批裁剪正文，不按普通事件保留期删除。

## 生产路径与边界

| 类型 | 当前记录路径 | 载荷 |
| --- | --- | --- |
| ItemTagsChanged | 批量 Tag 同步、内部 bind_tag（含 Eagle）、审核绑定、图片合并新增绑定 | 实际变化 Item ID，无历史快照 |
| ItemsImported | 普通上传、Eagle/按时间入库、审核入库 | Item ID 与 Created / Reused / Restored |
| ThumbnailGenerated | 缩略图生成成功；不需要独立缩略图的小图在创建入库时记录 | Item ID |

无变化保存、重复 Tag 绑定和失败事务不产生事件；审核标签/入库分别记录、共用 operation_id。显式回收站恢复、Tag 定义改名/合并/删除/父级变化、差分组结构变化和不支持类型重分析仍未增加通知，不代表全库审计。

每次执行或重试都必须读取当前状态。加错后撤销可被检查跳过，但检查后再撤销或消息已送达时不能保证撤回。外发成功、落库前崩溃可能重发，Hook 必须幂等；批量部分成功也要按 Item 处理幂等。event_id 只能帮助同一事件重试去重，不同事件涉及同一图片时仍由频道层决定业务去重策略。

设置页展示一个 background“事件调度”任务，支持暂停/恢复、排队时立即执行和失败重试，不可取消或删除。“立即执行”不绕过事件截止时间。Job checkpoint 记录本批 processed 和更新时间，progress_message 为本批摘要；没有总体进度语义。渠道 API 与 manage_channels 权限提供事件查询和显式恢复；没有新增消息中间件或依赖，尚无生产性能基准保证。


## 上下文、派生事件与发送证据（0021）

EventOptions 可显式指定 trigger_at、parent_event_id、dedupe_key、expires_at 和 retain。事件入队与消费者 progress/result 在 EventContext.transaction 中同事务提交；上下文检查当前 Job lease、事件 version 和 processing 状态，旧执行者不可覆盖新结果。消费者回调后运行时重新加载已提交进度，避免旧快照覆盖。网络操作不得持有数据库连接。

固定根 Hook 以小批游标在当前条件下规划，每个订阅/目标/图片生成立即到期的发送子事件，默认3秒只作用于根业务事件。子事件最多64KiB，整个消费者状态最多32KiB；发送步骤和平台确认信息嵌在 consumers_json，无第二执行表。渠道共用规划层忽略差分组非首图事件；首图触发时整体推送活动成员，分批记录每批全部平台消息 ID，业务事件本身仍保留实际变化的 Item ID。去重键只对同一订阅、频道、图片生效；不同订阅独立。发送前事务预留实际 chat 的节奏并保存 sending、确认后保存 message_id，断线/中断不能确定结果时挂起 unknown，明确失败才自动重试。过期 unknown 保留证据且不循环领取。

带 expected_version 的管理操作实现乐观并发；retry保留成功步骤、刷新有效期并重置故障预算；cancel不撤回在途平台请求，保留unknown；resolve_sent/resolve_retry要求显式确认。正文归档后禁止重发。细节及残余外部副作用竞态见 [Telegram Channels](./channels.md)。

Telegram 节流参数由事件调度 Job 的 execution_config 持有，每批领取时固定快照；配置修改下一批生效。普通渠道推送无固定过期时间，命令与测试仍为5分钟；迁移 0027 取消旧活动普通推送的固定期限。正常排队与实际平台429分别使用 send_pacing 和 rate_limited，不消耗故障重试。

缩略图文件写入成功后记录 ThumbnailGenerated 事件；文件和事件不属于同一个事务，进程在两者之间中断时可能漏发。任务报告入队错误并按现有失败机制重试；不会追溯历史文件。

## 分派写锁范围

渠道规划每次最多推进 8 步，独立于 Job 的事件批量。先在同一只读快照中查询订阅、检查缩略图和渲染模板，再升级为写事务，校验租约与事件版本，原子保存待发送事件和游标。升级遇到 SQLite 写冲突时丢弃准备结果，从原游标用新快照重算最多 2 步。再次冲突则记录 event_plan_conflict，先获取写锁，仅重算并提交 1 步。回退失败走原有事件错误处理。

保留期清理先只读筛选待删除和待归档记录，无候选时跳过清理写事务。有候选时取得写锁后再次校验租约和清理条件，仅处理本批选中的 ID。
