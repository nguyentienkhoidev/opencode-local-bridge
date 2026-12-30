# OpenCode Local Bridge

<p align="center">
  <img src="assets/logo.png" alt="OpenCode Local Bridge Logo" width="140" />
</p>

<p align="center">
  <strong>Enterprise Local AI Gateway viết bằng Rust — Mở port local kết nối OpenCode (DeepSeek, Vision/Ảnh, OpenAI API & Multipart Form-Data)</strong><br/>
  <em>Made by Khoi Nguyen</em>
</p>

---

## Tính năng nổi bật (v1.0.0 Pro)

- **Siêu nhẹ & Tự động cài Engine (Auto-Engine):** Không cần cài Ollama, LM Studio hay OpenCode trước. Mở app lần đầu, ứng dụng tự tải bản **OpenCode Engine** đúng kiến trúc máy (`macOS Apple Silicon`, `macOS Intel`, `Windows x64`) kèm thanh tiến độ.
- **Real-time Token SSE Streaming:** Đẩy từng token trực tiếp theo thời gian thực khi `stream: true` — mượt tức thì trên Cline, Roo Code, Web app.
- **Warm Daemon (`opencode serve` chạy ngầm):** Tự động khởi chạy daemon nội bộ để giảm độ trễ cold-start, tự tắt sạch khi đóng app.
- **Tự lưu cấu hình (`config.json`) + Auto-Start Server:** Nhớ Port, Model, API Key, Timeout và tự bật server ngay khi mở app.
- **OpenAI Tool Calling + MCP 2 chiều:**
  - Hỗ trợ `tools` / `tool_choice` / `tool_calls` chuẩn OpenAI trên `/v1/chat/completions`.
  - Tích hợp sẵn **MCP Server (`POST /mcp`)** chuẩn JSON-RPC 2.0 + quản lý MCP Server ngoài cho OpenCode (`opencode.json`).
- **Request Inspector & Dashboard:** Xem thống kê tổng request, tỉ lệ thành công/lỗi, độ trễ trung bình (`ms`) và chi tiết 100 request gần nhất.
- **Vision & Multi-File Form-Data (`POST /chat/upload`):** Upload nhiều ảnh/PDF cùng lúc (tối đa 50 MB), chọn nhiều ảnh trực tiếp từ Finder/Explorer, tự ẩn tính năng ảnh với model Text-only.
- **Swagger UI (`/docs`) & Cline / LM Studio Compatible:** Tích hợp sẵn OpenAPI 3.0.3 Swagger UI và tương thích cả chuẩn OpenAI (`/v1/...`) lẫn LM Studio (`/api/v0/...`).

---

## Tải về & Cài đặt nhanh

| Hệ điều hành | File tải về | Dung lượng | Ghi chú |
|---|---|---|---|
| **macOS (.dmg kéo thả)** | [OpenCode-Local-Bridge-macOS-Universal.dmg](https://github.com/nguyentienkhoidev/opencode-local-bridge/raw/main/dist/OpenCode-Local-Bridge-macOS-Universal.dmg) | ~11 MB | Universal2 (`arm64` + `x86_64`), kéo thả vào `Applications` |
| **macOS (.zip)** | [OpenCode-Local-Bridge-macOS-Universal.zip](https://github.com/nguyentienkhoidev/opencode-local-bridge/raw/main/dist/OpenCode-Local-Bridge-macOS-Universal.zip) | ~11 MB | Giải nén mở trực tiếp `.app` |
| **Windows 64-bit** | [OpenCode-Local-Bridge-Windows.zip](https://github.com/nguyentienkhoidev/opencode-local-bridge/raw/main/dist/OpenCode-Local-Bridge-Windows.zip) | ~7.7 MB | Có sẵn icon `.exe`, chạy trực tiếp không cần cài thêm |

### Hướng dẫn mở trên macOS
1. Tải và giải nén `OpenCode-Local-Bridge-macOS-Universal.zip`.
2. Kéo **`OpenCode Local Bridge.app`** vào thư mục `Applications` (tùy chọn).
3. Double-click mở app.  
   *(Nếu macOS hiện cảnh báo ứng dụng tải từ Internet lần đầu: **chuột phải vào app → Open**, hoặc chạy 1 lệnh: `xattr -cr "OpenCode Local Bridge.app"`).*
4. Lần mở đầu tiên, app sẽ tự tải OpenCode Engine (~10–15 giây). Sau khi hiện **`✓ ENGINE READY`**, chọn model và bấm **`▶ Start Server`**.

### Hướng dẫn mở trên Windows
1. Tải và giải nén `OpenCode-Local-Bridge-Windows.zip`.
2. Double-click **`OpenCode-Local-Bridge.exe`**.
3. Chờ lần đầu app tự tải OpenCode Engine (~10–15 giây), sau đó chọn model và bấm **`▶ Start Server`**.

---

## Hướng dẫn gọi API (`cURL` & Postman)

Mặc định server mở tại `http://127.0.0.1:8787`.

### 1. Upload nhiều ảnh / file chuẩn `multipart/form-data` (`POST /chat/upload`)
```bash
curl -X POST http://127.0.0.1:8787/chat/upload \
  -F "model=opencode/deepseek-v4.1-flash-free" \
  -F "prompt=Phân tích và so sánh các ảnh này bằng tiếng Việt" \
  -F "files=@/duong/dan/anh1.png" \
  -F "files=@/duong/dan/anh2.jpg"
```
> **Dùng trên Postman:** Chọn `POST` → `http://127.0.0.1:8787/chat/upload` → tab **Body** → chọn **form-data**:
> - `model` *(Text)*: `opencode/deepseek-v4.1-flash-free` *(hoặc để trống để dùng model đang chọn trên app)*
> - `prompt` *(Text)*: nội dung câu hỏi
> - `files` *(File)*: chọn 1 hoặc nhiều file ảnh/PDF cùng lúc

### 2. Gọi chuẩn OpenAI (`POST /v1/chat/completions`)
```bash
curl -X POST http://127.0.0.1:8787/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{
    "model": "opencode/deepseek-v4.1-flash-free",
    "messages": [
      {"role": "user", "content": "Xin chào, hãy trả lời ngắn gọn bằng tiếng Việt"}
    ]
  }'
```

### 3. Gọi nhanh JSON (`POST /chat`)
```bash
curl -X POST http://127.0.0.1:8787/chat \
  -H "Content-Type: application/json" \
  -d '{
    "prompt": "Viết hàm kiểm tra số nguyên tố bằng Rust"
  }'
```

### 4. Swagger UI & OpenAPI 3.1
Khi server đang chạy, mở trực tiếp trên trình duyệt (hoặc bấm nút **Swagger /docs** ngay trên thanh tiêu đề của app):
- **Swagger UI:** `http://127.0.0.1:8787/docs` *(hỗ trợ "Try it out", upload nhiều file ảnh/PDF trực tiếp)*
- **OpenAPI JSON:** `http://127.0.0.1:8787/openapi.json`

### 5. Kết nối Vibecode (Cline / Roo Code / Continue / Cursor)
Mở **Settings (`⚙`)** của Cline hoặc Roo Code và điền:
- **API Provider:** `OpenAI Compatible`
- **Base URL:** `http://127.0.0.1:8787/v1`
- **API Key:** `opencode-local` *(hoặc Bearer Key bạn đặt trong app)*
- **Model ID:** `opencode/deepseek-v4.1-flash-free` *(hoặc bất kỳ model nào trong danh sách)*

### 6. Kiểm tra trạng thái & danh sách model
```bash
curl http://127.0.0.1:8787/health
curl http://127.0.0.1:8787/v1/models
```

---

## Tự build từ mã nguồn (Dành cho Developer)

Yêu cầu: **Rust** (`rustup`), và trên macOS cần thêm target nếu build đa nền tảng:

```bash
# 1. Clone repo
git clone https://github.com/nguyentienkhoidev/opencode-local-bridge.git
cd opencode-local-bridge

# 2. Chạy dev trực tiếp
cargo run --release

# 3. Build macOS Universal (.app + .zip)
rustup target add aarch64-apple-darwin x86_64-apple-darwin
./build-macos-app.sh

# 4. Cross-compile Windows x64 (.exe + .zip) từ macOS
brew install mingw-w64
rustup target add x86_64-pc-windows-gnu
./build-windows-app.sh
```

---

## Tác giả

**Made by Khoi Nguyen** — [github.com/nguyentienkhoidev](https://github.com/nguyentienkhoidev)
