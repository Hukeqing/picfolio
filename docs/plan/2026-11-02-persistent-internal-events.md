---
name: Persistent Internal Events
status: completed
completeness: complete
completed: true
created: 2026-11-02
updated: 2026-11-02
---

# 持久化内部事件与单 Job 调度方案

本方案已实施。承接[第一阶段](./2026-10-25-internal-event-system.md)，替换进程内延迟队列；当前运行行为仍以 [Internal Events](../server/events.md) 与源码为准。迁移0020创建事件表并限制分派Job唯一性；不新增事件API。

## 1. 已确定的行为

- 每次实际业务修改产生独立事件，不跨操作合并、不因后续修改重新计时。无变化的保存不产生事件。
- 事件持久化，包含首次触发时间、下次执行时间、重试次数和终态；重启后继续处理。
- 事件系统只有一个长期 Job：`kind=dispatch_events`，固定 ID `periodic-dispatch-events-0`。不按事件、Item、Hook、规则或目的地增加 Job。
- Job 每批处理到期事件；Hook 每次执行或重试前重查当前图片、Tag、规则及权限，不重放历史状态。
- 不引入 Redis、消息中间件或依赖。允许派生动作最终失败，采用有限重试，不承诺恰好一次、外发撤回、全局顺序或准点执行。
- 频道平台、规则编辑、对话配置、外发记录和业务去重仍属频道方案范围。

## 2. 链路与事务边界

```text
业务事务：必要校验与写入 + 插入 internal_events
  → 同一次 commit（失败则一起回滚）
  → 唤醒唯一分派 Job（通知只是优化）
  → 到期后按时间索引选择事件
  → 持久记录本次 Hook 尝试
  → 释放事务和连接，查询当前状态并执行 Hook
  → 条件更新处理结果，重试或结束
  → 按最早下次时间重新调度同一个 Job
```

这属于事务 Outbox：业务数据与事件同库同事务写入，避免“业务已提交，发布前崩溃”造成漏通知。参考 [AWS Transactional Outbox](https://docs.aws.amazon.com/prescriptive-guidance/latest/cloud-design-patterns/transactional-outbox.html)。

事件 INSERT 必须成功，业务事务才能成功。因此数据库故障、序列化失败等会使业务操作失败；Hook 返回失败、网络超时和重试耗尽不会影响已经提交的业务。这是相对第一阶段的明确取舍：主操作多出少量写入，不能再承诺事件采集失败完全不影响主操作。

先在内存构造有界、类型化的 payload，再在现有事务中插入；不为事件采集额外读取完整标签快照。普通入库现有自动提交路径需要改为业务写入与事件同一显式事务；保留 Eagle 逐项事务粒度，审核入库仍与 Item、Tag、来源、分组和 Intake 结果一起提交。无匹配代码内消费者时不写事件，不支持补发注册消费者之前的历史操作。

## 3. 存储：一张事件表

新增 `internal_events`，不修改 `jobs` 表结构。以下为目标字段契约，实施时使用下一编号迁移，并同步初始建表、索引和 data-model 文档；不能改已发布迁移。

| 字段 | 含义 |
| --- | --- |
| id | UUID event_id，主键，所有重试保留原值 |
| operation_id | 同一次业务操作标识；分块和不同类型事件可共用 |
| kind | 稳定的事件类型字符串 |
| schema_version | payload 与消费者状态版本，初版1 |
| actor_id | 操作者 ID，仅诊断使用，不作为执行授权；不以用户外键级联删除历史 |
| payload_json | 类型化 Rust 结构序列化，最多256个 Item，最大64 KiB |
| occurred_at | UTC Unix 毫秒，创建事件的业务时间 |
| trigger_at | 首次最早执行时间，创建后固定不变 |
| next_attempt_at | 所有未结束消费者中最早的可执行时间；终态为 NULL |
| status | pending / processing / retrying / succeeded / skipped / failed |
| retry_count | 各消费者已开始重试次数的最大值，初次执行不计重试 |
| max_retries | 创建时固化的上限，默认3，范围0–10 |
| consumers_json | 创建时的订阅者快照与各消费者处理状态，见下文 |
| lease_id | 当前批次持有的 Job lease 标识；非执行状态为 NULL |
| last_error_code | 最后一个受控错误码，不存原始外部响应或凭据 |
| created_at / updated_at / finished_at | UTC Unix 毫秒，终态才填 finished_at |

索引：活动状态部分索引 `(next_attempt_at, id)`，终态清理部分索引 `(finished_at, id)`；诊断索引 `(operation_id)`，在途恢复部分索引 `(lease_id) WHERE status=processing`。以到期时间和状态选择，不用最大已完成 ID 或 Job checkpoint 游标跳过失败事件。

每条事件最多64个消费者，使用有上限的 `consumers_json` 避免额外表。每项含稳定 `consumer_key`、status、attempt_count、next_attempt_at、last_error_code；必须在 Repository 边界反序列化为 Rust struct，内部不手动读写 JSON 字段。序列化后上限32 KiB，超限视为生产者实现错误。稳定 key 标识代码模块，不为每个频道规则或收件人注册 Hook。

各消费者状态持久化是为了 A 成功、B 失败时仅重试 B。事件自身字段是这些状态的派生汇总，始终在同一次更新中保存；`retry_count=max(max(attempt_count-1,0))`，不表示 Hook 调用总数。不在第一阶段引入消费者表；未来有动态大规模消费者时另行迁移，不把无限记录塞进 JSON。

## 4. 时间、独立事件与重试

默认延迟3000ms，在事务尾部创建事件时计算 `trigger_at=occurred_at+delay_ms`；这是写入时刻的下界，不能精确声称从 commit 完成再等待完整3秒。事务提交前不可见、不可执行；正常短事务下差异很小，长事务提交时可能已到期。后续修改不会改动此值。重启沿用绝对时间，不重新等待3秒；时钟跳变可能使执行提前于真实经过时长或推后，接受该墙钟调度边界。

消费者首次 `next_attempt_at=trigger_at`；以后仅失败消费者更新自己的重试时间，事件汇总取最小值。每次真正调用前，先持久增加该消费者 `attempt_count`，初次加至1，最多执行 `1+max_retries` 次。进程在记录尝试后、实际回调前崩溃也消耗一次机会，避免崩溃循环无限重试；耗尽后转 failed。

Hook 返回类型替换当前 `Result<(),()>`：

- `Succeeded`：已完成，后续不再调用。
- `Skipped(reason_code)`：当前条件不满足、Item 已删除或当前权限不足，终止该消费者，不等待未来变更；后续操作会产生新事件。
- `Retryable(error_code)`：退避后重试，每次仍重新检查当前条件。
- `PermanentFailure(error_code)`：立即终止，不重试。

可捕获 panic 按 Retryable 处理，日志不记录载荷、凭据和不受控错误文本；进程 abort/OOM 由恢复流程处理。默认重试退避5秒、30秒、120秒，更多次数使用 `min(5×6^(n-1),3600)` 秒（n>=4）；重试时间从失败确认时计算，不改 trigger_at。配置变更只影响新事件。

没有未结束消费者时：存在 failed 则事件 failed；否则有 succeeded 则 succeeded；全部 skipped 则 skipped。部分成功时保留各消费者结果，不能用事件失败触发成功消费者再次执行。部署后找不到已有 consumer_key 或版本不兼容时，标记对应消费者永久失败并告警，不默默视为成功；新增 Hook 不追溯订阅旧事件。

## 5. 唯一 Job 的执行与唤醒

启动时幂等确保唯一分派 Job。Job payload 只保存版本/调度参数，不保存事件队列，checkpoint 只用于统计，不是事实来源。数据库事件表决定下一次工作。

1. 从索引选取到期 pending/retrying 事件，默认每批最多32条，复用 Job 批次时间预算，默认5秒。按 `(next_attempt_at,id)` 选择，不保证不同操作的提交顺序。
2. 逐条在短事务中验证 Job 当前 lease，条件领取事件为 processing，写 lease_id。不要提前领取整批，避免未执行事件长期占用。
3. 逐消费者串行执行，每次先短事务确认 lease 并记录尝试；释放连接后调用 Hook。每个消费者完成即条件保存，成功项不等到全批结束才持久化。
4. 更新时必须验证当前 Job 仍由本 lease 持有；过期 worker 不能覆盖新 worker 结果。沿用 Job 执行期间的心跳续约。
5. 到期工作仍有积压且预算已耗尽，返回 Continue 让出后继续；只有未来工作则 Reschedule；没有事件时最长60秒兜底检查。终态历史清理也使用这个 Job 的有界维护步骤，不新建清理 Job。

本阶段一个 Job 同时只有一个活跃 lease，Hook 串行，不再保留独立事件线程池。这样不随 Hook 增长线程，但单个慢 Hook 会延迟后续事件，也会占用一个现有 Worker。回调必须有 I/O 超时；5秒是批次让出预算，不能中断单个同步操作。近期 Hook 应保持轻量；频道长耗时发送是否另设投递执行层在频道实现时决定，本方案不偷偷创建第二个 Job 或线程池。

当前 Job 空闲等待最短30秒，不满足3秒级事件。实施时修改动态等待：为 dispatch_events 的最近到期时间允许100ms级最小等待，其他 Job 仍保留现有30秒策略。事件用毫秒，现有 jobs.scheduled_at 用秒，写入时向上取整，最多附加不足1秒的量化等待；Hook 前仍用毫秒检查事件实际到期，绝不为了腾空间提前执行。Worker 忙时可以更晚执行。

创建事件的事务通过专用 `schedule_dispatch_tx` 在同连接上将 queued/retrying 分派 Job 的 scheduled_at 取现值和新到期秒数的较小者，保留 paused；不得直接调用会另取连接的现有 JobService.create，也不能修改运行 Job 的 lease 或状态。提交后调用 wake_workers。暂停时继续持久写事件，恢复后按到期顺序处理。

运行中的 Job 与新事件并发时，最终 Reschedule 必须在同一短事务内验证 lease、重新求事件表最早时间并更新 Job，避免“刚入队就被旧计划覆盖”。新的事件事务若在此事务后提交，将看到 queued Job 并提前其计划；若在此前提交则被最早时间查询看到。通知丢失、跨进程写入或崩溃后由数据库计划及60秒兜底恢复，不依赖内存通知正确性。

启动/失效恢复时，先沿用现有 Job 失效 lease 回收机制，再将引用已失效 lease 的 processing 事件恢复为 pending/retrying；保留消费者终态和尝试次数，未结束消费者到期后继续。禁止无条件重置其他活跃实例的 processing 事件。重试额度已耗尽的中断消费者转 failed。恢复、最终保存与领取均需验证当前 lease；数据库 fence 无法阻止旧线程已发出的外部请求，外部副作用仍需幂等。

## 6. 配置、容量和观测

目标配置（实施时替换当前内存配置）：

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

去掉 events.worker_concurrency 和 max_pending_events；配置变更需重启。delay_ms 保持1–60000；保留天数1–365；沿用 Job batch_size/max_batch_seconds 的有效范围检查。重试退避首版固定为上节公式，不引入任意表达式配置。

持久队列不再因内存容量丢弃。首版不设置“队满静默丢事件”策略，不为每次写入执行全表 COUNT；通过到期索引、每事件载荷上限、有界批次和终态清理限制开销。积压会占磁盘，数据库写满会使业务写入失败，不能声称容量无限或不影响请求；上线前必须测量积压和磁盘预算。历史清理每批最多200条，按 finished_at 清理，永不删除活动事件；Job 失败或长期暂停时清理也停止。

日志包含 event_id、operation_id、consumer_key、attempt_count、错误码和 Job/lease 关联。批次摘要记录处理数、重试数、失败数、最老到期延迟；不输出 payload、Cookie、模板内容或原始平台响应。不在本阶段承诺新增指标服务或事件管理页面。

dispatch_events 纳入现有 background 分类，不能取消或删除，允许暂停/恢复、排队时立即执行及故障重试。“立即执行”只唤醒扫描，不绕过事件 trigger_at/next_attempt_at。单事件失败由事件级策略处理，Job 仍成功重调度；数据库不可用等基础设施故障才进入 Job 自身失败/重试，事件重试次数不会因此统一增加。现有页面只展示这一个 Job 的批次摘要，使用通用任务组件，无事件列表 API、权限码或新前端页面。

## 7. 可靠性与副作用

同事务记录使成功业务操作对应的已订阅事件可跨重启恢复，但不意味着每个消费者必然成功。采用有上限的可重复尝试；无法承诺标准意义上无限重试的“至少一次最终成功”。

外部消息已送达、保存结果前崩溃仍会重复尝试。event_id 用于同一事件重试幂等；不同事件涉及同一 Item 时仍需要频道层按规则/目的地/Item 的业务去重。重查只决定现在是否执行，不等于去重；条件检查后再撤销也无法保证撤回。

批量 payload 中部分 Item 已处理后失败也可能重新进入整个消费者。Hook 必须按 Item 具备幂等能力，或把每项进度保存在自己的持久业务记录；通用事件表不存无限外发结果。不用“一次整个 Hook 成功”假装外部批量副作用原子。

## 8. 实施范围与迁移

1. 增加下一编号迁移与初始建表、索引；无历史内存事件可迁移，不为既有 Item 补发。
2. 实现 EventRepository 的 insert_tx、到期选择、lease 条件领取、消费者结果更新、恢复和清理；事件载荷与状态类型化。
3. 将现有生产路径改为同事务记录，保留当前事件类型、实际变化判定、256项分块、operation_id 关联与事务原子性；分块在同一事务全部写入，取消旧模式的部分入队。
4. 注册唯一 dispatch_events JobHandler；调整 Job 最早计划与短等待逻辑、background 分类、暂停恢复和启动恢复；其他周期任务保持原有节奏。
5. 移除旧内存队列、事件专用线程与关闭丢弃逻辑。业务只注入事件记录服务；生产者不直接调用 Hook。
6. 更新 server/events、architecture、data-model、operations、development 及配置说明。若现有 Job API 增加字段才同步 API/activity-api；本方案不新增字段或路由。前端仅核对通用卡片能显示新 kind 名称，是否需文案映射以实际代码为准。

## 9. 验收标准

- 业务与事件同事务：正常提交同时存在、回滚/注入事件写失败时同时不存在；普通入库、Eagle、审核、Tag 和差分组路径分别覆盖。
- 同 Item 连续修改仍独立，trigger_at 不重置；分块原子写入，共享 operation_id；无变化/无消费者不写事件。
- 未到期不执行，撤销后 skipped，重试前重新校验；每个消费者最多1+max_retries次，max_retries=0、永久失败和panic分别验证。
- A 成功、B 失败仅重试B；消费者缺失/版本不兼容有明确终态；批量部分副作用验证幂等边界。
- 服务重启、尝试前后中断和失效 lease 恢复不丢持久记录；旧 worker 无法改写新 lease 结果，也不误恢复活跃 lease。
- Job 行数始终为1；并发写入、运行结束重调度竞争、提交后唤醒遗漏及暂停恢复不遗忘事件，立即执行不提前执行事件。
- 3秒级调度不被30秒最小等待强制放大；其他 Job 等待与订阅周期不变，积压按索引分批，单连接池无嵌套取连接死锁。
- 终态保留/清理不删除活动或保留期内失败记录；错误与日志不泄露秘密。
- 执行 cargo fmt --check、cargo check、cargo test、git diff --check；测量Tag写入延迟、SQLite写竞争、积压吞吐与磁盘增长。没有测量前不宣称性能无下降。


## 实施记录

2026-11-02：已替换内存队列为持久化事件、唯一Job、同事务记录、消费者独立有限重试、lease恢复与终态清理，复用网页后台任务卡片。没有生产Hook，频道外发/业务去重未实施；未完成生产负载下的延迟、竞争和磁盘增长基准，不据此承诺无性能下降。新安装通过完整迁移链建表，不改已发布初始迁移。持久化方法集中于 events 模块的 EventDispatcher，作为事件存储边界，并未另建一个 EventRepository 类型。


## 后续设计：2026-11-03（未实施）

渠道新增渠道/频道/推送订阅三张配置表，订阅单目标、多条订阅可归属同一频道，直接复用本事件表的执行记录保存发送步骤、message_id、结果和幂等键，不新增投递/日志表或渠道Job。显式触发、进度/结果、Continue/Defer/Suspend、故障预算与有界异步执行详见[事件Hook扩展](./2026-11-03-event-hook-dispatch-extension.md)。上文仍为当前已实现契约，后续设计不是当前代码行为。
