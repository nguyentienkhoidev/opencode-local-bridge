#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"

echo ">>> Building lightweight Rust Universal2 binary (arm64 + x86_64)..."
cargo build --release --target aarch64-apple-darwin
cargo build --release --target x86_64-apple-darwin

APP_NAME="OpenCode Local Bridge"
APP_DIR="dist/${APP_NAME}.app"
CONTENTS_DIR="${APP_DIR}/Contents"
MACOS_DIR="${CONTENTS_DIR}/MacOS"
RESOURCES_DIR="${CONTENTS_DIR}/Resources"
DMG_PATH="dist/OpenCode-Local-Bridge-macOS-Universal.dmg"
ZIP_PATH="dist/OpenCode-Local-Bridge-macOS-Universal.zip"

rm -rf "${APP_DIR}" "${DMG_PATH}" "${ZIP_PATH}"
mkdir -p "${MACOS_DIR}" "${RESOURCES_DIR}"

if [[ -f "assets/AppIcon.icns" ]]; then
    cp "assets/AppIcon.icns" "${RESOURCES_DIR}/AppIcon.icns"
fi

echo ">>> Gộp thành Universal2 binary bằng lipo..."
lipo -create \
    target/aarch64-apple-darwin/release/opencode-local-bridge \
    target/x86_64-apple-darwin/release/opencode-local-bridge \
    -output "${MACOS_DIR}/opencode-local-bridge"
chmod +x "${MACOS_DIR}/opencode-local-bridge"

cat > "${CONTENTS_DIR}/Info.plist" << 'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>OpenCode Local Bridge</string>
    <key>CFBundleDisplayName</key>
    <string>OpenCode Local Bridge</string>
    <key>CFBundleIdentifier</key>
    <string>local.opencode.bridge</string>
    <key>CFBundleVersion</key>
    <string>1.0.0</string>
    <key>CFBundleShortVersionString</key>
    <string>1.0.0</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleExecutable</key>
    <string>opencode-local-bridge</string>
    <key>LSMinimumSystemVersion</key>
    <string>12.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
EOF

echo ">>> Ký .app bundle..."
codesign --force --deep --sign - "${APP_DIR}"

echo ">>> Đóng gói .zip..."
(cd dist && zip -r -q "OpenCode-Local-Bridge-macOS-Universal.zip" "${APP_NAME}.app")

echo ">>> Tạo bộ cài .dmg kéo thả vào Applications..."
DMG_STAGE=$(mktemp -d)
trap 'rm -rf "$DMG_STAGE"' EXIT
cp -R "${APP_DIR}" "${DMG_STAGE}/"
ln -s /Applications "${DMG_STAGE}/Applications"
hdiutil create -volname "${APP_NAME}" -srcfolder "${DMG_STAGE}" -ov -format UDZO "${DMG_PATH}" >/dev/null

echo ">>> Done! macOS Universal v1.0.0 Pro:"
lipo -info "${MACOS_DIR}/opencode-local-bridge"
ls -lh "${ZIP_PATH}" "${DMG_PATH}"
