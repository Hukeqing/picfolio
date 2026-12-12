# Web Architecture

## 1. Runtime

入口链路为：

```text
main.tsx -> App.tsx -> route selection -> page component -> sections/components
```

- `main.tsx` 挂载 React 根节点。
- `App.tsx` 负责路由、会话检查、登录态和全局 Context。
- 页面负责组合业务区块，不直接承担所有细节状态。
- 通用组件只处理展示和用户输入，通过 props 回传变化。

## 2. Route Map

| Path | 页面 | 说明 |
| --- | --- | --- |
| `/login` | Login | 登录 |
| `/`, `/pictures` | Home | 图片列表 |
| `/pictures/:id` | Home detail | 列表上的详情覆盖层 |
| `/tags`、`/tags/{parentId}` | Home tags | 顶层标签或指定父标签的子标签 |
| `/settings` | Home settings | 设置任务 |
| `/intakes` | Home subscription section | 待确认内容、当前支持的 Pixiv 画师订阅和历史；复用主导航和页面框架 |
| `/me` | Home user | 用户信息 |
| `/components` | Components showcase | 组件调试页 |

详情路由应保留列表的筛选、布局和滚动上下文；关闭详情优先通过历史回退完成。订阅导入结果的图片链接通过站内导航打开对应 Item ID，并保留修饰键点击/新标签页的原生行为。直接访问或刷新 `/pictures/:id` 时，详情请求必须等待登录态就绪后发起，不能提前标记为已加载；目标无需存在于当前列表或首屏分页中。

## 3. Home Boundaries

`pages/home` 采用“组合层 + 领域 hook + 展示 section”结构：

- `index.tsx`：页面装配、路由参数和 section 组合。
- `types.ts`：图片、筛选、Tag、差分组等领域类型。
- `utils.ts`：不依赖 React 的纯函数、格式化和布局辅助逻辑。
- `hooks/`：异步请求、状态机和跨 section 的业务状态。
- `sections/`：页面区块、卡片、对话框和详情展示。
- `style.css`：Home 页面级样式。

当前 `usePicturesSection.ts` 是业务组合层，不应继续吸收新的独立领域逻辑。新增逻辑应先判断是否属于 selection、layout、filters、Tag、upload 或 image state，再放入对应 hook。

## 4. State Ownership

平台凭据由 `hooks/useCredentialManager.ts` 管理分页、输入、mutation、版本冲突和过期响应；`sections/CredentialsDialog.tsx` 只组合列表与新增/编辑/删除弹窗。Home 仅持有入口开关，SettingsSection 通过回调打开，不直接请求凭据或推导默认项业务规则。

```text
页面级状态       Home/index 或领域 hook
列表选择状态     usePicturesSelection
布局和分页状态   usePicturesLayout / usePicturesSection
筛选状态         usePicturesFilters
Tag 弹窗状态     useItemTagDialog / useTagWorkspace
图片加载状态     usePictureImageState
通用弹窗状态     对应 section 或 dialog hook
```

状态应只有一个写入源。展示组件不得通过隐式全局变量修改页面状态，也不得自行发起与自身职责无关的请求。

## 5. Component Contract

- 公共组件保持受控接口：`value`、`open` 等状态由调用方持有。
- 组件事件使用明确的 `onXxx` 回调，不通过 DOM 查询反向控制兄弟组件。
- `Radio` 是少量、互斥且立即生效选项的受控分段组件；调用方负责其 `value`，组件负责点击与键盘方向键切换。新增基础控件必须同时补充 `/components` 展示示例和 `design-system.md` 规范。
- Portal、右键菜单和 Dialog 必须处理 Escape、外部点击、滚动和视口边界。右键菜单由 `ContextMenuProvider` 统一管理，基础项支持顶部快捷操作区、仅展示的 `shortcut` 槽位和递归 `children` 子菜单。
- 样式优先复用现有 token 和组件 CSS，避免在业务 section 复制公共控件。
- 设置页任务区域按内容自然展开，由页面主内容区负责滚动；不再要求任务列表独占固定高度的内部滚动行。错误、空态与任务分组分别渲染，不因额外提示改变分组布局。

## 6. Settings Task Boundaries

- `index.tsx` 负责两个类别的并行查询、任务操作、自动刷新与详情状态；类别仍共用同一份受控任务集合。
- `SettingsSection.tsx` 负责概览、入口卡片、后台/手动分组、手动任务进度列表和任务详情装配。
- `BackgroundTaskList.tsx` 是受控展示组件：消费任务与操作回调，不自行发请求、建立计时器或修改调度。每个缩略图分片仍对应一张卡片，不合并不同 Job 的操作目标。
- `utils.ts` 的 `isBackgroundTask`、`getBackgroundTaskState`、`getBackgroundTaskSchedule` 提供类别兼容和状态展示；服务端返回的类别与操作校验仍是最终来源。
- 网格由 `.home__task-group--background` 的容器宽度决定，而不是窗口宽度；卡片样式限制在 `.home__background-task*`，不改变手动任务行或公共 Button 的密度。具体尺寸见 [Background Task Cards](./design-system.md#background-task-cards)。

## Single Page Header

非图片页面由 Home 渲染唯一主顶部栏，`PageHeaderActionsContext` 显式提供工具栏宿主，各 section 通过 `PageHeaderActions` Portal 将自己拥有的控件放入该栏；状态、请求和回调仍由原 section/hook 维护，不查询或点击兄弟 DOM。路由卸载时 Portal 自动移除旧操作。标签统计/搜索/新增、收集主要操作、设置统计/版本/刷新、回收站数量/刷新统一在此展示；页面正文不再放第二个页面标题 hero。正文中的层级路径、历史筛选、任务分组和操作卡片保留，图片列表继续沿用既有工具栏。

Home 的菜单权限重定向必须等待 currentUser 成功加载后执行；会话检查期间的空菜单不代表无权访问，不能将 `/intakes`、`/tags`、`/settings` 等直接地址提前替换为图片列表。合法地址刷新保留路径及query，已登录但无菜单权限仍按真实菜单回退，未登录沿用登录页处理。

## 关注动态收集（0022）

全局 crawler、每份凭据的同步状态、版本/租约保护、平台退避、有限分页和升级边界统一见 [Following Feed And Intake](../server/subscriptions.md)。Web入口为“收集”，待确认/历史在左侧导航中切换；设置“平台凭据 → 动态收集”复用 useCredentialSync 和 CredentialSyncDialog，周期任务唯一“内容收集”卡片。旧订阅CRUD、头像、选择器和响应subscriptions已删除；已有候选、审核、Tag和同步入库保留。

收集视图和渠道的配置/执行记录入口由 Home 根据 URL 查询参数持有，侧栏与 section 共用状态；渠道配置内按渠道、频道、订阅展开，子层按父级查询并独立分页。父级菜单仍以服务端返回的权限菜单为准。
