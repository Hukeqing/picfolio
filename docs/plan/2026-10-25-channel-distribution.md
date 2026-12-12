---
name: Channel Distribution
status: completed
completeness: complete
completed: true
created: 2026-10-25
updated: 2026-11-03
---

# 渠道、频道与推送订阅：事件统一执行

Telegram第一版已实施；本文保留设计过程，当前行为以[服务端渠道文档](../server/channels.md)及源码为准。用户明确第一期仅Telegram，一个Bot是一个渠道，Bot下的用户、群组、平台channel/话题是频道；按Tag等条件推图，支持查询当前频道ID等简单回复。2026-11-03最终模型：**新增渠道、频道、推送订阅三张表；一个频道可有多条推送订阅，每条订阅只属于一个频道。**不新增投递记录、消息步骤、去重账本、绑定、草稿、收据或审计表。此前规则内嵌频道的两表方案由本文替代；第三张表是订阅配置，不是投递记录。

[网页方案](./2026-10-25-web-channel-distribution.md)、[事件扩展](./2026-11-03-event-hook-dispatch-extension.md)、[QQ调研](./2026-11-02-qq-channel-research.md)分别说明对应边界。实现包含[持久化内部事件扩展](../server/events.md)及三个配置表。

## 1. 模型与存储

| 表 | 用途与主要字段 |
| --- | --- |
| message_channels（新增） | id、provider、external_bot_id、name、owner_user_id、enabled、encrypted_credentials、config_json、state_json、version、创建/更新时间；provider+Bot身份唯一 |
| channel_rooms（新增） | id、channel_id、kind、external_id、sub_id、name、enabled、config_json、state_json、version、创建/更新时间；渠道+规范地址唯一 |
| channel_subscriptions（新增） | id、room_id、name、creator_id、enabled、triggers_json、condition_json、template、media_mode、version、revision、deleted_at、创建/更新时间；room_id为非空外键，同一room_id允许多行 |
| internal_events（已有，扩展） | 统一保存原始事件、目标发送事件、触发时间、重试、执行进度、执行结果及幂等键 |
| jobs（已有，复用） | 仍只有原dispatch_events Job负责这些事件，不新增渠道Job |

关系为 `message_channels 1 → N channel_rooms 1 → N channel_subscriptions`，不需要订阅与频道中间表；room_id不加唯一约束，不接受目标数组或多个room_id。订阅不直接重复保存channel_id，所属Bot通过Room关联取得。使用独立channel_subscriptions，避免与现有来源采集subscriptions表混淆；网页名称为“推送订阅”。

渠道config_json保存非秘密接收配置和admin_user_ids管理员白名单（平台稳定用户ID字符串数组），state_json保存poll游标、接收所有权与健康状态。频道只负责地址、启停、验证、冷却与平台相关配置，不包含Tag条件或订阅列表JSON。推送订阅独立保存触发类型、Tag条件、正文模板与发送方式；JSON以有界Rust struct读写，不保存脚本。

channel_subscriptions建立(room_id,enabled,id)列表/匹配索引，room_id是非空外键且不唯一。订阅id为稳定自增身份；编辑保留id，删除再创建使用新id，不需要额外rule_key。version用于独立乐观锁，revision标识影响匹配/发送的实质配置变化；编辑订阅不会修改Room版本或其他订阅。单频道最多20条订阅，最多32个启用Bot和200条启用订阅，后续可按实测调整。

频道停用使全部所属订阅暂时不能发送，但不改写订阅各自enabled；订阅停用只影响自身。渠道/频道/订阅采用软删除，保留事件身份；不能物理级联删除发送历史。若编辑订阅改绑频道，只允许一个新room_id并增加revision，旧发送事件因原频道或版本不符跳过，不偷偷改发新目标；配置保存本身不自动扫描历史。相同逻辑要发往两个频道时复制为两条订阅，每条仍有唯一所属频道。

新字段通过下一编号迁移添加，保留已发布0020，不创建另一套event_log表。当前internal_events的consumers_json已有消费者状态、尝试次数及最后错误码，但**尚无完整发送结果/平台message_id日志**；需要在现有事件记录内补充这些字段，不能假称当前已经全部具备。

## 2. 执行链路

```text
图片Tag修改/入库 → 已有图片事件 → 等待原固定延迟
  → 规则Hook查询当前图片、Tag和独立推送订阅，再关联目标频道
  → 每条命中订阅为其唯一目标生成独立ChannelSendRequested事件
  → 发送Hook再次检查条件和权限 → Telegram发送
  → 在同一事件执行记录保存进度、结果、message_id

Telegram收到/help或/id
  → 命令事件立即入库 → 命令Hook生成回复发送事件
  → 同一个事件执行器发送并记录结果
```

只有原dispatch_events Job调度、恢复与重试，不新增渠道输入队列，不扫描业务表寻找待发任务。每条命中订阅与图片组合生成一个发送事件，一条订阅失败不重跑其他已成功订阅。图片事件默认3秒延迟，不合并、不重新计时；命令和派生发送事件显式立即执行，不重复增加3秒。

代码按事件类型注册少量模块Hook，不按Bot、频道或每条规则注册Hook。渠道配置读取、规则匹配、消息转换均是确定性逻辑，不引入LLM。Telegram长轮询接收器只负责接收与入事件库，不承担另一套推图调度。

## 3. 接入与频道登记

Telegram Bot Token只写接口，加密保存到渠道，getMe验证稳定Bot ID；GET只返回凭据是否配置，不回显Token。换Token须仍属于同一Bot，换Bot新建渠道。凭据使用部署侧稳定加密密钥及channel/provider AAD，不存入事件payload、日志、URL示例或前端缓存。

第一期默认getUpdates长轮询，Bot各有一个有界异步接收任务，不按Bot创建Job或操作系统线程。poll超时25秒、HTTP总超时35秒；接收所有权/游标保存渠道state_json，带generation，失效持有者不能推进游标。必要命令/状态通知事件、幂等键和新offset同事务保存，下一次请求才确认；无关聊天不保存正文。已有Webhook冲突时只提示，用户显式接管后才能切换。协议见[Telegram更新接口](https://core.telegram.org/bots/api#getupdates)。

外部地址全部保存字符串。Telegram频道kind为private/group/channel/topic；external_id为chat.id，topic另有sub_id=message_thread_id，无topic用空字符串。名称不参与身份，group/supergroup属于同一产品种类，可信迁移更新可修改同一Room地址，冲突时不自动合并。

网页可手填ID/公开用户名并经getChat解析，或由渠道管理员在Bot会话发/id后选取可信发现地址；发现信息放在对应命令事件结果中，不另建发现表。登记不自动启用，验证Bot成员/发送权限；手填topic需收到该话题的可信消息或显式测试成功，不能把父群查询成功当作话题已验证。私聊需先联系Bot，平台边界见[Telegram说明](https://core.telegram.org/bots#how-are-bots-different-from-humans)。

## 4. 推送订阅条件、模板与生效

默认触发Tag实际变化和Created入库；Reused/Restored可显式选择，默认不选。无变化/失败事务没有事件。当前未接入的Tag定义/组结构变化等不新增全库重扫，仅在实际发送前重查当前状态。

条件为全部包含、任一包含、排除Tag，各组之间AND，保存内部Tag ID，默认精确匹配，可显式包含后代。空条件或只排除需明确确认；必需Tag失效时规则invalid，不静默删除条件扩大匹配。仅活动图片参与，首期逐张发送；差分组Tag同步产生多个实际Item，逐张判断，不引入组级发送身份。

**配置按执行时最新状态生效。**不在保存配置时自动扫描已有图片；尚未处理的图片事件按当时最新配置判断，不额外承诺“新规则绝不处理旧积压”的严格水位语义，因此取消此前为此设计的事件sequence重建。发送事件保存subscription_id/revision、目标room_id及当前消息快照，实际发送前revision已变化则跳过，等待后续图片事件；已发送结果不改写。

纯文本模板仅替换name、item_id、tags、source_urls、created_at、detail_url等白名单变量，不执行脚本，不解析HTML/Markdown。模板8KiB、渲染结果16KiB上限，超长报错；可选字段缺失为空。发送默认服务端预览图，可显式原图文件；按平台能力处理大小和格式，不暴露受会话保护的图片URL或磁盘路径。协议限制集中在[Telegram Adapter](https://core.telegram.org/bots/api#sendphoto)。

caption超长需要图+文本拆分时，步骤计划及已成功message_id均保存在同一发送事件的progress/result JSON；最多8个步骤，成功步骤不再发送，不新建part表。平台不支持的媒体或超限明确失败，不默默改为公开下载链接。

## 5. 执行记录、去重与恢复

发送事件payload包含channel_id、room_id可空、可信地址、subscription_id/revision可空、item_id可空、来源事件ID/operation_id、purpose和有界消息快照。消费者执行记录保存cursor、步骤结果、attempt_token、remote_message_ids、受控错误和最终结果；不能把Bot Token或原始平台响应写进去。

原事件规则Hook分批生成发送事件，每次最多32个目标意图，分页cursor也保存原事件progress_json。cursor推进与子事件插入在同一fenced事务完成，有剩余返回Continue。命令事件使用平台更新ID的唯一幂等键；发送事件通过internal_events.dedupe_key唯一索引去重，不再建立claim/收据表。

自动推图默认幂等键由subscription_id、room_id与Item ID构成；同一订阅的重复事件、Tag/入库双事件和Hook重跑不会再建同一发送意图。编辑模板/条件保留订阅id，不自动重发。不同订阅即使指向同一频道且命中同一图片，仍是不同发送意图，允许分别发送，不隐式跨订阅合并；如需跨订阅去重应另行明确策略。确认失败在原事件重试；耗尽后不通过新图片事件无限建立新任务。完全未发送且因条件变化跳过时可在事件服务受控事务中释放该键，之后新事件可重新判断；部分已发/未知保留键。

成功/未知的自动发送事件需保留最小幂等记录；普通保留期可以裁剪正文/大段执行详情，但不能删除其幂等键所在行，否则失去长期防重复语义。其他无长期幂等要求的事件仍按原7/30天清理，完整发送详情默认90天。明确永久清除订阅或发送历史去重标记时，需提示后续可能重新发送；不能一面自动删事件，一面宣称永久不重复。

默认自动推图有效期24小时；每次重试前检查当前Item、Tag、订阅存在/启用/revision/所属room_id、渠道/频道启用、订阅创建者当前授权及有效期。普通故障返回Retryable，分页返回Continue，限流/429返回Defer，凭据/权限问题或可能已送达返回Suspend；统一由事件系统决定下次执行和故障预算，不在频道表另计次数或定时。

网络前先把当前步骤记为sending并提交，释放连接后发送；明确成功立即持久保存message_id，再推进步骤。中断后见已成功证据直接跳过，sending无确定结果则记unknown并挂起，不自动重发。管理员通过事件服务选择按已送达结束或接受可能重复后重试；数据库lease不能撤销远端请求。

## 6. 简单回复与配置入口

第一期命令为/help、/id，**仅当前渠道管理员可执行，/help也不作为公开例外**。管理员白名单由网页Picfolio ADMIN在渠道配置中维护，可配置多个稳定Telegram用户ID；默认空名单拒绝全部命令，不自动把首个发消息的人设为管理员，不新增管理员或账号绑定表。

权限以可信平台更新的message.from.id为准，按channel_id隔离，不能用chat.id、昵称、用户名、转发来源、sender_chat或匿名管理员身份替代。Telegram群管理员不会自动获得渠道管理员权限；无法取得可验证个人sender ID的channel post/匿名消息拒绝执行命令。Bot管理员只获得该Bot命令权限，不因此成为Picfolio ADMIN或获得网页配置权限。

命令Hook实际执行时读取当前白名单，生成回复前校验；回复发送Hook再次校验原操作者仍在名单中，撤销后未发出的回复跳过。非管理员命令默默忽略，不回复频道ID或帮助内容，最多在受限网页事件记录中保留受控拒绝原因。群内仍要求命令指向本Bot，并忽略自身、其他Bot及无关聊天。

授权管理员的/id回复包含当前Bot、会话类型、chat ID和topic ID，不暴露其他频道、规则或凭据；无需先登记Room。回复purpose与图片分发区分，地址只能取原可信命令会话，不能借/id指定别的外发目标。

管理员ID可在网页直接填写；若尚不知道自己的ID，可先向Bot发送命令，网页Picfolio ADMIN从可信接收事件的“未授权命令”记录查看发送者稳定ID并显式加入白名单。记录展示昵称仅供辅助，不能按昵称自动批准；平台更新必须已由本Bot接收链路验证，普通用户不能通过网页提交任意ID申请成为管理员。该流程复用事件记录，不新增申请表，也不向未授权聊天回复ID。渠道不填名单仍可保存，但界面提示命令功能尚未授权。

网页ADMIN分别配置渠道、频道、推送订阅及其模板，共用Service校验及expected_version防覆盖。新AllowedAction为manage_channels，实施时同步登录/check、路由、文档和HTTP示例。

最初提出的对话配置作为后续可选扩展，不为它预建绑定、草稿、挑战、审计等表。需要实现时，明确外部操作者授权范围，并复用命令事件上下文存储有限交互状态；简单/id不依赖这些能力。首期不引入自由自然语言配置。

## 7. 网页/API与资源

拟议接口：渠道/频道分页CRUD与只写凭据接口；渠道check及显式takeover；频道verify与显式test；GET/POST /api/channel/subscriptions分页/创建推送订阅，GET/PUT/DELETE /api/channel/subscriptions/{id}详情/独立版本编辑/软删除，字段room_id单选；preview只读预览订阅草稿；GET /api/channel/events按类型/渠道/频道/推送订阅筛选脱敏执行记录；retry/cancel/resolve-unknown映射到原事件服务指定消费者。独立推送订阅可以按room_id筛选；没有投递、绑定和对话CRUD资源。服务端校验Room存在、归属渠道和当前管理权限，不接受多目标配置。

只读诊断不发送消息；测试由用户明确选择目标后写一个立即发送事件，重复请求使用事件幂等键。查询不向前端暴露所有internal_events原始payload，服务端校验ADMIN并返回允许操作。事件关联对象保存在类型化payload中，必要时建立JSON表达式查询索引，不为查询再建日志表。

执行沿用唯一dispatch_events Job。发送Hook使用通用有界异步执行，默认总并发2、每Bot一个在途；普通API10秒、媒体30秒超时。限流冷却存在渠道/频道state_json，Hook返回Defer，不睡眠占连接；所有槽被慢请求占用时仍会等待，不承诺即时回复。停用通过当前状态检查停止未发步骤；暂停事件Job保留事件，已发送不撤回。

## 8. 实施与验收

下一迁移只创建上述三张配置表并扩展现有事件表/JSON协议与索引，不改已发布迁移，不加渠道Job。先完成必要事件执行能力，再注册规则、发送及命令Hook、Telegram Adapter与接收器，最后接网页和权限。当前实现限制与扩展清单见[事件Hook扩展](./2026-11-03-event-hook-dispatch-extension.md)。

验证一个频道多订阅、一条订阅恰好一个room_id、独立编辑/启停不覆盖其他订阅、改绑目标使旧事件跳过、同图同频道不同订阅互不误去重、多Bot地址隔离、事件与子事件事务回滚、Hook分页不耗故障重试、重复事件唯一发送意图、撤销/配置修改后重查、进度和message_id恢复、429延期、unknown不自动重发、接收游标可靠保存、/id无需绑定但必须在当前Bot管理员名单、空名单拒绝、跨Bot授权隔离、撤权后排队回复跳过、匿名sender拒绝、日志裁剪不丢去重键、权限与秘密保护、开发重置清理。执行既有前后端检查，不进行未经用户明确指定目标的真实测试外发。

QQ只保留[调研结论](./2026-11-02-qq-channel-research.md)，后续真实实现再注册。历史补发、复杂对话配置和更细审计不是第一期必需能力，不为它们增加预备表。
