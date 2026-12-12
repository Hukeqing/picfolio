# Web Frontend Specification

本文档是 `web` 前端的唯一项目规范与实现说明，按 SPEC（Source of truth、明确边界、可验证约束）组织。源码和 `activity-api` 是行为事实来源；本文档负责说明架构边界、交互契约和变更规则。

## 1. Scope

`web` 是拾绘 Picfolio 的 React + TypeScript 单页前端，负责：

- 路由驱动的页面装配与登录态处理。
- 图片列表、筛选、分页、布局切换和媒体预览。
- 图片选择、右键菜单、差分组和详情交互。
- 图片 Tag 查询、批量最终状态同步和权限展示。
- 标签树、设置任务（含手动缩略图重刷和文件索引扫描）、多平台多凭据管理和用户个人信息页面。
- 统一请求错误处理、登录跳转和 toast 反馈。

服务端数据、权限最终判定和文件操作不属于前端职责。接口细节以 `activity-api/` 和 `docs/server/api.md` 为准。

## 2. Source Of Truth

发生冲突时按以下优先级判断：

1. 当前服务端路由、响应和权限实现。
2. `activity-api/` 中可执行的 HTTP 示例。
3. 当前前端类型和请求代码。
4. 本文档中的说明。

修改接口后必须同步检查 `activity-api`、`docs/server/api.md` 和本文档，不在前端复制服务端业务规则。

## 3. Stack And Commands

- React 18
- TypeScript
- Vite
- History API 轻量路由
- `pinyin-pro` 用于选择器搜索

```bash
npm -C web run dev
npm -C web run typecheck
npm -C web run build
git diff --check
```

不得在未经用户明确同意的情况下安装依赖、下载浏览器或修改 lockfile。

## 4. Directory Contract

```text
web/src/
  App.tsx                         会话检查、路由表、登录和页面入口
  component/                      可复用 UI 组件，每个组件目录包含 index.tsx/style.css
  utils/                          request、toast 等全局工具
  pages/home/
    index.tsx                     Home 页面编排和 section 装配
    types.ts                      Home 领域类型
    utils.ts                      Home 领域纯函数和常量
    style.css                     Home 页面样式
    hooks/
      usePicturesSection.ts       图片页业务组合层和详情操作
      usePicturesSelection.ts     单选、多选、Shift 范围和选中锚点
      usePicturesLayout.ts        瀑布流与水平行布局计算
      usePicturesFilters.ts       完整筛选草稿、校验和筛选应用
      useItemTagDialog.ts         单图/多图 Tag 弹窗查询与批量保存
      usePictureUpload.ts         图片上传
      usePictureImageState.ts     图片加载成功/失败状态
    sections/                     页面区块和弹窗 UI
```

组件职责必须单向：页面组合组件，组件消费 props，业务请求和跨组件状态放在 hook。不要把新的请求、数据库规则或跨页面副作用写入展示组件。

## 5. Routing And Page Lifecycle

当前路由由 `App.tsx` 的 History API 路由表维护：

- `/`、`/pictures`、`/pictures/:id` -> `HomePage`
- `/tags` -> `HomePage`
- `/settings` -> `HomePage`
- `/intakes` -> `HomePage` 的订阅 section（管理员的待确认内容、订阅与历史列表；当前仅支持 Pixiv 画师订阅）
- `/me` -> `HomePage`
- `/components`、`/components/:section` -> 组件展示页
- `/login` -> 登录页

`/pictures/:id` 不应卸载底层列表；详情覆盖层在列表内容上方展示，关闭详情优先使用历史回退，以保留列表滚动和筛选上下文。

## 6. Request Contract

所有请求必须通过 `web/src/utils/request.ts`：

- 非 2xx 统一视为失败。
- `401` 通过 `onUnauthorized` 跳转登录。
- 失败文本通过 `onError` 进入页面错误状态或 toast。
- 成功响应按调用方声明的类型解析。
- 前端不直接拼装重复的 fetch 错误处理。

### Tag API

标签定义接口由服务端负责，前端按权限使用。查询接口为：

```http
GET /api/tag/list
```

标签定义的新增、改名、父级调整和软删除接口见 [Server API Reference](../server/api.md)。前端不得绕过 `request.ts`，也不得在组件内复制权限规则。

图片 Tag 状态统一使用批量接口，即使只有一张图片：

```http
POST /api/item/tags/batch/list
Content-Type: application/json

{"item_ids":[41]}
```

```http
PUT /api/item/tags/batch
Content-Type: application/json

{"item_ids":[41],"final_tag_ids":[7,8]}
```

多图弹窗展示目标图片共有的 Tag，保存提交最终 Tag 集合；添加和移除由一次同步完成。列表页批量 Tag 的前端入口只检查当前用户 `allowed_actions` 是否包含 `batch_add_tag`，不逐张复制权限判断。

详情页仍可读取 `GET /api/item/{id}/tags` 展示已有绑定；列表页 Tag 弹窗保存不得回退到单图绑定接口。

## 7. Pictures Interaction Spec

### Selection

- 普通点击选中单张；再次点击当前单项可取消。
- Ctrl/Cmd 进行集合切换。
- Shift 根据选中锚点选择连续范围。
- 右键未选中图片时切换为该图片单选。
- 右键已在选中集合中的图片时保留整个集合。
- 多选后右键其中一张，批量 Tag 目标仍为完整选中集合。

### Layout

- `masonry` 使用目标图片宽度和最短列分配。
- `rows` 使用目标行高按宽高比铺排。
- 容器内容不足一屏时自动追加下一页。
- 自动补页签名必须包含展示模式和行布局结果，避免水平模式不触发追加。

### Diff Group

- 普通图片多选才允许创建差分组。
- 一个差分组首图加普通图片时显示移入差分组。
- 选中已有差分组成员时不得再次创建差分组。
- 多个差分组或多个首图不允许创建或移入。
- 列表通常展示普通图片和差分组首图，详情展示 `diff_items`。
- 列表右键的“移入回收站”只在服务端返回 `delete` 权限时展示；差分组图片显示为禁用状态，防止从列表直接删除分组成员。

## 8. Detail And Dialog Contract

详情 UI 已拆分为预览、标题、元数据、差分组、Tag、来源和确认弹窗。详情业务操作仍由 `usePicturesSection.ts` 组合：名称保存、来源保存、删除、差分组操作和刷新详情。

所有异步按钮必须提供 loading/disabled 状态；关闭弹窗必须尊重正在进行的保存或删除操作。成功操作使用 toast，失败操作在当前上下文显示错误，不吞掉服务端错误。

## 9. Component Rules

- 可复用组件使用受控模式：`value + onChange`。
- 基础控件的颜色、圆角、焦点反馈和动效遵循 [Visual Language](./design-system.md)；统一从 `control-tokens.css` 获取令牌。
- 单选 `SelectField` 选中后关闭下拉面板，多选保持面板用于连续选择。
- Portal 组件必须处理 Escape、外部点击、滚动和视口边界。
- 右键菜单只挂载在业务区域，不全局拦截浏览器原生菜单；通过 `ContextMenuProvider` 提供顶部快捷操作区、`shortcut` 展示槽位和递归 `children` 子菜单，业务区块只声明动作数据。
- 标签点击链接必须确保无协议 URL 被转换为可访问的外部 URL。
- 样式优先使用现有设计令牌和组件样式，不在业务组件复制通用控件样式。

## 10. Change Procedure

每次前端变更按以下流程执行：

1. 先定位所属边界：数据、选择、布局、Tag、详情、弹窗或展示组件。
2. 只修改该边界及其必要接口，避免把逻辑重新集中回 `PicturesSection.tsx`。
3. 对交互变更明确列出用户可测试路径。
4. 运行 `npm -C web run typecheck`、`npm -C web run build` 和 `git diff --check`。
5. 若接口、权限或实体语义变化，同步 `activity-api` 和 `docs/server` 文档。
6. 不提交生成目录、临时浏览器缓存或未经授权的依赖变更。

## 11. Known Limits

- 当前构建可能提示 bundle 超过 500 kB，这是性能优化提示，不是构建失败。
- Home 页面仍由 `usePicturesSection.ts` 作为业务组合层；后续只应继续按明确领域边界抽离，不进行无目标的机械拆文件。
- 组件和 hook 的行为测试仍以人工回归为主，新增复杂交互时应优先补充可重复的测试入口。

## 关注动态收集（0022）

全局 crawler、每份凭据的同步状态、版本/租约保护、平台退避、有限分页和升级边界统一见 [Following Feed And Intake](../server/subscriptions.md)。Web入口为“收集”，只含待确认/历史；设置“平台凭据 → 动态收集”复用 useCredentialSync 和 CredentialSyncDialog，周期任务唯一“内容收集”卡片。旧订阅CRUD、头像、选择器和响应subscriptions已删除；已有候选、审核、Tag和同步入库保留。
