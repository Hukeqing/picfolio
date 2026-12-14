#!/usr/bin/env bash
set -euo pipefail
umask 077

fail() {
  echo "Picfolio: $*" >&2
  exit 1
}

docker compose version >/dev/null || fail "请安装 Docker 和 Compose v2。"
root="$HOME/.picfolio"
project=picfolio-quickstart
existing=$(docker ps -aq --filter 'name=^/picfolio$')
if [[ -n "$existing" ]]; then
  owner=$(docker inspect --format '{{ index .Config.Labels "io.picfolio.quickstart" }}' "$existing")
  [[ "$owner" == "$root" ]] || fail "已有其他 picfolio 容器，请按原部署方式升级。"
fi

keys=(PICFOLIO_INITIAL_ADMIN_PASSWORD PICFOLIO_PIXIV_ENCRYPTION_KEY PICFOLIO_CHANNEL_ENCRYPTION_KEY)
if [[ ! -e "$root" && -z "$existing" ]]; then
  command -v openssl >/dev/null || fail "首次启动需要 OpenSSL。"
  mkdir "$root"
  for key in "${keys[@]}"; do
    value=$(openssl rand -hex 32)
    printf '%s=%s\n' "$key" "$value" >> "$root/.env"
  done
  mkdir "$root/data"
fi

[[ -d "$root/data" && -f "$root/.env" ]] || fail "部署目录不完整，请检查或从备份恢复 $root/data 和 $root/.env。"
cd "$root"
for key in "${keys[@]}"; do
  grep -Eq "^${key}=[[:xdigit:]]{64}$" .env || fail "请从备份恢复 $root/.env 中的 $key。"
done

# Compose 先拉取镜像，镜像或配置变化时才重建容器。
docker compose --project-directory "$root" -p "$project" -f - up -d --pull always --wait <<'YAML'
services:
  picfolio:
    image: 998244353/picfolio:latest
    container_name: picfolio
    restart: unless-stopped
    labels:
      io.picfolio.quickstart: "${HOME}/.picfolio"
    ports:
      - "127.0.0.1:4510:4510"
    env_file: ./.env
    volumes:
      - type: bind
        source: ./data
        target: /data
        bind:
          create_host_path: false
YAML

echo "访问 http://127.0.0.1:4510，账号 admin。初始密码见 $root/.env 中的 PICFOLIO_INITIAL_ADMIN_PASSWORD。"
