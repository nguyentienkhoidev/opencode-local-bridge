# OpenCode Local Bridge

<p align="center">
  <img src="assets/logo.png" alt="OpenCode Local Bridge Logo" width="140" />
</p>

<p align="center">
  <strong>Enterprise Local AI Gateway viết bằng Rust — Mở port local kết nối OpenCode (DeepSeek, Vision/Ảnh, OpenAI API & Multipart Form-Data)</strong><br/>
  <em>Made by Khoi Nguyen</em>
</p>

---

## Tính năng nổi bật

- **Siêu nhẹ & Tự động cài Engine (Auto-Engine):** Không cần cài đặt phức tạp hay gõ lệnh Terminal. Mở app lần đầu, ứng dụng tự nhận diện hệ điều hành (`macOS Apple Silicon`, `macOS Intel`, `Windows x64`) và tự tải bản **OpenCode Engine** mới nhất về máy kèm thanh tiến độ.
- **Đa nền tảng (Cross-Platform Native Rust):** Chạy mượt trên **mọi máy Mac (M1/M2/M3/M4 & Intel)** và **Windows 64-bit** (`eframe/egui` + `axum` + `tokio`).
- **Chọn Model nóng (Hot-Switch):** Tự động nạp danh sách model từ OpenCode (ưu tiên DeepSeek & Free models), lọc theo nhóm **`VISION`**, đổi model có hiệu lực ngay không cần tắt server.
- **Sinh lệnh `cURL` 1-Click:** Tự động cập nhật lệnh `cURL` theo model, port và API Key đang cấu hình:
  - `POST /chat/upload` — **`multipart/form-data`** upload **nhiều ảnh / file PDF cùng lúc** (tối đa 50 MB)
  - `POST /v1/chat/completions` — Chuẩn **OpenAI API** (hỗ trợ cả text, Vision base64 và `stream: true`)
  - `POST /chat` — Gọi JSON đơn giản
  - `GET /health` & `GET /v1/models`
- **Playground tích hợp:** Kéo thả trực tiếp nhiều file ảnh (`.png`, `.jpg`, `.webp`) hoặc PDF vào cửa sổ app để test ngay.
- **An toàn mặc định:** Chỉ mở trên `127.0.0.1`, cô lập thư mục sandbox riêng, hỗ trợ Bearer API Key và giới hạn concurrency/timeout.

---

## Tải về & Cài đặt nhanh

| Hệ điều hành | File tải về | Dung lượng | Ghi chú |
|---|---|---|---|
| **macOS (Apple Silicon & Intel)** | [OpenCode-Local-Bridge-macOS-Universal.zip](https://github.com/nguyentienkhoidev/opencode-local-bridge/raw/main/dist/OpenCode-Local-Bridge-macOS-Universal.zip) | ~11 MB | Universal2 (`arm64` + `x86_64`) |
| **Windows 64-bit** | [OpenCode-Local-Bridge-Windows.zip](https://github.com/nguyentienkhoidev/opencode-local-bridge/raw/main/dist/OpenCode-Local-Bridge-Windows.zip) | ~7.5 MB | Chạy trực tiếp `.exe`, không cần cài thêm |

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
