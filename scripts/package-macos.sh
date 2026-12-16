#!/usr/bin/env bash
set -euo pipefail

OUT_DIR="${1:-dist}"
mkdir -p "$OUT_DIR"

APP_DIR="$OUT_DIR/Handcraft.app"
rm -rf "$APP_DIR"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources/catalog"

cp target/release/handcraft "$APP_DIR/Contents/MacOS/handcraft"
cp target/release/handcraft-worker "$APP_DIR/Contents/MacOS/handcraft-worker"
cp catalog/models.json "$APP_DIR/Contents/Resources/catalog/models.json"
cp LICENSE "$APP_DIR/Contents/Resources/LICENSE"
cp THIRD-PARTY-LICENSES.txt "$APP_DIR/Contents/Resources/THIRD-PARTY-LICENSES.txt"

cat > "$APP_DIR/Contents/Info.plist" << 'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>handcraft</string>
  <key>CFBundleIdentifier</key><string>com.handcraft.app</string>
  <key>CFBundleName</key><string>Handcraft</string>
  <key>CFBundleVersion</key><string>0.1.0</string>
  <key>LSUIElement</key><true/>
</dict>
</plist>
EOF

DMG_PATH="$OUT_DIR/Handcraft-macos.dmg"
rm -f "$DMG_PATH"
hdiutil create -volname "Handcraft" -srcfolder "$APP_DIR" -ov -format UDZO "$DMG_PATH"
