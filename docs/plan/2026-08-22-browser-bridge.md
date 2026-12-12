---
name: Browser Bridge for External Content Intake
status: draft
completeness: complete
completed: false
created: 2026-08-22
updated: 2026-10-17
---

# Browser Bridge for External Content Intake

> 已停用，保留历史设计记录。Chrome / Firefox / Safari 扩展、设备配对、登录态同步、右键导入和扩展 Release 附件均不再属于当前系统；不要依据下文重新引入。现行方案为管理员手动保存 Pixiv Cookie，服务端通过轻量 HTTP Connector 和 Intake 队列采集，见 [Subscriptions And Intake](../server/subscriptions.md)。

## 1. 目标

为远程部署的 Picfolio 提供一个跨浏览器 WebExtension，作为用户本机浏览器与 Picfolio 服务端之间受控的桥接层。首发支持 Chrome、Firefox 和 macOS Safari；扩展使用共享 WebExtensions 核心，按浏览器构建和打包。它解决两类需求：

- 用户完成第三方平台官方登录后，将该平台爬虫所需的认证状态同步给 Picfolio。
- 用户右键网页图片或作品页面时，主动将来源信息或图片字节创建为 Picfolio Intake。

Browser Bridge 是通用基础设施。Pixiv 是首个 Provider；后续 X、Telegram Web 或其他平台复用配对、设备鉴权、状态同步和手动采集协议。

## 2. 非目标

- 不接收、保存或回显第三方平台账号密码。
- 不尝试绕过验证码、二次验证、passkey 或平台访问限制。
- 不读取用户日常浏览器中未明确授权平台的 Cookie、Local Storage、浏览历史或密码。
- 不提供“同步所有 Cookie”或“同步整个浏览器 Profile”的能力。
- 不允许扩展绕过 Intake 审核直接创建正式 Item。

## 3. 总体架构

```text
User browser
  Picfolio Browser Extension
    ├─ Popup: pairing, provider status, explicit sync
    ├─ background runtime: device auth, upload, context menu
    └─ Provider adapter: pixiv / x / future platform
              │ HTTPS with device token
              ▼
Remote Picfolio Browser Bridge API
  ├─ pairing and device management
  ├─ connection status and auth-state validation
  ├─ in-memory store first; encrypted database store later
  └─ manual Intake creation
              ▼
Platform Connector -> Staging -> Human review -> Import
```

扩展只作为本机采集代理；服务端仍是来源解析、文件安全检查、去重、暂存、审核和正式入库规则的唯一执行者。

## 4. 设备配对

1. 管理员在 Picfolio 创建一次性配对会话，得到二维码或短码；默认五分钟过期且仅能领取一次。
2. 用户在扩展中填写 Picfolio HTTPS 地址并扫码或输入短码；本机开发时仅允许 `localhost` 或 `127.0.0.1` 使用 HTTP。
3. 服务端验证短码后，签发仅用于 Browser Bridge 的可撤销设备令牌。
4. 扩展仅在本地保存 Picfolio 地址、设备 ID 和设备令牌；不得保存第三方平台密码或会话。
5. 管理员可以查看设备、撤销设备或撤销某个平台连接。撤销后服务端立即清除该设备对应的内存认证状态。

网页管理员的 `session-id` 与扩展设备令牌必须完全分离。设备令牌不具备用户管理、正式 Item 写入、Tag 修改或通用 API 权限。

## 5. Provider Adapter 与认证状态同步

每个平台由一个显式 Adapter 定义：

```text
provider id
allowed browser domains
allowed cookie/token fields
auth-state schema and version
verification request
account identity parser
```

同步流程：

1. 用户在第三方平台官方页面完成正常登录、验证码和二次验证。
2. 用户在扩展 Popup 中对指定 Provider 点击“同步”。
3. 扩展仅读取该 Adapter 白名单中的认证资料，并以版本化 schema 发送给服务端。
4. 服务端校验设备令牌、Provider schema 和允许域名后，将认证状态存入运行时内存，并立即调用 Provider 验证请求。
5. 验证成功后更新连接状态和可显示的账号标识；认证值永不返回到网页前端、日志、错误内容或 Job 参数。

一期不修改数据库：服务重启后认证状态和配对状态均失效，用户可在扩展中重新配对并同步。后续持久化时，只将 `auth_state` 使用部署侧主密钥加密后写入数据库。

建议的通用模型：

```text
BrowserConnection
  id
  device_id
  provider
  status                 connected / expired / needs_sync / disabled
  account_label
  auth_state             first in memory, later encrypted at rest
  auth_state_version
  last_synced_at
  last_verified_at
  expires_at
  last_error             sanitized only
```

Pixiv Adapter 的认证资料只用于构造服务端 `PixivHttpTransport`；Connector 不负责读取浏览器 Cookie，也不保存认证状态。

## 6. 手动采集与右键菜单

扩展注册以下显式用户动作：

- `发送此 Pixiv 作品到 Picfolio`
- `发送此图片到 Picfolio`
- `查看最近发送状态`

右键动作只收集最小元数据：

```text
provider (if recognized)
page_url
image_url
page_title (optional)
page_index (optional)
captured_at
```

分为两种采集模式：

| 模式 | 适用范围 | 扩展提交 | 服务端处理 |
| --- | --- | --- | --- |
| `connector` | 受支持平台作品页，例如 Pixiv | 作品 URL、图片索引、来源元数据 | 使用已同步认证状态抓取原图、元数据和平台 Tag 到 staging |
| `upload` | 任意用户明确右键的网页图片 | 来源元数据和实际图片字节 | 直接写入 staging，进行大小、MIME、hash 和安全校验 |

`connector` 模式优先用于 Pixiv，以保留原图、作品信息和原始 Tag。`upload` 模式不允许服务端再信任性下载任意 URL；它只接收浏览器已取得的图片字节，因此可以处理内网地址、短期签名 URL 或只能由用户浏览器访问的资源。

无论模式如何，服务端都创建 Intake；不自动创建正式 Item。重复判断至少覆盖 Provider + 外部作品 ID、来源 URL、媒体 ID（可用时）和内容 hash。

## 7. 浏览器兼容与发布

共享核心使用标准 WebExtensions API，通过一个很薄的浏览器适配层处理命名、异步模型和构建差异：Chrome 使用 `chrome.*` 与 Manifest V3 service worker；Firefox 使用 `browser.*` Promise API，菜单 API 可兼容使用 `contextMenus` 别名；Safari 使用 Safari Web Extension 的 WebExtension 文件格式。

| 浏览器 | 一期支持范围 | 分发方式 | 特别约束 |
| --- | --- | --- | --- |
| Chrome 桌面版 | Pixiv 状态同步、作品/图片右键采集、设备配对 | Chrome Web Store 或受控 sideload | Manifest V3 service worker |
| Firefox 桌面版 | 与 Chrome 相同 | Firefox Add-ons 或受控 sideload | 使用 Firefox manifest 与 `browser.*` 兼容层 |
| Safari macOS | Pixiv 状态同步、作品/图片右键采集、设备配对 | 由 Xcode 打包为含 Safari Web Extension 的 macOS App，再经 App Store/企业分发 | 需要 Apple 的 app-extension 打包与 Safari 兼容测试；右键 Pixiv 图片只提交页面与图片 URL，由服务端受限 crawler 下载指定 `i.pximg.net` 媒体 |

Safari 的 Web Extension 采用与 Chrome、Firefox 相同的 JavaScript、HTML、CSS 和 WebExtension API，但必须作为 macOS App Extension 打包和分发。Safari iOS/iPadOS 不属于一期承诺范围：其扩展交互和右键入口需要单独进行真机兼容性验证后再列入支持矩阵。

每个浏览器发布物拥有独立 manifest 和测试矩阵，但必须共享同一协议版本、Provider Adapter 行为和请求 schema。不得因为某个浏览器 API 不支持而放宽认证资料白名单、设备令牌或审核边界。

## 8. WebExtension 权限原则

Chrome 的初始权限保持最小化：

```json
{
  "permissions": ["storage", "contextMenus", "activeTab"],
  "optional_permissions": ["cookies"],
  "optional_host_permissions": ["https://*.pixiv.net/*"]
}
```

- `contextMenus`：提供图片和作品页右键入口。
- `activeTab`：仅在用户点击扩展或右键菜单时临时访问当前页面。
- `cookies` 与 Provider host permission：用户首次启用该 Provider 的认证状态同步时才请求。
- 非 Pixiv 的通用图片上传按用户动作申请单站点的可选 host permission；不得预先申请 `<all_urls>`。
- `storage.session` 用于短期敏感状态；不得将第三方会话写入 `storage.sync`。

Firefox 与 Safari 使用等价的最小权限 manifest；由构建工具生成浏览器专用字段，不直接复用 Chrome manifest。Pixiv 会话同步在 Chrome、Firefox、Safari macOS 均需经过 `cookies` 与 Pixiv host permission 的能力验证。若某浏览器版本不支持所需的 Cookie API 或权限请求行为，则该版本隐藏“同步登录态”入口并明确提示，而不能退化为要求用户复制 Cookie。

扩展可保存多个独立的 Picfolio 服务端连接，每条连接保存各自的服务地址、设备 ID 与设备令牌；弹窗必须允许用户选择当前目标，新配对不得覆盖已有连接。右键采集与 Provider 同步只使用当前目标的令牌。扩展与 Picfolio 的网络通信必须只允许用户确认的 HTTPS Picfolio origin。仅为本机开发，扩展允许用户确认的 `http://localhost` 或 `http://127.0.0.1` origin；不得接受其他 HTTP 地址。Safari 包将两个 loopback origin 与 Pixiv host、Cookie 权限静态声明，因此本机配对不出现额外网站授权；其他 HTTPS Picfolio 地址声明为 optional host permission，并且只在用户明确填写该地址后请求。Chrome 和 Firefox 继续按需申请权限。服务端按已注册扩展 ID、设备令牌和请求来源进行校验；不得以通配 CORS 接受任意扩展或网页。

## 9. 服务端 API 草案

```text
POST   /api/browser-pairings
POST   /api/browser-pairings/claim
GET    /api/browser-devices
DELETE /api/browser-devices/{id}

GET    /api/browser-connections
PUT    /api/browser-connections/{provider}/sync
POST   /api/browser-connections/{provider}/verify
DELETE /api/browser-connections/{provider}

POST   /api/browser-intake
GET    /api/browser-intake/{request_id}
```

认证边界：创建配对、列出/撤销设备和查看连接状态需要 Picfolio 管理员；扩展同步和创建 Intake 使用仅限当前设备的 Bearer token。实际实现时需补充 API 请求/响应、权限和 `activity-api` 示例。

## 10. 安全与运维约束

- 服务端不得记录认证值、请求完整 Header、图片 URL 中的敏感 query 参数或上传内容。
- 认证状态验证和爬虫错误必须脱敏；401/403 只更新为 `expired` 或 `needs_sync`。
- 设备令牌可撤销、有过期时间，并按设备与 Provider 限流。
- 图片上传限制大小、Content-Type、实际文件签名、重定向和磁盘配额；写入临时文件后再原子进入 staging。
- 扩展的发布包不得包含远程加载代码；Provider Adapter 与权限清单须随版本审查。
- 连接与手动采集的审计日志只保存设备 ID、Provider、时间、结果和 Intake ID，不保存认证材料。

## 11. 实施顺序

1. 建立共享 WebExtensions 核心、Chrome/Firefox/Safari macOS 构建产物与浏览器兼容测试矩阵。
2. 扩展骨架、Popup、一次性配对与可撤销设备令牌。
3. 服务端内存设备/连接仓库，完成 Pixiv Adapter 的同步、验证与断开。
4. 扩展 Pixiv 作品页右键发送，服务端由 Pixiv Connector 写入 staging。
5. 通用图片右键上传，接入文件安全校验、Intake 去重与发送结果查询。
6. 完成 Intake 审核与正式入库后，再增加来源账号轮询。
7. 将内存连接与设备记录迁移至加密的持久化存储，支持重启恢复。

## 12. 验收标准

- 用户无需向 Picfolio 输入或粘贴 Pixiv 密码、Cookie。
- 已配对扩展可以同步 Pixiv 登录态，服务端能够验证并供 Connector 使用。
- 撤销设备或断开 Provider 连接后，服务端立即不能再使用对应认证状态。
- Pixiv 作品右键发送生成可审核 Intake，不直接创建正式 Item。
- 通用图片右键上传仅在用户明确操作和授予对应站点权限后发生。
- 未授权平台、未白名单字段、超期配对、无效设备令牌和过大/伪造文件均被拒绝。
- Chrome、Firefox 和 Safari macOS 的对应能力均通过独立浏览器兼容测试；Safari 发布包可安装为 Safari Web Extension。
