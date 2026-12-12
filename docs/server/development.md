# Server Development

## 本地验证

在 `server` 目录执行：

```bash
cargo fmt --check
cargo check
cargo test
```

当前自动测试使用临时 SQLite 和临时存储目录，覆盖：

- Job 到期重试、取消、恢复、结果和脱敏参数。
- 批量 Tag 公共集合语义、差分组同步和事务回滚。
- 差分组创建、换首图、移出、解散、删除和非法媒体校验。
- Tag 重激活、树缓存失效和父级环检测。
- 登录 Cookie、Session 提取和会话缓存竞争。
- Job HTTP 生命周期、Tag handler 权限和 `/api` 专用 404。
- 用户角色、数据库初始化、错误状态码、密码校验和文件类型识别。
- 真实 PNG 入库、hash 去重清理、原图/快照路径和缩放结果。
- Eagle 检查与分批续跑导入、不支持格式重导游标和旧数据库迁移。
- 上传与原图下载响应、用户注册/改密/改角色，以及快照任务断点续跑与取消。
- 手动缩略图重刷的范围校验、强制重建、固定扫描上界与失败项 checkpoint 重试。
- 图片列表/详情角色动作、编辑删除校验、系统版本和请求计时中间件。
- 差分组 handler 完整生命周期、批量 Tag 查询顺序，以及 Eagle/不支持格式任务的跨批 checkpoint。
- Job 优先级/延期领取、分页筛选、重试耗尽、活动类型、终态删除和持久化 JSON 容错。
- 通用 SQLite helper、时间解析、配置路径、权限码序列化和未知媒体类型/损坏文件边界。
- 日志格式/级别过滤、快照调度去重与空库行为，以及用户凭据空值校验。
- Tag 删除/父级边界、重复和已删除 Tag 输入，以及同一差分组多成员批量同步去重。
- Tag 唯一性/手动重激活所有权、媒体删除清理、Eagle 异常统计、重导日期和剩余状态机边界。
- 按链接审核、部分媒体导入、来源去重、差分组与 Tag 原子写入，以及重启暂存校验/隔离和批准入库失败后的重新审核。

截至 2026-10-17 最近一次代码验证：服务端 176 项通过、3 项网络测试跳过，前端 27 项单元测试、类型检查和构建通过；这是未提交工作区的验证结果，不表示已提交或发布。Job 分类筛选测试覆盖超过一页的手动历史、独立计数/分页、非法类别和周期任务保护。真实 Pixiv 在线测试依赖有效凭据和网络，默认跳过不能当成在线验收通过；日常回归不得输出、提交凭据或未经用户检查删除下载结果。

如果修改同时影响前端，在 `web` 目录执行：

```bash
npm run test:unit
npm run typecheck
npm run build
```

## GitHub PR 检查

`.github/workflows/ci.yml` 在面向 `main` 的 Pull Request、推送到 `main` 以及手动触发时运行：

- `Server`：`cargo fmt --check`、`cargo check --locked`、`cargo test --locked`。
- `Web`：`npm ci`、`npm run test:unit`、`npm run typecheck`、`npm run build`。
- `Required checks`：汇总前两项结果，任一任务失败或取消时均失败。

GitHub 分支保护或 Ruleset 应要求 `Required checks` 成功后才能合并，并启用“Require a pull request before merging”。workflow 不设置路径过滤，确保文档-only PR 也会产生 required check，避免检查长期处于等待状态。

## 发布 Tag

合并 PR 时，在合并提交的 commit message 中单独写一行 `/release v1.2.3` 或 `/release v1.2.3-rc.1`。推送到 `main` 后，`.github/workflows/tag-release.yml` 会从该提交创建 Tag；没有该命令的提交会自动跳过。已有 Tag 不会被覆盖。该工作流会直接调用 Docker 构建和 GitHub Release 发布工作流，避免 GitHub Actions 通过 `GITHUB_TOKEN` 推送 tag 时不触发其他 tag workflow 的限制。Docker 发布会缓存 Rust 编译产物、前端依赖和 BuildKit 镜像层；已停用的浏览器扩展不再构建或上传。手工推送 `v*` Tag 时仍会分别触发 Docker 和 Release 工作流。

## HTTP 示例

接口示例位于：

- `activity-api/user.http`
- `activity-api/item.http`
- `activity-api/tag.http`
- `activity-api/import.http`
- `activity-api/pixiv.http`
- `activity-api/credentials.http`
- `activity-api/system.http`

## 修改规范

跨端实体和 API 语义变更先更新 [Common Project Knowledge](../common/README.md)，服务端实现变更再同步本目录文档。

- 新增、删除或修改接口功能、权限或对应页面入口时，同步更新 [角色权限表](./permissions.md)。路由变更同时更新 [API Reference](./api.md) 和 `activity-api` 示例。
- 新增权限时同时更新 `AllowedAction`、`/api/user/check`、登录响应和 API 文档。
- handler 只负责请求解析、权限校验和响应转换。
- service 负责业务规则、事务和数据库读写。
- 多 item 或差分组操作必须保证事务一致性。
- 修改 Tag 关系时不要重新引入单图片绑定/解绑接口；统一使用批量最终列表接口。
- 修改数据库结构时新增不可变的 `server/migrations/NNNN_description.sql`，并同步更新索引与本文档；不要以应用版本或启动补丁判断 schema 状态。
- 不要把真实密码、Cookie、绝对生产路径或媒体文件写入 HTTP 示例和文档。

## 关键回归点

外部凭据回归：0020/0021 保留旧 v1/v2 密文及 owner/时间，重复启动可读；新 v3 加密 KV 并绑定 ID/owner/provider，错密钥和身份交换失败。认证用法由平台代码固定解释，响应仅 field_names，无类型和秘密值；验证部分键更新/删除/保留、Pixiv PHPSESSID 必需、多 Cookie 组合/注入拒绝/仅主站附加，以及通用非 Header 字段不受 Cookie 规则误限。另覆盖版本冲突、默认唯一、并发和回滚、旧 API 更新 PHP 时保留其他字段及默认删除不自动换账号。

修改媒体或 Tag 逻辑后至少验证：

1. 普通 item 的查询、修改和删除。
2. 差分组首图和成员的列表、详情、删除、移出和解散行为。
3. 单个 item 调用 `/api/item/tags/batch`。
4. 多个 item 计算公共 Tag 后批量添加和删除。
5. Tag 本身的创建、名称修改、父级修改和软删除。
6. `USER`、`MANAGER`、`ADMIN`、`VISITOR` 的权限边界。
7. 未知 `/api` 路径返回 `API route not found`。

## 当前边界

- 用户 session token 的哈希保存在 SQLite；有效会话可跨服务重启。
- 视频时长当前可能为 `null`。
- `final_tag_ids` 可以为空；空集合用于清空目标 Item 当前共有的 Tag。
- 导入任务是异步任务，kill 是协作式终止，不会强制杀线程。
- Job 运行配置存于各条 `jobs.execution_config`，配置 API 必须校验取值，Worker 每次领取读取任务自己的配置；Worker 数量继续由启动配置决定。旧按类型配置仅用于尚未初始化任务的兼容初始化。

别名相关测试覆盖 migration 0015 保留 Tag/绑定、精确匹配与大小写/全半角差异、去重/清空/校验、主名称唯一性、跨标签共享别名/别名与主名称冲突拒绝、多候选匹配去重、软删排除与恢复后共享匹配、并发共享别名与缓存填充、expected 并发拒绝、编辑回滚、追加幂等、权限及旧编辑接口保留别名。无需新增依赖或修改 lockfile。

历史搜索回归：验证多页关键词、状态/作者组合、总数一致、隐藏记录排除及用户隔离；关键词中的 %/_ 仅作字面文本。故障提示验证 HTTP 状态及阶段保留、原始 Cookie/URL/parser 文本不泄漏，旧通用错误仅在重试后更新。

周期任务暂停回归：migration 0016 保留旧记录且 paused 默认 0；暂停/恢复仅 ADMIN 和后台周期任务可用；queued/retrying 暂停不被领取且不制造短轮询；运行中暂停不丢 worker lease/checkpoint，当前批次完成后不再领取；重启初始化及失联恢复保留暂停标记；恢复使等待任务立即到期并唤醒 Worker；failed 恢复不清除错误，需要显式重试；立即执行/重试/画师立即扫描不能绕过暂停。

历史批量回归：跨页超过 20 条失败记录按服务端筛选一次固定目标全部处理，验证状态变化不漏页；用户隔离、隐藏行排除、手动排除、ID 去重、字面特殊字符和实际作者优先规则；混合状态只处理符合操作的条目，局部入库失败保留明细并继续，批量隐藏事务保留候选/Item/去重，不能重新排队隐藏失败记录；ADMIN 权限和互斥选择请求校验。

差分组合并测试覆盖：两个完整组与普通图片原子合并、重复 ID 去重、指定原组首图作共同首图；拒绝普通图片作首图、单组、非首图、已分组普通图片、缺失图片、非图片和并发首图变化，失败后保持各组及普通图片归属；USER 拒绝、MANAGER 可操作。

合并图片回归覆盖：Tag/链接并集与去重、软删除来源及保留操作人、源图恢复、忽略已删除 Tag、处理重复 ID、非法/缺失/回收站/非图片输入拒绝、未选差分组成员保留及目标组 Tag 同步、最终写入失败后连同删除/分组/Tag 全部回滚、USER 拒绝和 MANAGER 成功。

用户名修改测试覆盖：ADMIN 修改本人及他人；VISITOR/USER/MANAGER 修改本人或他人均 403；唯一性/空白/超长/控制字符/用户缺失校验，密码/ID/角色/现有会话保留，管理员改名后重新初始化不重建 admin，登录/check 仅 ADMIN 返回 update_username。

批量标签父级验证：覆盖混合所有者权限拒绝、缺失/删除目标、非法上级与循环时整批回滚，以及重复 ID 去重、移到顶层、树缓存刷新；handler 拒绝低角色及缺失 parent_id。

标签合并验证：去重别名、普通与回收站图片绑定迁移、保留目标身份、子标签迁移及祖先合并到后代的循环规避、Intake 已保存选择映射和 state_version 更新；覆盖权限、缺失/删除目标、不属于集合的目标、别名超限及数据库失败时事务回滚。

合并主名称回归：来源主名称进入目标别名且后续编辑正常；连续合并保留全部旧词并更新合并去向，普通软删除/活动名称仍禁止用作别名，旧来源不可绕过目标别名冲突恢复。迁移仅新增可空标记，已有数据保留。



请求限速回归：并发客户端不重叠、按响应完成时间计算间隔、失败后也等待、旧配置默认值及范围校验。Job续约回归：执行等待期间保活、停止后仍可回收、旧租约不能刷新替代Worker或终态记录；请求超过批次预算后正常重新调度，不增加失败次数。

403回归：解析和下载各阶段只记当前失败、同作品后续媒体及后续链接保持未尝试、记录批次提前结束并按正常周期调度；404不会误触发提前结束。发现/下载共同遵守平台退避，未请求项不消耗次数。


## 关注动态收集（0022）

全局 crawler、每份凭据的同步状态、版本/租约保护、平台退避、有限分页和升级边界统一见 [Following Feed And Intake](../server/subscriptions.md)。Web入口为“收集”，只含待确认/历史；设置“平台凭据 → 动态收集”复用 useCredentialSync 和 CredentialSyncDialog，周期任务唯一“内容收集”卡片。旧订阅CRUD、头像、选择器和响应subscriptions已删除；已有候选、审核、Tag和同步入库保留。

全局爬虫回归：0022升级/回滚保留候选、凭据和外键；唯一Job、同轮发现→下载、单一周期、阶段配额，普通入队不提前；0/N首次回溯、重复/重叠页、头部变化与窗口缺口；旧凭据快照不提交、新Cookie重新验证、换账号阻塞；403停止后续链接但保留已暂存媒体。FakeConnector仅供隔离测试，真实上游验证须用户授权且仅输出脱敏结构结论。

统一周期回归：本轮发现的候选同轮暂存；旧未来下载时间和 first_phase 不得阻挡下载，v1保留计数/退避/轮转并输出v2。立即检查提前完整流程，普通积压不紧密续跑，暂停/版本冲突/403保护保持。旧配置可启动，新配置仅一个 interval_seconds。

合并扫描回归：请求计数验证新订阅发现/资料/头像各一次，缓存期仅发现，手动与过期资料刷新不重复下载相同地址头像，来源地址变更或本地缓存缺失才重新下载；发现失败不增加资料尝试时间。403/429共用停止策略并保留已成功发现结果。

## 内部事件回归

事件测试覆盖独立身份/截止时间、业务与事件同事务及事件 INSERT 故障回滚、256项分块原子性、无变化/无消费者跳过、撤销后重查、消费者独立重试/耗尽/panic、未知版本/缺失消费者、重启截止时间、失效 lease 恢复及旧线程写入保护、唯一 Job 暂停/恢复/重调度、历史清理、单连接池和并发写入。审核事件共用 operation_id，普通入库 Created/Reused/Restored 独立记录。执行范围与限制见 [Internal Events](./events.md)，已通过 FakeTelegram 覆盖生产频道 Hook，尚无真实 Bot 联调或生产负载基准验收。


渠道回归覆盖凭据加密/不回显、每Bot白名单和撤权、管理员命令/匿名拒绝、根事件与发送去重、独立订阅、当前Tag重查、429延期、unknown显式恢复、长文部分成功不重发、旧receiver游标隔离、软删除身份恢复、90天裁剪与迁移保留原事件。HTTP使用 activity-api/channel.http，所有示例凭据需自行替换。

适配器隔离回归使用两个非 Telegram 协议格式的 Fake，验证按 provider 分派、各自的分批策略/目标参数/消息回执、未知 provider 拒绝及重复注册拒绝；旧单图 progress 的新增字段默认兼容。这些 Fake 只验证接口契约，不代表新增平台已开放。Telegram 集成回归继续覆盖首图事件过滤、整组预览/原图相册、多批回执、未知结果及成员变更后停止发送。


公共凭据加密测试覆盖旧Pixiv/Telegram v1格式双向兼容、原始密钥字节派生、随机nonce、身份/密钥/密文篡改拒绝、Unicode损坏输入不panic，以及渠道TOML/环境变量优先级、生产禁用开发密钥和配置输出脱敏。此重构不增加数据库迁移或依赖。
