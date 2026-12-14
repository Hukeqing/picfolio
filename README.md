# 拾绘 Picfolio

拾绘是一个自托管的图片收藏与管理工具。你可以上传图片、用树形标签整理收藏，把同一作品的多个版本归为差分组，也可以将外部来源的图片暂存，审核后再导入图库。

React 和 TypeScript 构建网页界面，Rust 和 Actix Web 提供服务端，SQLite 保存目录、标签和任务状态。图片和缩略图保存在你配置的存储目录中。

## Docker 快速启动

直接使用 [998244353/picfolio](https://hub.docker.com/r/998244353/picfolio) 提供的 Linux x86-64 镜像，无需下载源码或自行构建。默认使用 `latest`，如需固定版本，可将它替换为已发布的版本号。

### 一键启动与更新

在安装了 Bash、OpenSSL 和 Docker Compose v2（支持 `--wait`）的主机上，下载脚本并运行。已有源码可直接执行 `bash start_picfolio.sh`。

```bash
curl -fsSL https://raw.githubusercontent.com/Hukeqing/picfolio/main/start_picfolio.sh -o start_picfolio.sh && bash start_picfolio.sh
```

打开 [Picfolio](http://127.0.0.1:4510)，使用 `admin` 登录。运行以下命令查看初始密码，登录后请修改密码。

```bash
grep '^PICFOLIO_INITIAL_ADMIN_PASSWORD=' "$HOME/.picfolio/.env"
```

脚本仅监听本机端口。图库保存在 `~/.picfolio/data`，初始密码和两把加密密钥保存在 `~/.picfolio/.env`。更新前请[停机备份](docs/server/operations.md#脚本部署)整个 `~/.picfolio`，再用同一系统用户重新运行脚本。已有其他部署请沿用原挂载和密钥，脚本不会接管同名容器。

### 手动启动

先通过部署环境导出[所需变量](docs/server/operations.md#docker-与群晖项目)，将密钥单独备份。以下命令使用名为 `picfolio-data` 的卷创建新图库，仅向本机开放端口。

```bash
docker run --pull=always -d --name picfolio \
  -p 127.0.0.1:4510:4510 \
  -v picfolio-data:/data \
  -e PICFOLIO_INITIAL_ADMIN_PASSWORD \
  -e PICFOLIO_PIXIV_ENCRYPTION_KEY \
  -e PICFOLIO_CHANNEL_ENCRYPTION_KEY \
  998244353/picfolio:latest
docker logs --tail 50 picfolio
```

启动后打开 [Picfolio](http://127.0.0.1:4510)，使用 `admin` 登录。容器已包含前端，无需启动 Vite。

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

## 文档

- [项目结构、图片、标签与差分组](docs/common/README.md)
- [前端开发](docs/web/README.md)
- [服务端开发与 API](docs/server/README.md)
- [HTTP 请求示例](activity-api/)

拾绘采用 [MIT 许可证](LICENSE)。
