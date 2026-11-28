#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT_DIR/Cargo.toml" | head -n 1)"
ARCH="$(uname -m)"
NOTARY_PROFILE="${NOTARY_PROFILE:-MacSuiteNotary}"
APP_BUNDLE="$ROOT_DIR/MacBar.app"
APP_ZIP="$ROOT_DIR/target/MacBar-notarize.zip"
DMG_OUT="$ROOT_DIR/MacBar-v${VERSION}-${ARCH}-notarized.dmg"

echo "==> 1. Building & signing MacBar.app (Developer ID + Hardened Runtime)..."
cargo build --release --manifest-path "$ROOT_DIR/Cargo.toml"
"$ROOT_DIR/scripts/bundle_app.sh"
codesign --verify --deep --strict --verbose=2 "$APP_BUNDLE"

echo "==> 2. Submitting MacBar.app to Apple Notarization (profile: ${NOTARY_PROFILE})..."
rm -f "$APP_ZIP"
ditto -c -k --keepParent "$APP_BUNDLE" "$APP_ZIP"
xcrun notarytool submit "$APP_ZIP" --keychain-profile "$NOTARY_PROFILE" --wait
rm -f "$APP_ZIP"

echo "==> 3. Stapling & validating Apple notarization ticket on MacBar.app..."
xcrun stapler staple "$APP_BUNDLE"
xcrun stapler validate "$APP_BUNDLE"
spctl -a -vvv -t exec "$APP_BUNDLE"

echo "==> 4. Building, signing, notarizing & stapling DMG..."
"$ROOT_DIR/scripts/build_dmg.sh" --skip-bundle
mv "$ROOT_DIR/MacBar.dmg" "$DMG_OUT"
xcrun notarytool submit "$DMG_OUT" --keychain-profile "$NOTARY_PROFILE" --wait
xcrun stapler staple "$DMG_OUT"
xcrun stapler validate "$DMG_OUT"
spctl -a -vvv -t open --context context:primary-signature "$DMG_OUT"

INSTALLER_ID="$(security find-identity -v 2>/dev/null | sed -n 's/.*"\(Developer ID Installer: [^"]*\)".*/\1/p' | head -n 1 || true)"
if [[ -n "$INSTALLER_ID" ]]; then
  echo "==> 5. Building, signing, notarizing & stapling PKG..."
  "$ROOT_DIR/scripts/build_pkg.sh" --skip-bundle
  PKG_OUT="$ROOT_DIR/MacBar-v${VERSION}-${ARCH}.pkg"
  xcrun notarytool submit "$PKG_OUT" --keychain-profile "$NOTARY_PROFILE" --wait
  xcrun stapler staple "$PKG_OUT"
  xcrun stapler validate "$PKG_OUT"
  spctl -a -vvv -t install "$PKG_OUT"
  shasum -a 256 "$DMG_OUT" "$PKG_OUT" > "$ROOT_DIR/SHA256SUMS.txt"
else
  echo "==> Skipping signed PKG (no Developer ID Installer cert in Keychain; notarized DMG is ready)."
  shasum -a 256 "$DMG_OUT" > "$ROOT_DIR/SHA256SUMS.txt"
fi

echo "==> All Apple signing & notarization checks passed!"
cat "$ROOT_DIR/SHA256SUMS.txt"
