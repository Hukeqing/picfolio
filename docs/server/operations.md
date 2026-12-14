# Server Operations

## 配置加载

配置来源按优先级组合：

1. 当前工作目录的 `config.toml`（可选）。
2. `PICFOLIO_` 前缀环境变量，使用下划线分隔嵌套字段。

配置结构：

```toml
env = "prod"

[storage]
root = "./storage"
data_dir = "data"
cache_dir = "cache"

[logging]
dir = "logs"

[pixiv]
# Shared across all Pixiv requests, accounts and Jobs; gap after response completion.
request_interval_ms = 3000

[pixiv.encryption]
# Required for persistent third-party authentication state. Set this in
# production through PICFOLIO_PIXIV_ENCRYPTION_KEY, not in source control.
key = "replace-with-a-private-high-entropy-secret"

# Optional file equivalent of PICFOLIO_CHANNEL_ENCRYPTION_KEY:
# [channel.encryption]
# key = "replace-with-a-separate-private-secret"

[jobs]
# Worker 数量在启动时初始化。
worker_concurrency = 2
```

接入已有实例时，先停止旧进程，备份整个存储目录并记录部署中使用的加密密钥。将部署环境变量的应用前缀统一改为 `PICFOLIO_`，保留已有变量的后缀和值。继续挂载原存储目录，保证 `database.db`、原图、缩略图和待审暂存文件跟随同一实例启动。

第三方平台凭据和 Telegram 渠道分别使用 `PICFOLIO_PIXIV_ENCRYPTION_KEY` 和 `PICFOLIO_CHANNEL_ENCRYPTION_KEY`，均须沿用各自原有的生产密钥。此前使用浏览器桥接密钥的部署可将该值放入 `PICFOLIO_PIXIV_ENCRYPTION_KEY`；配置加载器也支持 `PICFOLIO_BROWSER_BRIDGE_ENCRYPTION_KEY` 和 `[browser.bridge.encryption]` 回退。仅依赖默认开发密钥的测试实例需在换版前另行保存测试凭据，以便按需重新录入。

`jobs.worker_concurrency` 控制启动时创建的全局 Worker 数量。批次大小、时间预算和周期任务参数保存在各个 `jobs.execution_config`，可在设置页的任务详情修改；修改后下一次领取使用新配置。首次升级时仅为尚未初始化的任务从旧 `[jobs]`、`[jobs.kinds.*]` 和 `[crawler]` 读取默认值，随后数据库是配置来源。新任务从启动时的默认值生成独立副本。旧配置可保留用于兼容，但不覆盖已经保存的任务配置。

发现→下载在同一轮串行执行，共用 interval_seconds；数量配额和阶段预算仍独立限制，详见下方“关注动态爬虫（0022）”。

暂存文件存于 cache/intake-staging，作为待审业务数据不能按普通缓存清理；中断恢复和历史版本迁移见 Data Model。

SQLite 启动时使用 WAL 模式和 5 秒 busy timeout。后台 Job 更新 checkpoint 时，普通登录和查询可以继续读取数据库；短暂的写锁竞争会等待而不是立即失败。

下载 Job 按 Intake ID 顺序领取到期链接；仅对旧批准记录/重启恢复保留优先入库分支，新确认同步执行。同一链接在一轮内可继续解析和暂存多张媒体，但一轮只计为一条。失败或时间预算不足时保留状态，下个周期间隔到期后续跑。

兼容判断中，仓库自带的 Pixiv 开发密钥视同“未配置新密钥”；若部署指定了浏览器桥接密钥，则优先使用该密钥。保存新 Cookie 后必须持续使用同一有效密钥。

用户会话的 token 哈希及创建/过期时间持久化在 `users.session_tokens` 中。Picfolio 登录 Cookie 有效期和服务端 token 有效期均为 7 天；服务重启不会退出用户。每次新登录会增加一条 token 记录，过期 token 会在该用户下一次登录时清理。修改密码或角色会撤销该用户所有有效会话。这不是 Pixiv Cookie 的有效期；Pixiv 会话寿命由平台决定，失效后需手动更新。

访问图片或详情文件时不会生成缩略图。周期任务 `periodic-snapshot-0` 使用 ID 游标顺序检查缺失缩略图，不再分片。迁移 0023 使用旧活动分片的最小游标合并，保留失败列表和暂停状态，可能重复文件存在检查；缺少分片时从零检查。管理员可另外创建一次性 `refresh_thumbnails`，按 ID / 创建时间范围强制刷新。

每批时间预算 `max_batch_seconds` 可配置为 1–600 秒，现有任务配置与各任务默认值保持不变。每次领取使用当前 Job 的 `execution_config` 快照，按批次数量和时间预算执行；正在处理的单项不会被预算强制中断。周期任务批次结束后按各自的间隔重新调度；手动任务可续跑。修改配置不会立即改变已经排定的时间，可使用“立即执行”提前下一批。

空闲 worker 采用动态轮询而非每秒固定查询。它会读取最近的延迟 Job 计划时间和运行中 Job 的 lease 到期时间，并在距离该时间一半时复查；默认最短等待 30 秒，最长等待一小时。例如下一项工作一小时后执行，会在约 30 分钟后再次查询。本进程创建、重试、续跑、恢复或请求取消 Job 后通过内存通知立即唤醒 worker；SQLite 仍是唯一事实来源，动态等待负责重启和通知遗漏时的兜底。

Telegram 发送节流保存在“事件调度”Job 的 `execution_config.telegram_pacing`，可在设置页任务详情编辑；新值从下一次领取的批次生效，不需要重启。默认聊天间隔 4000ms、Bot 间隔 100ms、最大聊天间隔 60000ms、429 余量 1000ms、恢复阈值 20 次。聊天间隔范围 1000–60000ms，Bot 间隔 100–60000ms，自适应上限不小于聊天间隔且最多 3600000ms，余量 0–60000ms，恢复阈值 1–10000。已保存的下一次发送时间不会因缩短配置被提前。配置无法控制同一 Bot 在其他程序中的发送；平台仍可能返回 429。详见 [Telegram Channels](./channels.md)。

## 启动

在仓库根目录运行服务端，以便读取随源码提供的 `config.toml`。首次启动前通过环境变量提供[初始管理员密码](#管理员初始化)。

```bash
cargo run --locked --manifest-path server/Cargo.toml
```

服务监听 `0.0.0.0:4510`，默认开发访问地址为 `http://127.0.0.1:4510`。

启动过程：

1. 加载配置和日志。
2. 创建 storage root。
3. 初始化 SQLite，并按 `schema_migrations` 事务化执行缺失迁移。随后执行一次 `PRAGMA optimize=0x10002`，由 SQLite 按需更新索引统计，供图片列表和入库热力图等查询选择索引。统计维护失败时记录警告，服务继续启动。
4. 初始化连接池和管理员账号，随后启动业务 service、持久化 Job service 和 worker。
5. 启动 Actix Web。

## 文件存储

媒体文件使用相对路径保存，通常为：

```text
YYYY/MM/DD/<name>.<ext>
```

原始文件位于 storage data 目录，快照和派生文件位于 cache 目录。普通删除只会把 Item 移入回收站，文件会保留以支持恢复；仅回收站中的永久删除才会尝试删除原始文件、快照和 cover，缺失文件会被忽略。

外部 Intake 的暂存文件位于 `cache/intake-staging/<intake_id>/<media_index>/original`。该目录不是可随意清除的普通缓存：仍在 `queued`、`downloading`、`staged` 或 `importing` 的记录必须保留其暂存文件。启动恢复发现暂存文件大小或哈希不符时，先将现存文件移至 `cache/intake-quarantine`，再安排重新下载，避免反复读取损坏文件；不会直接删除该文件。已导入或失败的暂存文件当前保留用于诊断，后续会增加独立保留期清理。

媒体入库会先写入文件再登记数据库；若媒体分析或数据库登记失败，服务会清理本次刚写入的文件，避免 hash 冲突等失败留下孤儿文件。

服务启动时不再扫描正式媒体目录或隔离未引用文件。管理员可在设置页使用「文件索引扫描」，按 `YYYY/MM/DD` 存储日期分批核对正式目录和 SQLite，结果在一次性任务详情中查看。扫描只报告差异；以前已隔离的文件保留原位置。

## 预览与派生文件

- snapshot 接口统一返回 PNG。
- 后台 Job worker 每批处理后写入 SQLite checkpoint；服务重启会恢复过期的 running Job，并完成遗留的取消请求。可重试 Job 到达计划时间后会被重新领取。固定周期缩略图 Job 在每批扫描结束后按 `schedule_interval_seconds` 运行，默认 600 秒；单个坏文件会记录警告并跳过，不会使整个周期任务失败。可捕获的单图片生成错误会写入 checkpoint，连续失败 3 次后标记为 `abandoned`，后续周期只跳过该图片；进程级 OOM 无法被 Job 捕获，仍需通过并发和单图内存限制避免反复触发。
- 不支持格式重导使用“仍保留的已处理文件数”作为扫描游标；成功重导并删除 `.bin` 后不会跳过后续文件，进度单独按已扫描数量累计。
- PSD 入库时保存原始文件，详情或快照请求可能按需生成 cover。
- JPEG 快照使用 `jpeg-decoder` 和 `fast_image_resize`，其他图片使用 `image`。
- 快照生成由同步 Job Worker 执行，并发受全局 Worker 数量影响；当前没有独立的图像解码并发门或统一内存预算。

## 资源使用与当前限制

当前部署目标是低 CPU、低内存额度，用户已决定本版本保持现有实现。每小时限批降低平均负载，不等于保证处理峰值；空闲 Worker 动态等待，也不意味着执行中有 CPU 使用率限制。

- 仓库配置为 2 个后台 Worker、1 个缩略图周期任务；同一导入 Job 内媒体顺序下载，但缩略图与其他 Job 可以同时执行。HTTP 服务另有 12 个 Actix Worker，不受后台 Job 数量配置控制。
- Pixiv JSON 响应上限为 2 MiB，原图响应上限为 50 MiB；响应完整缓冲到内存后写盘，没有流式落盘。连接超时为 10 秒，请求总超时为 60 秒。
- 入库为读取宽高而完整解码原图，缩略图还会解码、转 RGB、缩放和编码。压缩文件上限不是解码内存上限；例如 10000×10000 图片的一份 RGBA 像素缓冲约 381 MiB，实际还需其他缓冲和服务内存。
- `max_batch_seconds` 只在后台单项边界检查，不强制终止正在执行的请求或解码；人工确认同步入库在 HTTP 线程内执行，不受后台批次预算约束。单项可能超过 30 秒；一轮 10 个链接也不等于仅下载 10 张图片。
- 暂存媒体预览接口读取整个文件到内存后响应；浏览器同时请求多张原图预览时，内存需求可能重叠，不能只按后台下载并发估算。
- 重启时逐个复核待审文件 SHA-256，使用 64 KiB 读缓冲，内存较低但耗时随暂存总字节数增加。关注动态按页面有界扫描。

流式下载/复制/hash、只读图片头获取尺寸、解码前像素限制、统一图像内存预算和多图准备阶段可恢复化都是后续优化方向，尚未实施。不能将当前批次配置描述为硬性资源保障。

## Docker 与群晖项目

### 脚本部署

[启动脚本](../../start_picfolio.sh) 使用本机 Docker Compose 项目 `picfolio-quickstart`。首次运行自动生成三项独立随机值，后续运行拉取 `latest` 并复用原目录。使用 `docker logs --tail 50 picfolio` 检查启动日志。备份前执行 `docker stop picfolio`，备份范围包括隐藏文件 `~/.picfolio/.env` 和整个 `~/.picfolio/data`。若目录不完整，先恢复备份，避免生成与原图库不匹配的密钥。

新仓库首次仅推送 `main`，使用普通提交信息即可运行 CI；Docker 发布由 `v*` 标签、主分支提交中独占一行的 `/release vX.Y.Z`，或手动运行镜像工作流触发。

发布前在 GitHub 仓库 Secrets 设置 `DOCKERHUB_USERNAME` 和有推送权限的 `DOCKERHUB_TOKEN`；向组织发布时另设仓库变量 `DOCKERHUB_NAMESPACE`。镜像发布为 `<命名空间>/picfolio:<版本>` 和 `<命名空间>/picfolio:latest`。Docker 构建上下文从 `build_picfolio.sh` 的输出中选取程序、许可证、默认配置和前端构建文件。容器工作目录为 `/app/picfolio`，默认存储卷挂载点为 `/data`。

发布镜像在 x86-64 基线下编译 Rust 与内置 SQLite，并在发布前检查 SQLite 初始化函数不包含 AVX 指令，兼容不支持 AVX 的 x86-64 CPU；这项检查只覆盖该初始化函数，不替代目标设备启动验证。

容器启动前通过环境变量设置稳定的 `PICFOLIO_PIXIV_ENCRYPTION_KEY`，并持久挂载配置所指向的 storage root。密钥不写入仓库或示例；兼容旧密钥变量的规则见本页配置加载部分。

Docker 已创建容器的环境变量不能通过普通启动参数原地追加；应在 Container Manager 的项目 Compose 定义或容器编辑/复制重建流程中增加变量，再重新部署。保留原数据挂载与配置；宿主机绑定目录必须真实存在，并使用 NAS 的实际卷路径，不能把容器内路径当成宿主机目录。更新项目 YAML 后需要重新部署，单纯停止再启动旧容器不会应用新定义。

## 日志

日志由 `src/log` 初始化，日志目录由配置决定。生产环境的 INFO、WARN 和 ERROR 写入应用日志；panic 的原因和位置也写入应用日志并保留在标准错误输出。日志初始化前的失败只能输出到标准错误，容器中可通过 `docker compose logs` 查看。服务启动、数据库版本、任务和导入过程会写入日志。

配置日志只显示加密密钥是否已设置，不输出密钥值。旧版本可能曾将密钥写入日志，分享或归档旧日志前应先检查并脱敏。

Job 生命周期日志统一包含 `job_id` 和 `kind`，覆盖 Job 创建、Worker 领取、批次开始与结束、重新调度、重试、完成、取消和失败。snapshot 批次日志额外包含 `last_item_id`、处理数量、失败数量和耗时；成功处理的单个图片不逐条记录，单图片失败使用 `warn` 记录图片 ID、尝试次数和是否放弃。排查任务时优先按 `job_id` 搜索，再结合 `kind` 还原执行链路。

差分组创建日志使用 `diff_group_create` 和 `trace_id` 关联请求、失败与提交后只读核对。日志只包含操作者 ID、首图 ID、请求成员 ID、实际成员 ID 和错误；不包含媒体内容或登录凭据。前端控制台同一 `trace_id` 可看到弹窗打开时与提交时的选中 ID。若出现 `phase=mismatch`，表示提交后查询到的成员与本次请求不一致；若请求日志本身缺少图片 ID，则先排查前端选中状态。

## 静态资源和错误兜底

- `Files::new("/", "./public")` 提供前端静态资源。
- 非 API 未匹配请求 fallback 到 `./public/index.html`。
- `/api` 有独立 404 handler，返回 `API route not found`。
- 因此 API 路由缺失不会再被静态资源错误 `No such file or directory (os error 2)` 掩盖。

## 管理员初始化

空用户库首次启动时，通过环境变量 `PICFOLIO_INITIAL_ADMIN_PASSWORD` 提供至少 16 个字符的初始密码（长度校验不计首尾空白）。服务创建用户名为 `admin`、角色为 `ADMIN` 的账号。请通过部署环境注入密码，避免写入版本控制。首次启动成功后可移除此变量。

升级时，若初始账号仍使用旧版固定密码，服务会在监听 HTTP 之前要求提供同一变量，更新该账号密码并撤销其已有会话。账号改过名也适用。已有自定义密码的实例直接启动，已有账号和会话保留。

## 暂停后台周期任务

管理员可在设置页逐任务暂停/恢复。暂停设置持久化，服务重启仍保留；等待任务立即停止领取，运行任务完成当前批次后停下（不是强制终止单个网络请求或图像解码）。恢复 queued/retrying 任务后立即到期，从原 checkpoint 继续；失败任务恢复后仍需手动重试。暂停的 Job 不参与空闲 Worker 下一次计划时间计算，但运行中的 lease 仍照常回收，回收后继续保持暂停。画师“立即扫描”不会绕过暂停。

## 关注动态爬虫（0022）

升级前停止旧进程并备份完整 SQLite 数据库，启动时自动迁移。旧下载暂停保留为全局暂停，已有候选和文件不删除，原 Cookie 不需重填；动态同步默认关闭，管理员到“平台凭据 → 动态收集”选择回溯量后开启。旧订阅和头像接口移除，旧头像缓存不在升级事务中递归清理。回退必须配套还原升级前数据库，不混跑新旧进程。

只有 periodic-crawler-0 一个爬虫 Job。默认每 3600 秒收集，发现最多 10 个账号、每个 2 页，下载最多 10 个链接；两个阶段各有 30 秒预算，整轮预算 60 秒。参数保存在该任务的 `execution_config` 中并可在设置页调整。预算不会强制终止在途操作。

Pixiv 仍使用轻量 HTTPS、固定主站/媒体域白名单、禁止重定向及主站限定 Cookie；串行请求默认结束后间隔3000ms（pixiv.request_interval_ms，100–60000）。Worker每15秒独立续约，单请求保留60秒总超时。新入队/下载重试不提前批次，显式立即检查提前完整收集。内容收集可暂停/恢复，不能取消/删除；全局立即执行仍遵守阶段时间和平台退避。

403/429 共享平台退避；网络错误连续3次触发保护，期间不会把未请求的候选批量算失败。安全分类保留 timeout/dns/connect/tls/network/response_read 或HTTP状态，不保存原始链、URL或响应全文。无法确定归类时为network；线上出口问题仍需在部署机检查DNS/代理/TLS，不能假定Cookie过期。详情见 [Following Feed And Intake](./subscriptions.md)。

爬虫统一周期升级：旧 discovery_interval_seconds 作为 interval_seconds 的别名读取，旧 download_interval_seconds 被兼容接受但不再计时；不同时填写新旧发现间隔。checkpoint v1 在下一次执行／人工请求时转为v2，保留退避、计数和轮转，不清除候选或账号扫描边界。任务详情只显示一个“下次收集”。

`[pixiv].request_interval_ms` 默认3000毫秒，合法范围100–60000；旧配置缺失时也启用默认值，修改需重启。不设随机间隔；首个请求立即发送，此后上个请求完成（包括读取响应体或失败）后至少等待该间隔再发送下一个请求。单进程所有 Pixiv transport 共用一把限速锁，同时最多一个在途请求；扫描、资料、作品解析、头像与原图下载、不同管理员账号均共用，不能通过新建 HTTP 客户端绕过。其他平台和本地入库/预览不经过该限速器。多服务实例不共享内存限速，不能将其视为跨实例限流。

限速等待不持有数据库连接，网络请求仍有独立的60秒超时，等待时间不算进这个HTTP超时。等待会计入 Job 批次墙钟预算（默认30秒，配置上限600秒），在当前单项边界完成后检查并让出，不作为失败或增加重试次数。原批次数量仍为上限，实际每轮可能减少；未处理订阅和未下载媒体保留，后续周期继续。不因限速自动扩大批次时间预算或改变周期。

Worker执行期间每15秒独立续约当前 worker_id 的 running Job，覆盖限速等待与同步HTTP期间的心跳空档；执行返回或异常展开时停止续约。不会续约已完成、已取消或被新Worker接管的租约，不修改checkpoint/进度。60秒无心跳的失效回收规则保持。心跳证明执行线程仍被Worker持有，不是单项硬超时；真正挂住的处理函数不会因此被强制终止。403采用本轮提前结束策略，429沿用既有退避。

### HTTP 403 提前结束本轮

解析或下载返回403/429时，fetch_intake先按既有规则只增加当前链接/当前媒体的失败次数并保留错误，立即结束本批；同一链接后面的图片及其他链接不请求、不增加失败次数，保留给下次正常周期。Job本身正常写入checkpoint并重新调度，不标记整批失败、不立即重跑；任务摘要显示实际状态码及提前结束。其他4xx不自动套用此策略。

订阅扫描的发现、资料或头像出现403时，也在提交当前结果后停止当前平台扫描批次，延后至下一批；任何发现错误后都不再请求该订阅资料/头像。若发现成功但资料或头像失败，已发现内容仍正常提交。只停止发生错误的任务批次，不强制取消其他正在执行的任务，不自动永久暂停订阅。403不能仅凭状态码确认为限流，记录仍保留权限/登录态/出口排查提示。

解析下载任务默认间隔已改为30分钟，每轮仍最多10个不同来源链接（不是10张图片），时间预算或403可提前结束本轮。已有排队任务重启时将下次时间收敛至“原时间”和“当前时间+新间隔”的较早值，暂停状态保留；正在执行的任务在本批结束后使用新周期。部署自定义配置若仍明确填写3600，需改为1800后重启。画师发现扫描仍保持原小时批次及逐画师24小时间隔。

## 持久化内部事件

配置 events.delay_ms=3000、max_retries=3、terminal_retention_days=7、failed_retention_days=30；jobs.kinds.dispatch_events 默认每批32条、5秒协作预算。唯一 periodic-dispatch-events-0 Job 复用后台 Worker，事件持久保存独立触发时间与消费者尝试状态，不另建事件线程池。3秒延迟按事务中记录时刻计算，秒级 Job 截止时间向上取整；Worker繁忙可更晚执行。

记录失败回滚业务，消费者失败有限重试且不回滚已提交业务。暂停继续接收事件，恢复按到期时间处理；立即执行不绕过事件时间。无事件时60秒兜底，按保留期每批清理至多200条终态；积压会占磁盘，数据库写满会影响主操作。重启由 Job lease 恢复未结束事件，不清空队列；同一事件也可能重复产生外部副作用。当前注册 Telegram 生产 Hook，无匹配消费者的事件类型不写记录。完整配置、日志与故障边界见 [Internal Events](./events.md)。


## Telegram 渠道运维

检查渠道连接使用 `getWebhookInfo`，后台接收使用 `getUpdates`。这两个请求失败时，后端应用日志和容器标准错误输出包含 `telegram_api method=...`，网络失败还包含超时和连接分类；若 Telegram 返回错误，日志包含、HTTP 状态、Telegram 错误码和经过限制长度及凭据/URL 脱敏的描述；非 JSON 响应只记录状态和 `invalid_response`，不记录响应正文。日志不包含 Bot Token、请求 URL 或消息内容。

生产实例通过统一配置加载器设置并备份 PICFOLIO_CHANNEL_ENCRYPTION_KEY 或 [channel.encryption].key（至少16字符，校验时忽略首尾空白；环境变量优先），多实例共享同一密钥；保持 api.telegram.org 可达。升级会执行版本 24/25 的事件和渠道迁移并保留原事件，新增三张配置表。Token仅在网页填写，不回显。配置、Webhook接管、未知发送结果的显式恢复和保留策略见 [Telegram Channels](./channels.md)。只运行一个实际 Telegram 接收程序；租约不能排除外部软件同时使用 Bot。网页执行记录复用事件表，unknown 不自动重发。


Pixiv 与渠道共用 `common/credential_cipher.rs` 的 CredentialCipher，保持 SHA-256 原始密钥字节派生、AES-256-GCM、12字节随机nonce及 `v1:nonce_hex:ciphertext_hex` 格式。Pixiv仍绑定用户ID大端字节，Telegram仍绑定 `telegram:{channel_id}`；无需迁移或重填现有凭据。各自密钥保持独立，不会自动用另一业务的密钥替代。渠道未配置时开发环境沿用原默认密钥，生产无回退且拒绝该开发密钥；显式空/短密钥禁用渠道凭据，不静默切换密钥。配置展示只输出是否配置，不输出密钥。
