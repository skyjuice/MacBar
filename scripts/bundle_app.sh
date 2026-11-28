#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
APP_DIR="$ROOT_DIR/MacBar.app"
BIN_SRC="$ROOT_DIR/target/release/macbar"
ICON_TMP="$ROOT_DIR/target/AppIcon.iconset"
BASE_PNG="$ROOT_DIR/target/AppIcon_1024.png"

if [[ ! -f "$BIN_SRC" ]]; then
  cargo build --release --manifest-path "$ROOT_DIR/Cargo.toml"
fi

rm -rf "$APP_DIR" "$ICON_TMP"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources" "$ICON_TMP"
cp "$BIN_SRC" "$APP_DIR/Contents/MacOS/macbar"
chmod +x "$APP_DIR/Contents/MacOS/macbar"

# Generate a crisp Liquid Glass macOS squircle AppIcon.icns using pure Python + zlib (no external deps)
python3 - "$BASE_PNG" << 'PYEOF'
import math, struct, sys, zlib

out_path = sys.argv[1]
size = 512
raw = bytearray()

for y in range(size):
    raw.append(0)
    ny = (y / (size - 1)) * 2.0 - 1.0
    for x in range(size):
        nx = (x / (size - 1)) * 2.0 - 1.0
        # Apple superellipse squircle mask (n = 5)
        r_sq = (abs(nx) ** 5 + abs(ny) ** 5) ** 0.2
        if r_sq > 0.90:
            raw.extend((0, 0, 0, 0))
            continue

        # Anti-aliased edge alpha
        edge_alpha = min(1.0, max(0.0, (0.90 - r_sq) / 0.018))

        # Deep obsidian-sapphire Liquid Glass gradient backdrop
        t = (ny + 1.0) * 0.5
        tx = (nx + 1.0) * 0.5
        r = 16 + 22 * (1.0 - t) + 18 * (1.0 - tx)
        g = 26 + 52 * (1.0 - t) + 28 * tx
        b = 48 + 95 * (1.0 - t) + 60 * (1.0 - tx)

        # Luminous cyan/violet inner caustic glow
        d1 = math.hypot(nx + 0.25, ny + 0.35)
        d2 = math.hypot(nx - 0.35, ny - 0.25)
        glow1 = math.exp(-d1 * d1 * 3.8)
        glow2 = math.exp(-d2 * d2 * 3.2)
        r += 55 * glow1 + 110 * glow2
        g += 165 * glow1 + 70 * glow2
        b += 210 * glow1 + 195 * glow2

        # Top glass meniscus specular rim
        if r_sq > 0.845:
            rim = max(0.0, 1.0 - abs(r_sq - 0.875) / 0.03) * (0.45 + 0.55 * max(0.0, -ny))
            r += 190 * rim
            g += 215 * rim
            b += 245 * rim

        # Center translucent floating glass pill graphic + glowing telemetry pulse bars
        in_pill = abs(ny) < 0.20 and abs(nx) < 0.56 and (
            (abs(nx) <= 0.36) or (math.hypot(abs(nx) - 0.36, ny) <= 0.20)
        )
        if in_pill:
            r = r * 0.48 + 255 * 0.20
            g = g * 0.48 + 255 * 0.24
            b = b * 0.48 + 255 * 0.28

            # Pill specular border
            pill_dist = abs(ny) if abs(nx) <= 0.36 else math.hypot(abs(nx) - 0.36, ny)
            if pill_dist > 0.175:
                r += 120
                g += 135
                b += 150

            # 4 crisp developer telemetry bars (cyan, emerald, violet, amber)
            bars = [
                (-0.34, -0.25, -0.05, 0.10, (92, 225, 255)),
                (-0.14, -0.05, -0.11, 0.10, (84, 245, 174)),
                (0.06, 0.15, -0.02, 0.10, (192, 155, 255)),
                (0.26, 0.35, -0.08, 0.10, (255, 196, 102)),
            ]
            for bx0, bx1, by0, by1, (br, bg, bb) in bars:
                if bx0 <= nx <= bx1 and by0 <= ny <= by1:
                    r, g, b = br, bg, bb

        raw.extend((
            int(max(0, min(255, r))),
            int(max(0, min(255, g))),
            int(max(0, min(255, b))),
            int(max(0, min(255, edge_alpha * 255))),
        ))

def chunk(tag, data):
    return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xffffffff)

ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(bytes(raw), 6)) + chunk(b"IEND", b"")
with open(out_path, "wb") as f:
    f.write(png)
PYEOF

for sz in 16 32 128 256 512; do
  sips -z $sz $sz "$BASE_PNG" --out "$ICON_TMP/icon_${sz}x${sz}.png" >/dev/null
  sz2=$((sz * 2))
  sips -z $sz2 $sz2 "$BASE_PNG" --out "$ICON_TMP/icon_${sz}x${sz}@2x.png" >/dev/null
done

python3 - "$ICON_TMP" "$APP_DIR/Contents/Resources/AppIcon.icns" << 'PYICNS'
import os, struct, sys

iconset_dir, icns_out = sys.argv[1], sys.argv[2]
# Standard Apple PNG-backed ICNS OSTypes
entries = [
    (b"icp4", "icon_16x16.png"),
    (b"icp5", "icon_32x32.png"),
    (b"icp6", "icon_32x32@2x.png"),
    (b"ic07", "icon_128x128.png"),
    (b"ic08", "icon_256x256.png"),
    (b"ic09", "icon_512x512.png"),
    (b"ic10", "icon_512x512@2x.png"),
    (b"ic11", "icon_16x16@2x.png"),
    (b"ic12", "icon_32x32@2x.png"),
    (b"ic13", "icon_128x128@2x.png"),
    (b"ic14", "icon_256x256@2x.png"),
]
chunks = []
for ostype, fname in entries:
    with open(os.path.join(iconset_dir, fname), "rb") as f:
        data = f.read()
    chunks.append(ostype + struct.pack(">I", len(data) + 8) + data)

body = b"".join(chunks)
with open(icns_out, "wb") as f:
    f.write(b"icns" + struct.pack(">I", len(body) + 8) + body)
PYICNS
rm -rf "$ICON_TMP" "$BASE_PNG"

cat > "$APP_DIR/Contents/Info.plist" << 'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key>
  <string>MacBar</string>
  <key>CFBundleDisplayName</key>
  <string>MacBar</string>
  <key>CFBundleIdentifier</key>
  <string>dev.macbar.app</string>
  <key>CFBundleVersion</key>
  <string>0.2.0</string>
  <key>CFBundleShortVersionString</key>
  <string>0.2.0</string>
  <key>CFBundleExecutable</key>
  <string>macbar</string>
  <key>CFBundleIconFile</key>
  <string>AppIcon</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>LSMinimumSystemVersion</key>
  <string>13.0</string>
  <key>LSUIElement</key>
  <true/>
  <key>NSHighResolutionCapable</key>
  <true/>
</dict>
</plist>
EOF

# Ad-hoc sign the app bundle so macOS LaunchServices & Login Items treat it cleanly
codesign --force --deep --sign - "$APP_DIR" >/dev/null 2>&1 || true

echo "Bundled $APP_DIR"
