#!/usr/bin/env bash
set -euo pipefail

APP_DST="/Applications/MacBar.app"
PLIST_PATH="$HOME/Library/LaunchAgents/dev.macbar.app.plist"
USER_UID="$(id -u)"

echo "==> Disabling Launch at Login..."
launchctl bootout "gui/$USER_UID/dev.macbar.app" 2>/dev/null || true
rm -f "$PLIST_PATH"

echo "==> Stopping MacBar..."
pkill -f "MacBar.app/Contents/MacOS/macbar" 2>/dev/null || true
sleep 0.3

echo "==> Removing $APP_DST..."
rm -rf "$APP_DST"

echo "==> MacBar uninstalled. (Config remains at ~/Library/Application Support/macbar/config.json if you reinstall.)"
