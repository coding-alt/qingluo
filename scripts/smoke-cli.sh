#!/usr/bin/env bash
# 轻落 CLI 冒烟测试：使用离线演示模型 + 演示平台 + 临时数据目录，不联网、不触碰真实电脑。
set -euo pipefail
cd "$(dirname "$0")/.."

DATA="$(mktemp -d "${TMPDIR:-/tmp}/qingluo-smoke.XXXXXX")"
trap 'rm -rf "$DATA"' EXIT
export QINGLUO_DATA_DIR="$DATA"
Q() { cargo run -q -p qingluo-cli -- "$@"; }
has() { case "$1" in *"$2"*) ;; *) echo "断言失败：输出中缺少「$2」" >&2; exit 1 ;; esac; }
lacks() { case "$1" in *"$2"*) echo "断言失败：输出中不应出现「$2」" >&2; exit 1 ;; *) ;; esac; }

echo "== doctor"
OUT="$(Q doctor --json)"
has "$OUT" '"dataDir"'
has "$OUT" '"qingluo"'

echo "== run（离线演示 + 演示平台，默认预演）"
OUT="$(Q run "往下滚一屏" --provider demo --demo-platform --standalone --yes)"
has "$OUT" "dry-run"
has "$OUT" "已完成"

echo "== notes"
Q notes add wechat "发送前检查收件人" >/dev/null
OUT="$(Q notes list)"
has "$OUT" "发送前检查收件人"
Q notes delete wechat "发送前检查收件人" >/dev/null

echo "== models（离线演示服务商）"
OUT="$(Q models demo --json)"
has "$OUT" '"demo"'
has "$OUT" '"models"'

echo "== speech-model list"
OUT="$(Q speech-model list)"
has "$OUT" "whisper:base"
has "$OUT" "whisper:small"

echo "== bench"
OUT="$(Q bench --runs 1 --json)"
has "$OUT" '"totalMs"'
has "$OUT" '"firstEventMs"'

echo "== replay latest"
OUT="$(Q replay latest)"
has "$OUT" ""

echo "== export（不含任何 Key）"
ZIP="$DATA/out/export.zip"
mkdir -p "$DATA/out"
Q export --out "$ZIP" >/dev/null
LIST="$(unzip -l "$ZIP")"
has "$LIST" "manifest.json"
has "$LIST" "config.json"
has "$LIST" "qingluo.db"
CFG="$(unzip -p "$ZIP" config.json)"
lacks "$CFG" "sk-"
lacks "$CFG" "apiKey\""
case "$CFG" in *'"api_key"'*|*'"apiKey"'*|*'"secret"'*|*'"token"'*) echo "导出文件包含疑似密钥字段" >&2; exit 1 ;; esac

echo "== mcp stdio"
OUT="$(printf '%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"smoke","version":"0"}}}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' \
  '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"tasks","arguments":{}}}' \
  | Q mcp --provider demo --demo-platform)"
has "$OUT" '"qingluo"'
has "$OUT" '"tools"'
has "$OUT" '"result"'

echo "冒烟测试全部通过"
