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

rm -rf "${APP_DIR}" "dist/OpenCode-Local-Bridge-macOS-Universal.zip"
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
    <string>0.7.0</string>
    <key>CFBundleShortVersionString</key>
    <string>0.7.0</string>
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

(cd dist && zip -r -q "OpenCode-Local-Bridge-macOS-Universal.zip" "${APP_NAME}.app")

echo ">>> Done! Siêu nhẹ — macOS Universal:"
lipo -info "${MACOS_DIR}/opencode-local-bridge"
du -sh "${APP_DIR}"
ls -lh "dist/OpenCode-Local-Bridge-macOS-Universal.zip"
