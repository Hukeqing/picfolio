#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
OUT_DIR="${ROOT_DIR}/picfolio"

mkdir -p "${OUT_DIR}"

echo "==> Building web"
pushd "${ROOT_DIR}/web" >/dev/null
if [[ "${PICFOLIO_SKIP_WEB_INSTALL:-0}" != "1" ]]; then
  npm ci
fi
npm run build
popd >/dev/null

rm -rf "${OUT_DIR}/public"
mkdir -p "${OUT_DIR}"
mv "${ROOT_DIR}/web/dist" "${OUT_DIR}/public"

echo "==> Building server"
pushd "${ROOT_DIR}/server" >/dev/null
cargo build --release --locked
popd >/dev/null

mv "${ROOT_DIR}/server/target/release/picfolio" "${OUT_DIR}/picfolio"

echo "==> Copying config and license"
cp "${ROOT_DIR}/LICENSE" "${OUT_DIR}/LICENSE"
cp "${ROOT_DIR}/config.toml" "${OUT_DIR}/config.toml"

echo "==> Done: ${OUT_DIR}"
