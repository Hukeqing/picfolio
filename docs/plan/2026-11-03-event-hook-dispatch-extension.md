---
name: Event Hook Dispatch Extension
status: completed
completeness: complete
completed: true
created: 2026-11-03
updated: 2026-11-03
---

# 事件执行记录与Hook扩展

Telegram第一版已实施；本文保留设计过程，当前行为以[服务端渠道文档](../server/channels.md)及源码为准。配合[渠道与推送订阅方案](./2026-10-25-channel-distribution.md)：配置仅新增message_channels、channel_rooms、channel_subscriptions三张表；调度和执行日志全部复用现有internal_events，不再新增投递、part、claim、进度、收据或日志表。当前源码仍以[已实现契约](../server/events.md)为准。

## 1. 现有能力与差距

已有事件持久化、固定延迟、有限重试、消费者状态/attempt_count/last_error_code以及唯一dispatch_events Job。当前没有完整发送message_id、步骤结果或可持续恢复的Hook进度，也没有任意触发时间、延期/挂起协议；以下是在原表内扩展，不把普通文本日志当作可靠执行证据。

## 2. 仍在同一张事件表内

新增可空parent_event_id与dedupe_key（唯一索引），按需要增加optimistic version。消费者执行状态结构增加有界progress_json/result_json、fault_retry_count和等待原因；可继续嵌入consumers_json，不拆成另一张执行日志表。时间、当前lease和调度状态仍由事件服务负责。

新增类型：ChannelSendRequested、ChannelCommandReceived、ChannelPlatformNoticeReceived；原ItemTagsChanged/ItemsImported不变。发送事件payload保存目标身份、subscription_id/revision、图片/消息快照、目的与过期时间；不含Token。规则/命令Hook通过代码注册，不按每个Bot或规则增加消费者。

图片事件默认配置延迟，命令和派生发送显式立即执行，避免每层重复等3秒。配置语义按当前执行状态判断，不承诺严格的新规则历史水位，因此不再为渠道引入sequence重建。

规则Hook的分页cursor放原事件progress_json；发送Hook的消息步骤计划、sending/confirmed/unknown证据与message_id放发送事件progress/result。一条命中订阅与图片组合一个发送事件，图片加长文本拆分也在同一事件中分步恢复，不增加part表或额外消息调度器。单事件最多8个发送步骤，progress/result与已有消费者状态合计保持32KiB上限，正文只在payload存一份，不保存无限增长的原始响应日志。

## 3. 原子写入与幂等

提供EventContext的fenced事务入口，验证当前Job lease、事件/消费者执行令牌及取消版本。分页进度与子发送事件同事务写入；父消费者确认前崩溃后根据cursor/dedupe_key继续，不重复生成发送。

发送前把当前步骤标sending并提交，释放连接后调用平台；明确成功立即在同一fenced事务保存message_id与进度。确认消费者前中断，重跑能识别已成功步骤并跳过。sending没有确定结果时保存unknown并挂起，不能直接重发。通用恢复必须允许核对发送证据，即使故障预算耗尽也只核对/挂起，不额外网络发送或永久遗留sending。

命令事件保留可信sender_user_id，命令Hook及回复发送Hook均按当前渠道config_json.admin_user_ids校验；名单为空或操作者已撤销时跳过，不把旧授权快照当成当前权限。命令幂等键基于渠道和平台update ID；自动发送幂等键基于subscription_id、room_id、item_id；测试发送使用显式请求幂等键。dedupe_key唯一约束替代收据/claim表。同一频道的不同订阅使用不同subscription_id，不跨订阅误去重。明确未发送且条件变化而跳过时可受控释放key，成功/部分发送/unknown不释放。

## 4. 返回值与预算

保留Succeeded、Skipped、Retryable、PermanentFailure，补充：

- Continue(not_before)：一个有界分页/步骤已结束但尚未完成，保持同一事件，继续执行不耗故障预算。
- Defer(until,code)：资源忙或限流，更新下一执行时间，不占用线程睡眠，不耗故障预算。
- Suspend(code)：需要凭据修复或人工判断，不按普通重试自动执行；仍可根据事件expires_at唤醒一次只做过期终止。

attempt_count记录实际Hook启动次数，fault_retry_count独立控制有限故障重试；现有事件迁移保留已消耗预算与终态，不让升级重新获得无限机会。原trigger_at不因继续、延期和重试改变。

受控resume/retry/cancel按原event_id、consumer_key、expected_version操作，保留已完成消费者与已成功步骤；人工重试新一轮有限预算，累计次数不清空，操作摘要放该事件结果。unknown必须先明确处理方式；取消不能中断已经发往外部的平台请求。

## 5. 执行资源与唯一Job

所有事件仍由现有dispatch_events Job领取，不建立渠道Job或渠道输入表。通用执行器提供有界异步Hook，默认总并发2；同一event的消费者串行，避免consumers_json并发覆盖，跨事件可并发。发送按Bot限制一个在途，忙时Defer。网络不持有数据库连接；同步Hook通过有界适配，不能阻塞Actix I/O线程。

批次达到预算后停止领取并等待在途回调按超时收敛，持续续约；不能返回Job后遗留依赖旧lease的外发Future。调度公平性、最早触发时间、暂停/恢复和维护沿用同一个事件执行层；所有并发槽繁忙时仍会排队，不保证/id即时回复。

## 6. 事件日志保留与查询

发送记录直接就是事件执行记录。提供按渠道/频道筛选的脱敏查询投影和必要JSON表达式索引，展示图片、subscription_id、步骤、message_id、故障次数和允许操作；不再造业务日志表。

普通事件沿用原保留期。具有长期自动发送dedupe_key的成功/unknown事件保留最小payload身份、最终结果和key，90天后可裁剪正文/大详情但不直接删除整行，否则无法保证长期去重。清除订阅及去重历史是显式操作，要说明可能重新发送；不隐藏这项存储成本。活跃/等待事件不按普通历史清理，过期事件按条件终止。

## 7. 验收

只新增渠道/频道/推送订阅三张配置表，订阅通过非空room_id多对一关联频道，不需要中间表；事件相关Job数量仍为1。验证图片事务和延迟不变、命令/子事件不重复延迟、分页/429不耗故障重试、失败上限、父重跑不重复子事件、目标独立恢复、message_id/步骤持久保存、unknown不自动重发、旧lease不能落库、同Bot互斥/跨Bot有界并发、日志裁剪后去重键仍有效，命令白名单/撤权后的回复不发/匿名sender拒绝，以及查询和事件日志不含凭据。
