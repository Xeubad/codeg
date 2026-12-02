#!/usr/bin/env bash
# 一条命令：把当前代码打成 app、替换本机安装、重新打开。
#
#   pnpm xeu:app             # = bash scripts/xeu/install-local.sh
#   bash scripts/xeu/install-local.sh --no-build   # 只重装现有产物
#
# 装到 ~/Applications（不需要 sudo）。数据目录是
# ~/Library/Application Support/app.codeg.xeu/，替换 app 不会动它。

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

APP_NAME="codeg-xeu"
DEST_DIR="${XEU_APP_DIR:-$HOME/Applications}"
DEST="$DEST_DIR/$APP_NAME.app"
SRC="$ROOT/src-tauri/target/release/bundle/macos/$APP_NAME.app"
BUILD=1
[[ "${1:-}" == "--no-build" ]] && BUILD=0

if [[ "$BUILD" == "1" ]]; then
  echo "▶ 打包（release，约 2–5 分钟；首次更久）"
  pnpm tauri build --bundles app
fi

if [[ ! -d "$SRC" ]]; then
  echo "✗ 没找到产物：$SRC" >&2
  exit 1
fi

echo "▶ 退出正在运行的 $APP_NAME"
osascript -e "tell application \"$APP_NAME\" to quit" >/dev/null 2>&1 || true
pkill -f "$APP_NAME.app/Contents/MacOS/$APP_NAME" >/dev/null 2>&1 || true
sleep 1

echo "▶ 安装到 $DEST"
mkdir -p "$DEST_DIR"
rm -rf "$DEST"
ditto "$SRC" "$DEST"

echo "▶ 启动"
open "$DEST"
echo "✓ 完成（数据在 ~/Library/Application Support/app.codeg.xeu/，未受影响）"
