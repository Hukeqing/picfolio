---
name: Chinese Text to Image Semantic Search
status: draft
completeness: complete
completed: false
created: 2026-10-18
updated: 2026-10-18
---

# 中文描述检索图片：服务端方案

本方案用于评审，尚未实现。前端交互和状态方案见 [Web 方案](./2026-10-18-web-semantic-image-search.md)。当前行为始终以 `server/src/main.rs`、服务端代码和 `activity-api/` 为准。

## 1. 目标与范围

用户输入“紫色头发”“雨夜里的蓝色汽车”等中文描述，检索**图片视觉内容**，即使这些图片没有人工 Tag。结果按相关程度排序，可与现有 Tag（多选 OR）、创建日期和文件类型条件相交。`VISITOR` 及以上可查询；权限、回收站过滤和差分组折叠由服务端执行。

首版只索引正式入库、未永久删除的可解码图片；不搜索待审核 Intake、视频帧或未知文件。不自动创建/修改 Tag，不将外部 Pixiv Tag 当作视觉判断，不把文字搜索混入现有 `/api/item/list` 的时间排序语义。回收站图片的向量可暂留以便恢复，但永不出现在结果中；永久删除时清理向量。服务端停用该功能时，原有列表和导入仍照常工作。

### 为什么采用图文向量

同一个图文模型把图片和中文描述编码到相同空间，搜索时计算归一化向量的余弦相似度，因此不依赖预先打好的 Tag。候选为 Chinese-CLIP ViT-B/16（512 维；仓库公开了中英文说明和 ONNX 转换路径）。模型选择是**待实测的技术基线**，不是“紫色头发”识别准确率承诺。[Chinese-CLIP 项目](https://github.com/OFA-Sys/Chinese-CLIP)、[模型配置](https://huggingface.co/OFA-Sys/chinese-clip-vit-base-patch16/raw/main/config.json)、[部署说明](https://github.com/OFA-Sys/Chinese-CLIP/blob/master/deployment_En.md)。

CLIP 类模型在对象与颜色等属性绑定上可能出错：例如把紫色背景或衣服误认为紫色头发。首版明确展示“按视觉相似度排序”，通过本库样本验收；若细粒度测试不达标，再增加局部区域或视觉问答重排，不用把模型分数包装成确定的事实。[属性绑定研究](https://arxiv.org/abs/2507.07985)。

## 2. 部署与数据流

```text
正式 Item/原始文件/现有缩略图
  -> 固定 semantic_index Job 逐项领取
  -> 受限的图文编码进程，生成归一化图片向量
  -> SQLite semantic_image_embeddings

中文查询 -> /api/item/semantic-search -> 编码进程生成文本向量
         -> 服务端过滤、计算相似度、差分组折叠、分页
         -> 既有图片卡片/详情
```

- 编码进程使用明确配置的本地模型文件和 tokenizer；部署时人工提供经核对来源、版本、哈希及许可的模型包。服务启动和用户查询均不得自动下载模型。模型与推理依赖不放进 Web 包，不在本设计阶段安装依赖或改 lockfile。
- 首选单独进程/容器，由 Picfolio 通过仅内网可达的接口调用；请求只含待处理的图片字节或文本，不给编码进程 SQLite、Cookie 或整个存储目录的访问权。容器间调用需部署侧认证密钥、连接及请求超时；不得把原图、查询文本、向量或认证密钥写入普通日志。私有图片不发送到公共第三方模型 API。
- 低配 NAS 上模型应允许部署在受信任的另一台机器。ViT-B/16 有约 1.88 亿参数，仅 FP32 权重的理论下限约 752 MB，实际运行内存更高；能否与现有 2 个 Job Worker、缩略图解码共同运行必须实测。若机器承受不了，禁用此功能或迁移编码进程，不能声称每小时限批解决峰值内存。
- 一次只允许一个图片编码请求，限制编码进程线程/内存、输入字节和解码像素；Web 文本编码有独立短超时与小并发上限，避免索引占满查询资源。单项编码与现有 `max_batch_seconds` 一样不能靠批次边界强制中断，需进程级超时和资源限制。
- 编码输入优先使用现有可用的 snapshot/PSD cover；无派生图时只对受控大小的原图做缩放和编码。缩略图并非所有图片都有（例如小图），不得以“没有 snapshot”直接认定媒体不合格。GIF 仅索引首帧；AVIF/HEIC/PSD 在解码能力与资源测试通过后纳入。视频、未知格式首版不索引。索引使用的预处理版本纳入 `model_key`；不能在 HTTP 查询路径现场生成缩略图或解码原图。

## 3. 索引、迁移与一致性

新增下一编号迁移，当前已发布最高为 `0014`，预计为 `0015_semantic_image_embeddings.sql`；实际实施前重新核对编号。只新增表与索引，不改写 0001–0014、不改 `items`、`intakes` 和 `jobs` 的既有数据。

建议表 `semantic_image_embeddings`：

| 字段 | 约束与用途 |
| --- | --- |
| `item_id`, `model_key` | 复合主键；`item_id` 外键指向 `items(id)`，永久删除级联清理。 |
| `source_hash` | 编码时内容指纹；优先用 `items.hash`，历史空 hash 则从读取的文件计算。 |
| `status` | `pending`、`ready`、`retrying`、`failed`、`unsupported`；仅 `ready` 可查询。 |
| `vector` | 仅 `ready` 有值；小端 FP32、512 维、L2 归一化 BLOB；写入前检查长度、有限值和范数。 |
| `attempt_count`, `next_retry_at`, `error_code` | 有界退避与诊断；不存文件路径或敏感内容。 |
| `indexed_at`, `updated_at` | UTC Unix 秒，供覆盖率、诊断与重建使用。 |

索引至少包括 `(model_key, status, next_retry_at, item_id)`；`item_id` 外键与主键也应有相应访问路径。复合键允许新旧模型并存，不能拿不同模型/预处理版本的向量混算。新版本先在后台完整回填，验收后原子切换活动 `model_key`，旧版本清理另行执行。512 维 FP32 原始向量约 2 KiB/图；20,000 图约 39 MiB（不含 SQLite 页、索引与 WAL）。

一个固定 `semantic_index` 后台 Job，复用现有 JobService/Worker 的 lease、checkpoint、重试与 `category=background` 规则，不给每张图片建 Job。它先处理到期的 `pending/retrying` 行，再按 Item ID 游标查找尚无当前 `model_key` 行的图片；完整扫描后周期性重新巡检指纹、缺失文件与未覆盖项。新增 Item 在正式数据库事务提交后应尽快标记待索引并唤醒这个固定 Job；Eagle、普通上传、Intake 同步确认及重导路径都要覆盖，周期巡检负责兜底。Item 名称、Tag、差分组关系变化不重算视觉向量；文件内容或预处理版本变化需重算。

Job 领取单项后先短事务记录状态，再在事务外读取文件、调用编码进程，最后复核 Item 指纹及文件状态，并以 `item_id + model_key + source_hash` 条件写入，防止旧结果覆盖已更新 Item。历史空 hash 的文件需要重新计算指纹后才写入。模型不可用时保留待处理项并延迟重试，不拖垮其他 Job；单文件永久不支持则标记 `unsupported`，可恢复错误有界退避并提供管理员重试。使用按 kind 配置的批量大小和间隔控制平均资源占用，并额外设置推理并发/进程预算。后台卡片只显示状态、下次运行和索引覆盖率；长期 Job 不显示虚假的总体完成百分比，不允许取消或删除，但排队时可立即执行、失败时可重试。

软删除时不必删除向量，查询实时过滤 `deleted_at IS NULL`；恢复时校验 `source_hash`，可复用或重算。永久删除时索引与 Item 在同一事务清理；开发环境重置同步清空。索引构建不是 Item 入库事务的一部分：编码失败不会回滚已入库媒体，未索引图片暂时不出现在语义结果中，状态接口应让用户看到覆盖率。

## 4. 查询契约

新增 `POST /api/item/semantic-search`，权限 `VISITOR` 及以上。JSON 示例：

```json
{
  "query": "紫色头发",
  "page_size": 30,
  "cursor": null,
  "filters": {
    "tag_ids": [7, 8],
    "created_at_start": null,
    "created_at_end": null,
    "file_type": null
  }
}
```

`query` 去首尾空白、Unicode 正规化，限制 1–200 字符和编码器 token 上限；空串、非法筛选或过大请求返回 400。`tag_ids` 保持既有 OR 语义，且与日期/文件类型取交集。服务端为查询文本生成向量，不接受客户端向量或任意模型 ID。服务端只查询活动 `model_key` 的 `ready` 向量，连接 `items` 实时排除回收站与不允许的类型，并复用现有 Tag 过滤规则。

相似度为归一化向量点积，按分数降序、稳定 ID 升序排序。先以**每个实际匹配 Item**进行筛选和评分，再把属于同一活动差分组的成员折叠成一条结果，分数取组内最高值。返回命中成员 `matched_item_id`，卡片显示该成员的图，点击进入 `/pictures/{matched_item_id}`；组身份仅用于徽标和折叠。这样首图本身不匹配、成员匹配时仍能找到该图。分组/首图变化应在查询时读取实时关系，不需要重算向量。非差分组每图一条。

响应建议为 `{ items: [{ item: ItemListView, matched_item_id, score, group_cover_id }], next_cursor, indexed_count, eligible_count }`。`score` 是排序用相似度，不是“命中概率”；界面可不显示数值。`indexed_count/eligible_count` 是当前模型图片覆盖情况，避免“没有结果”与“尚未建索引”混淆。无准备好的模型返回明确的 503/功能未就绪错误，不回退成悄悄按 Tag 搜索；现有 `KError` 尚无 503 分支，实施时须增加并覆盖测试。游标绑定规范化查询、筛选、活动模型和最后一条排序键；模型切换后旧游标返回可识别的过期错误，前端从第一页重查。首版可接受索引更新期间跨页少量位移，客户端还应按 `matched_item_id` 去重；若产品要求严格快照分页，再加短期服务端结果快照，不能用现有 `page`/`OFFSET` 假装稳定相关度分页。

初期在 SQLite 按过滤条件流式读取向量，在 Rust 中计算精确相似度和组内最大值，避免立即引入向量扩展。必须在目标硬件以真实库规模测量；暂定 20,000 张图片为直扫性能验收档，不是内置硬上限。超过验收规模或延迟不达标时，第二阶段引入受控的 SQLite 向量索引或独立 ANN 索引，并保持 SQLite `items` 的权限、过滤和最终复排为权威，验证近邻召回不能因先取固定 top-k 再过滤而漏掉目标。SQLite 官方 vec1 提供精确与近似模式，可作为评估对象，首版不把扩展作为强制依赖。[SQLite vec1 文档](https://www.sqlite.org/vec1doc.html)。

## 5. 验收、发布与边界

1. 从本库构建匿名评测集：至少覆盖紫/蓝/黑发、紫色衣服或背景等难负例、多人不同发色、动漫/照片、差分组成员命中、无 Tag 图片；人工标注相关性。独立比较 Chinese-CLIP RN50 与 ViT-B/16 的 Recall@20、P@20、属性混淆和中文长句效果，确定是否启用基线。预设产品门槛应由本库数据定标；若“紫色头发”的细粒度准确率不达标，增加候选重排或局部视觉模型后再上线。
2. 在目标 NAS 与可选独立推理主机测索引每图耗时、文本查询 p95、20,000 图直扫 p95、服务峰值 RSS/CPU、与现有缩略图/Intake Job 并行时的影响。作为初始目标：首屏 p95 ≤ 2 秒、编码进程不触发 OOM、现有 API 延迟无明显退化；数字必须以验收结果替代。
3. 服务端覆盖权限、参数、Tag OR + 日期交集、组员命中、软删/恢复/永久删除、模型切换、坏向量、失败重试、重启续跑和索引构建期间查询。前端覆盖输入、URL 返回、分页去重、未索引/模型不可用、详情回退。迁移在空库和从 0014 升级的副本上验证；原有 0013 数据废弃边界不扩展到 Item。
4. 分阶段上线：先只在开发库离线建索引和评测；再管理员可见灰度；达到质量与资源门槛后向 `VISITOR` 开放。模型与索引可独立关闭；回滚代码/功能开关不删媒体。若需删除旧索引，先完成备份和明确的清理步骤。

## 实施影响清单

- 服务端：新迁移、`db.rs` 注册、`SemanticSearchService`、模型客户端、固定 JobHandler/注册与后台类别、查询 handler 与 `main.rs` 路由、配置与状态接口。
- API/文档：`docs/server/api.md`、`data-model.md`、`architecture.md`、`operations.md`、`development.md` 和 `activity-api/item.http`；跨端语义变更检查 `docs/common/README.md`。
- Web：见独立 Web 方案，完成后同步 `docs/web/` 当前实现文档。
- 依赖和模型：实际实施前根据本评测选择、审核模型文件及运行依赖；未经用户明确同意不得安装、下载或修改 lockfile。
