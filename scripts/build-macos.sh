#!/usr/bin/env bash
# 构建 macOS 版本（.app 与 .dmg），并做「稳定身份」的 ad-hoc 签名。
#
# 为什么必须固定签名身份：
# macOS 的 TCC（辅助功能、屏幕录制）和钥匙串 ACL 都是按代码签名来认 App 的。
# 默认的 ad-hoc 签名每次重新构建都会换一个 cdhash，系统就会把新包当成另一个 App，
# 之前打开的辅助功能开关不会生效，还会反复弹窗、要求重新输入钥匙串授权。
# ad-hoc 签名（--sign -）每次构建 cdhash 都会变，钥匙串会反复要求授权；所以这里优先使用
# 固定的本机自签名证书（scripts/setup_dev_cert.sh 创建），首次授权后钥匙串与 TCC 都稳定复用。
#
# 在无 Finder 自动化权限的环境（CI / 远程终端）里，DMG 打包脚本会因 AppleScript 超时失败，
# 所以统一用 CI=true 跳过 DMG 窗口美化。
set -euo pipefail
cd "$(dirname "$0")/.."

APP_ID="com.qingluo.desktop"
APP="src-tauri/target/release/bundle/macos/轻落.app"
SIGN_ID="${QINGLUO_SIGN_ID:-Qingluo Local Signing}"

if ! security find-identity -v -p codesigning 2>/dev/null | grep -qF "\"$SIGN_ID\""; then
  bash scripts/setup_dev_cert.sh
fi

CI=true cargo tauri build --bundles app

if [ ! -d "$APP" ]; then
  echo "找不到构建产物：$APP" >&2
  exit 1
fi

codesign --force --deep --sign "$SIGN_ID" --identifier "$APP_ID" --timestamp=none "$APP" >/dev/null
codesign --verify --deep --strict "$APP"
echo "已用固定证书签名：$SIGN_ID"
echo "指定要求：$(codesign -d -r- "$APP" 2>&1 | tail -1)"

# 用已签名的 .app 打包 .dmg（不能让 tauri bundle 重新打包，否则签名会被覆盖）。
STAGING="$(mktemp -d)"
cp -R "$APP" "$STAGING/"
ln -s /Applications "$STAGING/Applications"
ARCH="$(uname -m)"
[ "$ARCH" = "arm64" ] && ARCH="aarch64"
VERSION="$(/usr/bin/python3 -c 'import json;print(json.load(open("src-tauri/tauri.conf.json"))["version"])')"
DMG="src-tauri/target/release/bundle/dmg/轻落_${VERSION}_${ARCH}.dmg"
mkdir -p "$(dirname "$DMG")"
rm -f "$DMG"
hdiutil create -volname "轻落" -srcfolder "$STAGING" -ov -format UDZO "$DMG" >/dev/null
rm -rf "$STAGING"

ls -lh "$APP/Contents/MacOS/" 2>/dev/null || true
ls -lh "$DMG" 2>/dev/null || true
