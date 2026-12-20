#!/usr/bin/env bash
# 创建并信任一个固定的本机代码签名证书，让 macOS 钥匙串 ACL 和 TCC 权限（辅助功能、录屏、语音识别）
# 在反复重新构建后仍然认作同一个应用，不再每次弹授权。
# 可用 QINGLUO_SIGN_ID 覆盖证书名；SKIP_TRUST=1 只创建不写系统信任。
set -euo pipefail

NAME="${QINGLUO_SIGN_ID:-Qingluo Local Signing}"
KEYCHAIN="$HOME/Library/Keychains/login.keychain-db"

if security find-identity -v -p codesigning 2>/dev/null | grep -qF "\"$NAME\""; then
  echo "==> 已存在可用的固定签名证书：$NAME"
  exit 0
fi

echo "==> 创建本地固定签名证书：$NAME"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/qingluo-cert.XXXXXXXX")"
trap 'rm -rf "$WORK"' EXIT
PASS="$(openssl rand -hex 16)"

openssl req -x509 -newkey rsa:2048 -nodes \
  -keyout "$WORK/key.pem" -out "$WORK/cert.pem" -days 3650 \
  -subj "/CN=$NAME/O=Qingluo/C=CN" \
  -addext "basicConstraints=critical,CA:FALSE" \
  -addext "keyUsage=critical,digitalSignature" \
  -addext "extendedKeyUsage=critical,codeSigning" 2>/dev/null

openssl pkcs12 -export -legacy \
  -inkey "$WORK/key.pem" -in "$WORK/cert.pem" \
  -out "$WORK/identity.p12" -passout "pass:$PASS" -name "$NAME" 2>/dev/null

security import "$WORK/identity.p12" -k "$KEYCHAIN" -P "$PASS" \
  -T /usr/bin/codesign -T /usr/bin/security >/dev/null
if [ "${SKIP_TRUST:-0}" != "1" ]; then
  security add-trusted-cert -r trustRoot -p codeSign -k "$KEYCHAIN" "$WORK/cert.pem"
fi

if ! security find-identity -v -p codesigning 2>/dev/null | grep -qF "\"$NAME\""; then
  echo "[错误] 证书已导入，但系统仍未信任。请在「钥匙串访问」中打开「$NAME」，将「代码签名」信任设为「始终信任」后重试。" >&2
  exit 1
fi
echo "==> 完成：$NAME 已可用于本机固定签名"
