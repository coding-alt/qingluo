#!/usr/bin/env bash
# 轻落全量验证：Rust 测试、前端类型检查与构建、Tauri 壳编译检查、CLI 冒烟。
set -euo pipefail
cd "$(dirname "$0")/.."

echo "== cargo test --workspace"
cargo test --workspace

echo "== 前端类型检查与生产构建"
pnpm install --frozen-lockfile 2>/dev/null || pnpm install
pnpm typecheck
pnpm build

echo "== Tauri 壳编译检查"
(cd src-tauri && cargo check)

echo "== CLI 冒烟"
bash scripts/smoke-cli.sh

echo "全部验证通过"
