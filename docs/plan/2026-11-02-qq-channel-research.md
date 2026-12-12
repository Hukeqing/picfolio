---
name: QQ Channel Research
status: draft
completeness: complete
completed: false
created: 2026-11-02
updated: 2026-11-02
---

# QQ 接入调研与后续适配方向

用户确定第一期只实现Telegram，本文件是QQ后续调研，不表示QQ已经可用。用户提到“astra”，未提供唯一项目链接；本次按与描述最相符的 **AstrBot（AstrBotDevs/AstrBot）** 查阅官方项目文档与源码，不声称已确认就是同一个项目。方案主体见[渠道与规则分发](./2026-10-25-channel-distribution.md)。

## 1. 调研结论

截至2026-11-02，不能继续简单判断“QQ官方机器人不能主动推送”或“QQ必须走OneBot”。腾讯当前SDK有主动消息入口，AstrBot当前QQ官方适配文档也声明支持；实际可用性仍要按创建方式、会话场景、机器人权限和目标设置验证。

推荐后续先验证 `qq_official`，需要接已有个人号协议网关时再增加独立 `qq_onebot11` Adapter。两者不共享认证/身份假设，平台名字都叫QQ也不能当成同一协议。第一期页面只开放真实实现的Telegram，不提前提供QQ占位接入。

## 2. 已查阅的一手资料与矛盾处理

| 来源 | 观察 | 对Picfolio的含义 |
| --- | --- | --- |
| [腾讯旧发送消息文档](https://github.com/tencent-connect/bot-docs/blob/main/docs/develop/api-v2/server-inter/message/send-receive/send.md) | 页首有2025-04-21停止主动推送的公告，正文仍保留历史额度描述 | 不能把其旧额度或禁止说明直接当成当前全部场景的契约 |
| [腾讯当前QQBot SDK指南](https://github.com/tencent-connect/qqbot-nodejs/blob/main/USAGE.md#94-主动-push无-msgid) | 展示不带msgId主动发送，并提醒额度限制；媒体采用上传再发送 | 官方存在主动调用路径，但SDK示例不等于任意Bot/目标均可发送 |
| [AstrBot当前QQ官方WebSocket文档](https://github.com/AstrBotDevs/AstrBot/blob/master/docs/zh/platform/qqofficial/websockets.md) | 文档标注v4.19.6，支持主动推送，推荐扫码创建；群中需要相应消息范围与主动发言设置 | 当前QQ官方适配值得优先验证，不能沿用早期不支持的能力矩阵 |
| [AstrBot当前QQ官方Webhook文档](https://github.com/AstrBotDevs/AstrBot/blob/master/docs/zh/platform/qqofficial/webhook.md) | 另提供Webhook接收方式，有公网HTTPS与回调配置要求 | 传输方式独立于业务规则与目的地模型 |
| [AstrBot QQ官方适配源码](https://github.com/AstrBotDevs/AstrBot/blob/master/astrbot/core/platform/sources/qqofficial/qqofficial_platform_adapter.py) | send_by_session分支区分群、私聊与其他场景，群主动发送有条件，缺少必要上下文会跳过；对外元信息仍用主动能力总开关 | Picfolio必须按具体Room场景返回能力，不能只给整个平台一个supports_proactive=true |
| [AstrBot OneBot文档](https://github.com/AstrBotDevs/AstrBot/wiki/zh-platform-aiocqhttp)及[适配源码](https://github.com/AstrBotDevs/AstrBot/blob/master/astrbot/core/platform/sources/aiocqhttp/aiocqhttp_platform_adapter.py) | OneBot v11反向WebSocket接网关，再按会话发送 | 可作为第二种协议，但不代表QQ官方协议，也不要求Picfolio内置QQ客户端 |

以上为读取当日main/master资料的观察，分支后续会变化；实施时重新核对官方协议、适配器版本和真实Bot能力。没有登录真实QQ账号、申请机器人、建立连接或进行测试外发。文档矛盾不能通过挑选一段有利文字解决，最终以具体场景的官方能力及受控实测共同验收。

## 3. 从AstrBot借鉴什么

AstrBot统一消息对象分别保存self_id、message_id、sender、group/session和消息组件，参考[消息模型源码](https://github.com/AstrBotDevs/AstrBot/blob/master/astrbot/core/platform/astrbot_message.py)。Picfolio可采用同样的身份分层：Provider → 具体Bot实例 → 目的地地址 → 外部操作者，统一Text/Image消息计划与结构化接收事件。

这是架构参考，不引入AstrBot的LLM/Agent/插件执行管线，也不直接复制其Python实现。Picfolio保留自己的持久事件、确定性规则、发送账本、租约和权限体系；更不能把适配器“方法返回但实际跳过”误记为外部发送成功，必须返回明确的Sent/Retryable/Blocked/Unknown等结果。

## 4. QQ官方协议预留

- 渠道凭据为AppID/AppSecret及其Token缓存，与Telegram Token字段隔离；认证秘密加密保存。
- 目的地至少区分C2C、QQ群、平台子频道、频道私信；地址可包含openid、group_openid、guild_id、channel_id等，均保留字符串和场景，不用数字QQ号替代。
- 外部用户ID通常受应用/场景作用域约束；私聊身份与群member_openid不能仅靠字符串比较视为同一人，绑定流程要独立验证。
- 接收支持WebSocket或Webhook时，由Adapter声明并管理重连/签名/游标；不塞进现有dispatch_events轮询。
- 能力按渠道和Room报告：允许无上下文主动发送、必须回复上下文、不可发送或未知；只有已验证主动图片能力的Room才能用于自动Tag推图。
- 若某场景必须依赖收到的消息ID/event_id及有效期，只能处理真实上下文中的命令回复，不能把过期消息或伪造上下文当作自动推送授权。
- 媒体可拆“上传资源”和“发送消息”，记录各自结果、过期时间与是否产生用户可见副作用；不能把上传成功等价为已发图。
- 平台次数、额度、URL限制和群主动发言开关由诊断与实际错误处理，不照搬旧文档固定常量。不能靠更换msg_seq宣称绕过主动能力限制。
- 扫码创建Bot属于单独接入能力，不作为Telegram期必需功能；后续若提供，必须来自官方授权流程，不内置账号密码登录或抓取Cookie。

## 5. OneBot可选路径

[OneBot v11 API](https://github.com/botuniverse/onebot-11/blob/master/api/public.md)定义私聊、群发送等操作。若实际需要，Picfolio对接已有网关，不自行实现QQ协议客户端。

优先比较反向WebSocket（参考AstrBot）与HTTP API+事件上报，两者都要校验网关身份、self_id、Token/签名和重放。协议[HTTP POST签名](https://github.com/botuniverse/onebot-11/blob/master/communication/http-post.md)使用原始正文HMAC；不能只信任正文self_id。图片使用结构化消息段，文本不拼接CQ码；图片字节/上传路径按[消息段规范](https://github.com/botuniverse/onebot-11/blob/master/message/segment.md)与实际网关能力校验。

网关URL是明确的部署信任边界：允许管理员指定受控主机/网段，禁止任意用户让服务器访问任意内网地址；不把Picfolio会话图片URL暴露给网关。不默认自动加好友、加群或接受邀请。

## 6. 后续QQ实施准入

在真实测试Bot/目标获得用户授权后分别验证：Bot身份、各场景ID获取、主动纯文本与主动图片、发送权限/额度、/id被动回复、成员及机器人移除、签名/重连、媒体上传与发送、结果不确定、跨Bot相同地址隔离。官方C2C与群至少各完成一例，不用某个场景成功推断全部开放。

通过后才将qq_official注册到Provider列表；OneBot作为独立适配器另测。任何未验证能力均不显示为可用，也不让规则保存时静默降级为“只有别人发言后才发送”。
