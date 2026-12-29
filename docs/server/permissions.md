# 角色权限表

本表记录服务端实际允许的操作。接口以 [主路由](../../server/src/main.rs) 和 [渠道路由](../../server/src/handlers/channel.rs) 为准，权限以请求的 handler 和 service 校验为准。请求参数及返回值见 [API Reference](./api.md)。

## 角色和页面入口

以下是服务端返回的五种角色。匿名表示没有有效的 `session-id` 会话，与已登录的 `UNKNOWN` 分开计算。

| 角色 | 数值 | 网页入口与能力概览 |
| --- | ---: | --- |
| `ADMIN` | 5 | 当前用户、图片库、相似图片、标签、收集、渠道、回收站、设置。可管理用户、任务和渠道；平台凭据与收集记录按账号隔离。 |
| `MANAGER` | 4 | 当前用户、图片库、相似图片、标签、回收站。可写媒体、管理差分组和全部标签，包括永久删除回收站图片。 |
| `USER` | 3 | 当前用户、图片库、相似图片、标签。可创建标签、管理自己创建的标签，以及批量修改图片的标签关联。 |
| `VISITOR` | 2 | 当前用户、图片库、相似图片。可浏览、下载原图、读取标签并用其筛选图片；侧栏没有独立的标签页面入口。 |
| `UNKNOWN` | 1 | 可登录、查看当前账号信息和修改自己的密码。服务端返回空业务菜单。 |
| 匿名 | — | 登录页面。公开接口见下表。 |

表中 **✓** 表示通过角色校验，**—** 表示该身份不可访问，**△** 表示另有账号归属、资源归属或环境限制。状态、版本和输入等业务条件见说明列，适用于所有允许的角色。需登录的接口在缺少有效会话时返回 `401`，通过会话校验但角色不足时通常返回 `403`。资源归属不符也可能表现为不存在，详见对应接口。

## 会话、用户和系统

| 接口 | 功能 | ADMIN | MANAGER | USER | VISITOR | UNKNOWN | 匿名 | 说明 |
| --- | --- | :---: | :---: | :---: | :---: | :---: | :---: | --- |
| `POST /api/user/login` | 登录 | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | 需要有效用户名和密码；返回实际身份、菜单及动作提示。 |
| `GET /api/user/check` | 查询当前账号 | ✓ | ✓ | ✓ | ✓ | ✓ | — | 仅查询当前会话。 |
| `PUT /api/user/password` | 修改或重置密码 | ✓ | △ | △ | △ | △ | — | ADMIN 可重置任意账号密码，无需旧密码。其他角色只能改本人，须验证旧密码。修改会清空目标账号的会话。 |
| `POST /api/user/register` | 创建账号 | ✓ | — | — | — | — | — | 新账号默认 `USER`。 |
| `PUT /api/user/username` | 修改用户名 | ✓ | — | — | — | — | — | 可改自己或他人，保留已有会话。 |
| `PUT /api/user/role` | 更改角色 | ✓ | — | — | — | — | — | 接收上述数值，修改后清空目标账号的会话。 |
| `GET /api/system/version` | 查询版本 | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | 公开。 |

网页退出登录由前端清除当前浏览器的 Cookie；当前没有登出 API。

## 图片库、回收站和差分组

| 接口 | 功能 | ADMIN | MANAGER | USER | VISITOR | UNKNOWN | 匿名 | 说明 |
| --- | --- | :---: | :---: | :---: | :---: | :---: | :---: | --- |
| `GET /api/item/similar` | 相似集合和单图直接匹配 | ✓ | ✓ | ✓ | ✓ | — | — | 顶级导航 /similar、右键查找相似图片。仅未分组 JPEG、PNG、WebP、PSD，可查看忽略记录和缩略图等待、失败数量。part=groups 和 part=stats 沿用相同权限。 |
| `PUT /api/item/similar` | 整理相似图片 | ✓ | ✓ | — | — | — | — | manage_similarity。全库忽略、恢复、批量移入差分组或合并整组普通图（汇总标签和来源链接）。 |
| `GET /api/item/list` | 浏览和筛选图片库 | ✓ | ✓ | ✓ | ✓ | — | — | 普通媒体和差分首图；可按标签、日期和媒体类型筛选。 |
| `GET /api/item/{id}` | 查询媒体及差分成员 | ✓ | ✓ | ✓ | ✓ | — | — | 活动条目。 |
| `GET /api/item/detail/{id}` | 预览媒体 | ✓ | ✓ | ✓ | ✓ | — | — | 活动条目；特定格式使用预览文件。 |
| `GET /api/item/download/{id}` | 下载原始文件 | ✓ | ✓ | ✓ | ✓ | — | — | 活动条目；下载文件名沿用磁盘上的文件名。 |
| `GET /api/item/snapshot/{id}` | 读取缩略图 | ✓ | ✓ | ✓ | ✓ | — | — | 仅图片。缺失时回退原图；后台周期任务生成缩略图。 |
| `POST /api/item/daily-added` | 查看每日入库统计 | ✓ | ✓ | ✓ | ✓ | — | — | 统计全库当前未删除的图片，包含差分成员。 |
| `POST /api/item` | 上传原始文件 | ✓ | ✓ | — | — | — | — | 请求体为文件二进制。 |
| `PUT /api/item/{id}` | 修改媒体名称 | ✓ | ✓ | — | — | — | — | 无媒体创建者限制。 |
| `PUT /api/item/{id}/source-url` | 修改来源链接 | ✓ | ✓ | — | — | — | — | 无媒体创建者限制。 |
| `PUT /api/item/merge` | 合并图片记录 | ✓ | ✓ | — | — | — | — | 指定所选活动图片中的保留项，其余移入回收站。相似页附带 similarity_revision，限未分组图片。 |
| `DELETE /api/item/{id}` | 移入回收站 | ✓ | ✓ | — | — | — | — | 软删除，并维护差分组。相似页附带 similarity_revision，限未分组图片。 |
| `GET /api/item/trash` | 查看回收站 | ✓ | ✓ | — | — | — | — | 可查看全库已删除条目。 |
| `GET /api/item/trash/{id}/preview` | 预览回收站媒体 | ✓ | ✓ | — | — | — | — | 仅已软删除的图片和视频。卡片优先使用已有缩略图，支持查看大图或播放视频。 |
| `POST /api/item/{id}/restore` | 恢复媒体 | ✓ | ✓ | — | — | — | — | 仅回收站条目，保留既有 ID。 |
| `DELETE /api/item/{id}/purge` | 永久删除 | ✓ | ✓ | — | — | — | — | 仅回收站条目，删除文件及相关引用。 |
| `PUT /api/diff-group/create` | 创建差分组 | ✓ | ✓ | — | — | — | — | 使用未分组活动图片。可选诊断头 `X-Picfolio-Trace-Id` 仅用于关联日志。 |
| `PUT /api/diff-group/merge` | 合并差分组 | ✓ | ✓ | — | — | — | — | 至少两个有效差分组；可一并加入未分组图片。 |
| `PUT /api/diff-group/assign/{id}` | 加入差分组 | ✓ | ✓ | — | — | — | — | 未分组图片加入指定首图所在的组。 |
| `DELETE /api/diff-group/remove/{id}` | 移出差分组 | ✓ | ✓ | — | — | — | — | 移出首图可能触发换首图或解散。 |
| `DELETE /api/diff-group/dissolve/{id}` | 解散差分组 | ✓ | ✓ | — | — | — | — | 解除整组关联。 |
| `PUT /api/diff-group/{id}/order` | 调整组内顺序 | ✓ | ✓ | — | — | — | — | 图片详情的组内缩略图菜单；首图固定，整组原子更新。 |
| `PUT /api/diff-group/change/{id}/cover` | 更换差分首图 | ✓ | ✓ | — | — | — | — | 新首图必须来自同组。 |

## 标签和图片标签关联

标签的创建者与图片标签绑定的创建者是两个不同的字段。

| 接口 | 功能 | ADMIN | MANAGER | USER | VISITOR | UNKNOWN | 匿名 | 说明 |
| --- | --- | :---: | :---: | :---: | :---: | :---: | :---: | --- |
| `GET /api/tag/list` | 读取活动标签树 | ✓ | ✓ | ✓ | ✓ | — | — | 包含别名。 |
| `POST /api/tag/covers` | 查询标签封面 | ✓ | ✓ | ✓ | ✓ | — | — | 返回封面图片 ID 和自动或手动状态。自动封面可来自任何活动后代标签。 |
| `POST /api/tag/match` | 匹配标签 | ✓ | ✓ | ✓ | ✓ | — | — | 按正式名称和别名精确匹配。 |
| `GET /api/item/{id}/tags` | 读取单张图的标签 | ✓ | ✓ | ✓ | ✓ | — | — | 返回绑定的动作提示。 |
| `POST /api/item/tags/batch/list` | 批量读取图片标签 | ✓ | ✓ | ✓ | ✓ | — | — | 网页单选和多选均用此接口读取。 |
| `PUT /api/item/tags/batch` | 批量添加或移除图片标签 | ✓ | ✓ | △ | — | — | — | USER 可以添加现有标签，只能移除自己创建的绑定。差分组内逐条校验，任一绑定越权则整批返回 403。 |
| `POST /api/tag/add` | 创建标签 | ✓ | ✓ | ✓ | — | — | — | 可复用同名软删除标签，并将其创建者设为当前用户。 |
| `PUT /api/tag/{id}` | 修改标签定义 | ✓ | ✓ | △ | — | — | — | USER 只能操作自己创建的标签。 |
| `PUT /api/tag/parents/batch` | 批量移动标签 | ✓ | ✓ | △ | — | — | — | USER 必须拥有所有被移动标签；可选他人创建的标签为上级。 |
| `PUT /api/tag/merge` | 合并标签 | ✓ | ✓ | △ | — | — | — | USER 必须拥有所有参与项，包括保留的标签。 |
| `POST /api/tag/{id}/aliases` | 追加标签别名 | ✓ | ✓ | △ | — | — | — | USER 只能操作自己创建的标签。软删除的标签名可用作别名。 |
| `PUT /api/tag/{id}/cover` | 设置或重置封面 | ✓ | ✓ | △ | — | — | — | USER 只能操作自己创建的标签；手动封面需是直接关联的活动图片。 |
| `POST /api/tag/delete/{id}` | 软删除标签 | ✓ | ✓ | △ | — | — | — | USER 只能操作自己创建的标签。 |

图片标签查询只为 ADMIN、MANAGER 或创建该绑定的 USER 返回绑定级 `delete`。图片详情据此显示移除按钮；保存时服务端也会检查本次操作涉及的同组绑定。

## 外部凭据和动态收集

| 接口 | 功能 | ADMIN | MANAGER | USER | VISITOR | UNKNOWN | 匿名 | 说明 |
| --- | --- | :---: | :---: | :---: | :---: | :---: | :---: | --- |
| `GET /api/credentials/providers` | 查看已接入平台 | ✓ | — | — | — | — | — | 返回平台及凭据字段说明。 |
| `GET /api/credentials` | 列出外部凭据 | △ | — | — | — | — | — | 只列本账号的凭据，不返回秘密。 |
| `POST /api/credentials` | 创建外部凭据 | ✓ | — | — | — | — | — | 新凭据归当前账号所有。 |
| `GET /api/credentials/{id}` | 读取凭据详情 | △ | — | — | — | — | — | 仅本人凭据，不返回秘密。 |
| `PATCH /api/credentials/{id}` | 编辑外部凭据 | △ | — | — | — | — | — | 仅本人凭据，校验版本。 |
| `PUT /api/credentials/{id}/default` | 切换平台默认凭据 | △ | — | — | — | — | — | 仅本人同平台的凭据。 |
| `DELETE /api/credentials/{id}` | 删除外部凭据 | △ | — | — | — | — | — | 仅本人凭据，校验版本。 |
| `GET /api/credentials/{id}/sync` | 读取动态同步状态 | △ | — | — | — | — | — | 仅本人凭据，返回状态与扫描边界。 |
| `PATCH /api/credentials/{id}/sync` | 修改动态同步设置 | △ | — | — | — | — | — | 仅本人凭据；支持启停和初始回溯数量。 |
| `POST /api/credentials/{id}/sync/run` | 提前执行动态同步 | △ | — | — | — | — | — | 仅本人凭据；仍受周期任务暂停、退避和账号状态约束。 |
| `POST /api/credentials/{id}/sync/reset` | 重新建立同步基线 | △ | — | — | — | — | — | 仅本人凭据，需明确确认。 |

## 收集

| 接口 | 功能 | ADMIN | MANAGER | USER | VISITOR | UNKNOWN | 匿名 | 说明 |
| --- | --- | :---: | :---: | :---: | :---: | :---: | :---: | --- |
| `GET /api/intakes` | 浏览待确认与历史 | △ | — | — | — | — | — | 只列本账号未隐藏的收集记录。 |
| `POST /api/intakes` | 手动添加链接 | △ | — | — | — | — | — | 仅本人收集记录，Pixiv 需本人凭据，公开 X 图片帖、B 站公开动态和图片直链无需平台凭据。 |
| `POST /api/intakes/batch` | 批量添加链接 | △ | — | — | — | — | — | 可混合提交 Pixiv 作品、公开 X 帖子、B 站公开动态和图片直链。凭据仅用于 Pixiv，仅新增本人收集记录中没有的来源。结果可打开本人新增或已有记录的详情。 |
| `GET /api/intakes/{id}` | 查看收集详情 | △ | — | — | — | — | — | 仅本人记录。 |
| `GET /api/intakes/{id}/media/{index}/preview` | 查看暂存媒体 | △ | — | — | — | — | — | 仅本人记录且媒体可预览。 |
| `POST /api/intakes/{id}/approve` | 确认入库 | △ | — | — | — | — | — | 仅本人待审记录；按选择入库，可打标签及创建差分组。新文件使用入库日期和当天序号命名。 |
| `POST /api/intakes/{id}/reject` | 拒绝待审作品 | △ | — | — | — | — | — | 仅本人待审记录。 |
| `POST /api/intakes/{id}/reopen-review` | 重新审核 | △ | — | — | — | — | — | 仅本人未隐藏、尚无结果图片且已拒绝或已批准但入库失败的记录。已拒绝可从历史行或详情恢复。 |
| `POST /api/intakes/{id}/retry` | 重试收集或入库 | △ | — | — | — | — | — | 仅本人失败记录。隐藏失败项由批量添加结果进入详情，显式恢复并重试。 |
| `POST /api/intakes/batch/retry` | 批量重试 | △ | — | — | — | — | — | 仅本人符合条件的失败记录。 |
| `DELETE /api/intakes/{id}` | 隐藏单条历史 | △ | — | — | — | — | — | 仅本人的已导入、已拒绝或失败记录。 |
| `POST /api/intakes/batch/hide` | 批量隐藏历史（含清除已拒绝） | △ | — | — | — | — | — | 仅本人的已导入、已拒绝或失败记录。 |
| `DELETE /api/intakes/imported` | 清理所有已导入历史 | △ | — | — | — | — | — | 只隐藏本人已导入记录，保留图片和去重信息。 |

## 任务、导入和维护

| 接口 | 功能 | ADMIN | MANAGER | USER | VISITOR | UNKNOWN | 匿名 | 说明 |
| --- | --- | :---: | :---: | :---: | :---: | :---: | :---: | --- |
| `GET /api/jobs` | 查看任务列表 | ✓ | — | — | — | — | — | 可按周期任务和一次性任务分类查询，无发起者限制。 |
| `GET /api/jobs/{id}` | 查看任务详情 | ✓ | — | — | — | — | — | 包含进度、配置和诊断结果。 |
| `PUT /api/jobs/{id}/config` | 更新任务执行配置 | ✓ | — | — | — | — | — | 按任务类型校验参数，下次领取生效。 |
| `POST /api/jobs/{id}/run-now` | 提前执行下一批 | ✓ | — | — | — | — | — | 仅未暂停的 `queued` 或 `retrying`。 |
| `POST /api/jobs/{id}/retry` | 重试失败任务 | ✓ | — | — | — | — | — | 仅未暂停的 `failed`。 |
| `POST /api/jobs/{id}/pause` | 暂停周期任务 | ✓ | — | — | — | — | — | 仅周期任务，支持 `queued`、`running`、`retrying`、`failed`。运行中的批次可完成。 |
| `POST /api/jobs/{id}/resume` | 恢复周期任务 | ✓ | — | — | — | — | — | 同暂停的任务类型及状态范围，保留进度。 |
| `POST /api/jobs/{id}/cancel` | 请求取消任务 | ✓ | — | — | — | — | — | 仅一次性任务；排队可直接取消，运行中或退避中请求取消。 |
| `DELETE /api/jobs/{id}` | 删除任务记录 | ✓ | — | — | — | — | — | 仅一次性且已成功、失败或取消。 |
| `POST /api/import/eagle/check` | 检查 Eagle 库 | ✓ | — | — | — | — | — | 检查服务端可读目录并返回统计。 |
| `POST /api/import/eagle` | 启动 Eagle 导入 | ✓ | — | — | — | — | — | 创建一次性导入任务。 |
| `POST /api/import/unsupported` | 重导未知格式文件 | ✓ | — | — | — | — | — | 创建一次性重导任务。 |
| `POST /api/snapshots/refresh` | 重建缩略图 | ✓ | — | — | — | — | — | 创建一次性重刷任务，可按图片 ID 和创建时间过滤。 |
| `POST /api/file-index/scan` | 扫描文件索引 | ✓ | — | — | — | — | — | 按存储日期核对正式文件与数据库引用，报告差异。 |

## Telegram 渠道、频道和推送

后台管理接口允许 ADMIN 管理全局渠道配置，无创建者归属限制。实际异步推送会复查渠道所有者与订阅创建者当前的 ADMIN 身份；Bot 的 `/id` 和 `/help` 另外使用 Bot 的 Telegram 用户 ID 白名单。详见 [Telegram Channels](./channels.md)。

| 接口 | 功能 | ADMIN | MANAGER | USER | VISITOR | UNKNOWN | 匿名 | 说明 |
| --- | --- | :---: | :---: | :---: | :---: | :---: | :---: | --- |
| `GET /api/channel/providers` | 查询渠道能力 | ✓ | — | — | — | — | — | 当前仅 Telegram。 |
| `GET /api/channel/connections` | 查看渠道连接列表 | ✓ | — | — | — | — | — | Bot Token 不回显。 |
| `POST /api/channel/connections` | 创建渠道连接 | ✓ | — | — | — | — | — | 保存并验证 Bot。 |
| `GET /api/channel/connections/{id}` | 查看渠道连接详情 | ✓ | — | — | — | — | — | 返回脱敏状态。 |
| `PUT /api/channel/connections/{id}` | 修改渠道连接 | ✓ | — | — | — | — | — | 可调整启停和 Bot 管理员白名单；校验版本。 |
| `POST /api/channel/connections/{id}/check` | 检查渠道连接 | ✓ | — | — | — | — | — | 检查 Bot 和接收冲突。 |
| `POST /api/channel/connections/{id}/takeover` | 接管 Bot 消息接收 | ✓ | — | — | — | — | — | 允许移除已有 Webhook，保留待处理 updates。 |
| `GET /api/channel/rooms` | 查看频道列表 | ✓ | — | — | — | — | — | 可按渠道筛选。 |
| `POST /api/channel/rooms` | 创建频道 | ✓ | — | — | — | — | — | 支持私聊、群组、频道、话题。 |
| `GET /api/channel/rooms/{id}` | 查看频道详情 | ✓ | — | — | — | — | — | 含验证状态。 |
| `PUT /api/channel/rooms/{id}` | 修改频道 | ✓ | — | — | — | — | — | 可改名称及启停，地址固定。 |
| `POST /api/channel/rooms/{id}/verify` | 验证频道地址 | ✓ | — | — | — | — | — | 验证 chat 类型及 Bot 权限。 |
| `POST /api/channel/rooms/{id}/test` | 测试发送 | ✓ | — | — | — | — | — | 创建幂等的测试发送事件。 |
| `GET /api/channel/subscriptions` | 查看推送订阅列表 | ✓ | — | — | — | — | — | 可按频道筛选。 |
| `POST /api/channel/subscriptions` | 创建推送订阅 | ✓ | — | — | — | — | — | 针对单个频道配置触发条件和发送方式。 |
| `GET /api/channel/subscriptions/{id}` | 查看推送订阅详情 | ✓ | — | — | — | — | — | 含订阅规则及状态。 |
| `PUT /api/channel/subscriptions/{id}` | 修改推送订阅 | ✓ | — | — | — | — | — | 校验版本并更新规则或启停。 |
| `POST /api/channel/preview` | 测试订阅匹配 | ✓ | — | — | — | — | — | 使用普通图片或差分首图预览，不发送。 |
| `GET /api/channel/events` | 查看执行记录 | ✓ | — | — | — | — | — | 返回进度、结果和当前允许的操作。 |
| `POST /api/channel/events/clear` | 清理完成记录 | ✓ | — | — | — | — | — | 隐藏成功或跳过且不存在未知发送步骤的记录。 |
| `POST /api/channel/events/{id}/{action}` | 重试、取消或处理未知发送结果 | ✓ | — | — | — | — | — | 操作受事件状态和版本限制；`resolve_sent` 和 `resolve_retry` 需明确确认。 |
| `DELETE /api/channel/{kind}/{id}` | 删除渠道、频道或订阅 | ✓ | — | — | — | — | — | `kind` 为 `connections`、`rooms` 或 `subscriptions`；校验版本并停用关联配置。 |

## 前端动作提示

- 登录和用户检查返回账号级 `allowed_actions`。ADMIN 有 `upload_image`、`manage_similarity`、`register_user`、`update_user_role`、`update_username`、`manage_channels`、`add_tag`、`batch_add_tag`；MANAGER 有 `upload_image`、`manage_similarity`、`add_tag`、`batch_add_tag`；USER 有 `add_tag`、`batch_add_tag`；VISITOR、UNKNOWN 为空。
- 媒体响应另外为 ADMIN、MANAGER 返回 `edit`、`update_source_url`、`delete`，为 USER 及以上返回 `add_tag`。图片标签查询返回的绑定级动作见标签表。

## 更新规则

每次新增、删除 API，或者修改现有接口的功能、角色门槛、归属、状态限制或对应页面入口时，在同一改动中更新本表。新增方法分别记录对应的 HTTP 方法和实际注册路径，兼容路由也需列出。更新时同时核对 handler 和 service，标注 `△` 的适用范围，再同步 [API Reference](./api.md) 和相关 `activity-api/` 示例。
