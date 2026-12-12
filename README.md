# 拾绘 Picfolio

拾绘是一个自托管的图片收藏与管理工具。你可以上传图片、用树形标签整理收藏，把同一作品的多个版本归为差分组，也可以将外部来源的图片暂存，审核后再导入图库。

React 和 TypeScript 构建网页界面，Rust 和 Actix Web 提供服务端，SQLite 保存目录、标签和任务状态。图片和缩略图保存在你配置的存储目录中。

## 从源码运行

准备 Node.js 20、npm 和支持 Rust 2024 edition 的稳定版 Rust 工具链。在项目根目录使用 Bash 执行以下命令。空数据库首次启动需要通过环境变量提供至少 16 个字符的管理员密码。

```bash
npm ci --prefix web
read -rs -p "初始管理员密码：" PICFOLIO_INITIAL_ADMIN_PASSWORD
echo
export PICFOLIO_INITIAL_ADMIN_PASSWORD
cargo run --locked --manifest-path server/Cargo.toml
```

保持服务端运行，在第二个终端从项目根目录启动前端。

```bash
npm --prefix web run dev
```

打开 [本地开发页面](http://127.0.0.1:5173)，使用 `admin` 和首次启动时设置的密码登录。前端会把 API 请求转发至本地 4510 端口。

## Docker

从项目根目录构建本地镜像。在 Linux 主机上执行以下命令，服务端二进制的 CPU 架构应与运行镜像的架构一致。

```bash
bash build_picfolio.sh
docker build -t picfolio:local .
```

首次启动前，在部署环境中设置管理员密码和加密密钥。用下面的命令将服务绑定到本机的 4510 端口，并使用命名卷保存图库。

```bash
docker run -d --name picfolio \
  -p 127.0.0.1:4510:4510 \
  -v picfolio-data:/data \
  -e PICFOLIO_INITIAL_ADMIN_PASSWORD \
  -e PICFOLIO_PIXIV_ENCRYPTION_KEY \
  -e PICFOLIO_CHANNEL_ENCRYPTION_KEY \
  picfolio:local
```

生产部署需配置稳定的 `PICFOLIO_PIXIV_ENCRYPTION_KEY` 并持久挂载 `/data`。启用 Telegram 渠道时还需设置独立的 `PICFOLIO_CHANNEL_ENCRYPTION_KEY`。Docker Hub 的镜像路径为 `<命名空间>/picfolio`。配置和部署步骤见[服务端运维文档](docs/server/operations.md)。

## 文档

- [项目结构、图片、标签与差分组](docs/common/README.md)
- [前端开发](docs/web/README.md)
- [服务端开发与 API](docs/server/README.md)
- [HTTP 请求示例](activity-api/)

拾绘采用 [MIT 许可证](LICENSE)。
