#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"

echo ">>> Building lightweight Rust Desktop App cho Windows (x86_64-pc-windows-gnu)..."
CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc \
    cargo build --release --target x86_64-pc-windows-gnu

OUT_DIR="dist/OpenCode-Local-Bridge-Windows"
rm -rf "${OUT_DIR}" "dist/OpenCode-Local-Bridge-Windows-AllInOne.zip" "dist/OpenCode-Local-Bridge-Windows.zip"
mkdir -p "${OUT_DIR}"

cp target/x86_64-pc-windows-gnu/release/opencode-local-bridge.exe "${OUT_DIR}/OpenCode-Local-Bridge.exe"

cat > "${OUT_DIR}/README-Windows.txt" << 'EOF'
OpenCode Local Bridge v0.7 — Windows (Auto-Engine)
Made by Khoi Nguyen
==================================================
1. Double-click OpenCode-Local-Bridge.exe để mở app.
2. Lần mở đầu tiên, app sẽ tự động tải OpenCode Engine về máy (~10-15 giây).
3. Chọn model (hỗ trợ cả Text và Vision/Ảnh) -> bấm Start Server -> Copy cURL để dùng!
EOF

(cd dist && zip -r -q "OpenCode-Local-Bridge-Windows.zip" "OpenCode-Local-Bridge-Windows")

echo ">>> Done! Siêu nhẹ — Windows x64:"
ls -lh "${OUT_DIR}" "dist/OpenCode-Local-Bridge-Windows.zip"
