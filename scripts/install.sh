#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
APP_SRC="$ROOT_DIR/MacBar.app"
APP_DST="/Applications/MacBar.app"
LAUNCH_AGENTS_DIR="$HOME/Library/LaunchAgents"
PLIST_PATH="$LAUNCH_AGENTS_DIR/dev.macbar.app.plist"
USER_UID="$(id -u)"

if [[ "${1:-}" != "--skip-build" ]]; then
  echo "==> Building release binary & MacBar.app..."
  cargo build --release --manifest-path "$ROOT_DIR/Cargo.toml"
  "$ROOT_DIR/scripts/bundle_app.sh"
fi

echo "==> Stopping any running MacBar instance..."
launchctl bootout "gui/$USER_UID/dev.macbar.app" 2>/dev/null || true
pkill -f "MacBar.app/Contents/MacOS/macbar" 2>/dev/null || true
sleep 0.4

echo "==> Installing to $APP_DST..."
rm -rf "$APP_DST"
cp -R "$APP_SRC" "$APP_DST"
codesign --force --deep --sign - "$APP_DST" >/dev/null 2>&1 || true

echo "==> Enabling Launch at Login ($PLIST_PATH)..."
mkdir -p "$LAUNCH_AGENTS_DIR"
cat > "$PLIST_PATH" << 'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>dev.macbar.app</string>
  <key>ProgramArguments</key>
  <array>
    <string>/Applications/MacBar.app/Contents/MacOS/macbar</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <dict>
    <key>Crashed</key>
    <true/>
  </dict>
  <key>ProcessType</key>
  <string>Interactive</string>
  <key>LimitLoadToSessionType</key>
  <string>Aqua</string>
</dict>
</plist>
EOF

launchctl bootstrap "gui/$USER_UID" "$PLIST_PATH" 2>/dev/null || open "$APP_DST"

sleep 1
echo "==> MacBar installed to /Applications/MacBar.app and enabled at Login!"
echo "    You can toggle 'At Login' anytime inside MacBar or from the menu bar tray icon."
