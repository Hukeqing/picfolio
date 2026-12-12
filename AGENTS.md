# 拾绘 Picfolio Agent Guide

本文件是当前项目的 Codex/Agent 统一入口。修改代码前先阅读与任务相关的专题文档；实现行为以当前源码、服务端路由和 `activity-api/` 为准。

## 文档入口

前后端详细文档位于以下目录：

- [Common Project Knowledge](docs/common/README.md)：项目结构、实体、差分组、Tag 和前后端共享约定。
- [Session Decisions](docs/common/session-decisions.md)：本轮会话确定的方案、已废弃方向和未实现边界。

- [Web Frontend Documentation](docs/web/README.md)：React 前端的 SPEC、架构、交互、状态和开发规范。

- [README](docs/server/README.md)：服务端文档索引和总体说明。
- [Architecture](docs/server/architecture.md)：模块职责、请求链路、权限和核心业务规则。
- [API Reference](docs/server/api.md)：当前已注册的 API、权限、请求和响应。
- [角色权限表](docs/server/permissions.md)：逐接口列出角色权限、部分可用的条件和页面入口。
- [Data Model](docs/server/data-model.md)：SQLite 表、索引、迁移和差分组模型。
- [Subscriptions And Intake](docs/server/subscriptions.md)：订阅到候选再到入库的完整链路、调度与字段映射。
- [Operations](docs/server/operations.md)：配置、启动、存储、日志和运行行为。
- [Development](docs/server/development.md)：开发规范、验证命令和回归检查项。

修改代码前先阅读与任务相关的文档；如果行为发生变化，同步更新对应文档。

## 项目边界

- 服务端是权限和数据一致性的最终来源。
- 前端不复制服务端业务规则，不自行展开差分组成员。
- 接口或实体变化必须同时检查 `activity-api/`、相关源码和对应文档。
- 未经用户明确同意，不安装依赖、下载浏览器或修改 lockfile。

## 共享 Tag 约定

图片 Tag 状态统一使用批量接口，即使只有一张图片也传单元素数组：

```http
POST /api/item/tags/batch/list
Content-Type: application/json

{"item_ids":[41]}
```

保存时提交目标图片的最终 Tag 集合：

```http
PUT /api/item/tags/batch
Content-Type: application/json

{"item_ids":[41,42],"final_tag_ids":[7,8]}
```

- 前端列表页单选和多选都使用上述批量查询、批量同步接口。
- `final_tag_ids` 表示修改后目标图片共同拥有的 Tag。
- 后端负责差分组成员同步，前端不手动遍历成员。USER 只能移除自己创建的图片 Tag 绑定；任一目标或同组绑定越权，整批返回 403 并回滚。
- 批量入口只根据用户 `allowed_actions` 中的 `batch_add_tag` 控制展示；最终权限由服务端校验。
- 不重新引入已废弃的单图片 Tag 绑定/解绑接口。

## Web 关键逻辑

- `App.tsx` 负责会话、路由和页面入口；Home 页面负责图片列表、详情、标签、设置和用户区块装配。
- `pages/home/hooks/` 承担领域状态：选择、布局、筛选、Tag、上传和图片加载。
- `pages/home/sections/` 负责展示区块和弹窗；展示组件不直接发起无关请求。
- 基础交互控件放在 `web/src/component/`，并在 `/components` 展示页提供可交互示例。两个或少量、会立即生效的互斥选项使用 `Radio`；不要在业务 section 复制分段切换样式。
- `Button` 与 `Radio` 统一使用胶囊圆角和紧凑密度（38px 高、Button 横向内边距 12px）；输入和选择字段继续使用字段控件圆角，具体规范见 `docs/web/design-system.md`。
- 图片列表工具栏的排序和展示方式必须相邻放在同一 Radio 控件组中，尺寸滑块置于其后；导航入口只保留可访问的三横线图标，默认无文字、边框和背景。
- 右键菜单统一由 `ContextMenuProvider` 提供：高频操作使用顶部 `presentation: 'quick'` 区，常规行保留图标、文字和仅展示的 `shortcut` 槽位；需要分层时使用递归 `children`，不要在业务区块自行拼装浮层。
- 列表普通点击支持单选、Ctrl/Cmd 多选和 Shift 范围选择。
- 右键未选中图片时切换为该图片单选；右键已选中集合中的图片时保留整个集合。
- 选中集合中存在差分组成员时，不允许创建差分组；仅存在一个合法差分组目标时才允许移入；选择至少两个差分组首图可合并全部成员及所选普通图片，共同首图只能来自所选组的现有首图，由服务端原子展开并合并。
- 创建差分组时冻结右键目标与弹窗提交集合；默认首图为选中 ID 最小者，分页或刷新不得缩减提交集合。异常日志通过 `diff_group_create` / `trace_id` 关联前后端。
- 详情的同组图片固定放在主预览右侧的纵向列表；主预览保留单图缩放/拖动，不重新引入多图对比或轮播模式。
- `/intakes` 的产品名称统一为“收集”，复用顶级导航，内含待确认和历史。审核弹窗以图片为主体，摘要、选择/分组选项和全宽标签字段保持紧凑。
- 设置页任务按服务端派生的 `category` 分为后台周期任务与一次性手动记录，分别查询但共用 `jobs` 表。周期任务展示状态/下次执行，不展示总体进度，也不允许取消或删除；排队/退避时保留立即执行，失败可重试。手动任务保留进度与生命周期操作。
- 后台周期任务采用以节省高度为目标的紧凑卡片网格，名称/状态同排、时间标签/值同行，不常驻展示任务说明、装饰分隔线或大块留白。说明通过名称悬停提示查看，异常摘要最多两行，完整信息进入详情；手动任务仍为列表。按内容区域宽度切换四列、两列、单列，不以固定卡片高度压缩错误内容或按钮可点击区域。
- 单选筛选下拉选中后自动关闭；Tag 多选下拉保持打开，选择变化后清空搜索词。
- Escape 关闭当前下拉或弹窗，不能重复触发外层关闭；输入框聚焦时仍必须生效。
- 水平布局首屏不足以产生滚动时必须自动补页，直到产生可滚动内容或没有更多数据。

## 服务端范围

服务端代码位于当前目录，使用 Rust、Actix Web 和 SQLite，主要负责：

- 用户会话、角色权限和用户管理。
- 媒体文件入库、查询、预览、下载和快照。
- 差分图片分组及其生命周期管理。
- Tag 本身的管理。
- 图片与 Tag 关系的批量查询和批量最终列表同步。
- Eagle 导入和异步任务。
- 管理员手动保存 Pixiv Cookie；外部媒体导入继续使用 Intake 队列，不使用浏览器扩展配对或右键导入。

## 订阅与异步导入

- Pixiv 凭据由管理员手动复制 `PHPSESSID`，按用户加密持久化；不使用账号密码登录、插件、无头浏览器，不回显或记录 Cookie。
- 外部凭据统一存入 `external_credentials`；一条凭据是平台代码解释的加密 KV 集合，不是单个 Cookie，也没有用户可选的凭据类型。平台说明由 `/api/credentials/providers` 提供，前端只展示说明和字段编辑。Pixiv 将集合组合为 Cookie 请求头，只发主站、不发媒体域；旧 PHPSESSID 自动作为单字段集合读取。迁移 0020/0021 保留旧密文、密钥和记录身份，不双写平台专属表。
- 设置页“平台凭据”通过通用接口管理凭据；请求和版本冲突放在 useCredentialManager，CredentialsDialog 仅负责展示。编辑只回填 field_names，不回填值；更新部分字段时保留其余值，remove_fields 才表示删除。保存或关闭即清空内存输入，不写浏览器持久存储。同用户同平台仍可有多个集合并选择默认，删除默认不自动切换账号。
- 不保留画师订阅表或逐画师扫描；关注关系由平台管理。`external_credentials` 保存 sync_enabled、sync_config_json、sync_state_json、next_sync_at 和 version；升级默认关闭动态同步。
- 全系统只有一个 `periodic-crawler-0` / `crawler` Job，串行执行动态发现与解析下载；不能为每个凭据、平台、作品或阶段建 Job。默认每小时一轮，先发现最多10份到期凭据、每份2页，再立即解析／下载最多10条不同来源链接；只有一个 interval_seconds，整轮完成后计算下次时间，积压不立即续跑。参数在该 Job 的 `execution_config`；人工确认和已批准入库重试仍同步执行。
- 动态收集的最后扫描作品 ID 只读，不提供 ID／页码编辑；通过“重新建立基线”清空扫描状态后按首次回溯数量重新初始化（0仅建立当前起点，N回溯最近N个作品），候选和图片保留并去重。增量遇到该 ID 即停止，完整扫描后保存本轮首页首个 ID。
- 账号身份必须通过上游验证，不从 Cookie 猜测；更新秘密标记重新验证，同账号保留边界，账号变化需明确重设。新候选绑定发现凭据与账号身份，不静默换账号。页号不是稳定游标，有限重叠与头部重扫不能保证上游重排后的绝对完整历史；超窗口／历史不足明确提示缺口。
- 一条来源链接对应一行通用 `intakes`，媒体、选择和结果保存在 `media_json`，审核标签/分组选项在 `import_options_json`；不增加 Pixiv 专属候选表或字段。
- 完整暂存到 `cache/intake-staging` 后人工审核；允许部分导入，选中至少两张时默认建差分组，首图取选中最小页码。Item、来源链接、Tag、分组与 Intake 结果必须原子提交。新 Item 名称取爬虫标题，正式文件按服务端本地入库日期和当日序号命名，与普通上传共用序号；hash 复用保留原名称及路径。
- 按状态和重试时间领取失败记录，不以已完成最大 ID 跳过失败项。清理导入历史仅隐藏去重行，不删除 Item；待审文件不能按普通缓存清理。
- 当前只开放 Pixiv 关注插画／漫画；新增平台需实际注册认证、账号身份、动态发现、内容解析和安全下载能力。FakeConnector 不表示真实平台可用。0022 删除旧订阅表和旧扫描／下载周期 Job，但保留候选、Item、文件、凭据和明确可恢复的暂停／退避状态。
- 目标环境 CPU/内存额度低。当前已接受现有资源开销；批次时间预算不是单项强制超时，也没有全局图像内存预算，不声称已实现流式下载或低内存解码。

## 关键约束

- API 路由以 `server/src/main.rs` 及其注册的子路由为准；新增、删除或修改接口功能、权限或对应页面入口时，必须在同一改动更新 [角色权限表](docs/server/permissions.md)。路由变更同时更新 `docs/server/api.md` 和 `activity-api` 示例。
- handler 负责请求解析、权限校验和响应转换；service 负责业务规则、事务和数据库访问。
- 多 item、差分组同步和批量 Tag 修改必须保持事务一致性。
- 图片与 Tag 关系只使用：
  - `POST /api/item/tags/batch/list`
  - `PUT /api/item/tags/batch`
- 不要重新引入单图片 Tag 绑定或解绑接口。
- Tag 本身的创建、修改名称、修改父级、软删除接口属于 `/api/tag/*`，不要与图片 Tag 关系接口混淆。
- 修改权限时同步更新 `AllowedAction`、登录响应、`/api/user/check` 和服务端文档。
- 修改数据库结构时同步更新建表 SQL、迁移、索引和 `docs/server/data-model.md`。
- 已发布迁移不可改写，只能增加下一编号；0013 明确废弃旧单媒体 Intake 数据，但保留 Item、文件、Job 和凭据，不把这一决定扩展到其他业务数据。
- Item 默认软删除，hash 保持全局唯一；审核入库命中回收站 hash 时返回冲突，不能未经确认恢复。永久删除必须在事务中清理 Tag 和 `media_json` 内的 Item 引用。
- 保留 `/api` 专用 404 兜底，未知 API 不得落入前端静态资源 fallback。
- 不要把密码、Cookie、生产路径或真实媒体数据写入文档和示例。

## 验证命令

在 `server` 目录执行：

```bash
cargo fmt --check
cargo check
cargo test
```

前端变更执行 `npm -C web run test:unit`、`npm -C web run typecheck`、`npm -C web run build`；提交前执行 `git diff --check`。不安装依赖或改 lockfile 来绕过环境问题。

已停用浏览器扩展的构建和 Release 附件流程。提交/推送不等于发布；除非用户要求，不创建 tag，也不在提交中加入 `/release ...` 发布命令。

跨端任务必须明确区分服务端、前端和共享文档改动；只修改任务所需范围。

- 各 Job 执行配置独立保存在 `jobs.execution_config`，下一次领取生效；全局 Worker 数量仍由启动配置控制。缺失缩略图只允许一个周期任务，按 ID 顺序扫描，不使用分片取模。
