#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
APP_SRC="$ROOT_DIR/MacBar.app"
STAGE_DIR="$ROOT_DIR/target/dmg-stage"
DMG_OUT="$ROOT_DIR/MacBar.dmg"

if [[ "${1:-}" != "--skip-bundle" ]]; then
  "$ROOT_DIR/scripts/bundle_app.sh"
fi

rm -rf "$STAGE_DIR" "$DMG_OUT"
mkdir -p "$STAGE_DIR"
cp -R "$APP_SRC" "$STAGE_DIR/MacBar.app"
ln -s /Applications "$STAGE_DIR/Applications"

hdiutil create -volname "MacBar" -srcfolder "$STAGE_DIR" -ov -format UDZO "$DMG_OUT" >/dev/null
rm -rf "$STAGE_DIR"

echo "Created installer disk image: $DMG_OUT"
