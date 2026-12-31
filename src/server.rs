use crate::engine::find_existing_opencode;
use axum::{
    extract::{DefaultBodyLimit, Multipart, State},
    http::{HeaderMap, StatusCode},
    response::{
        sse::{Event, KeepAlive, Sse},
        Html, IntoResponse, Response,
    },
    routing::{get, post},
    Json, Router,
};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    convert::Infallible,
    fs,
    path::PathBuf,
    process::Stdio,
    sync::{Arc, Mutex, RwLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::{Child, Command},
    sync::{mpsc, oneshot, Semaphore},
    time::timeout,
};
use tokio_stream::wrappers::ReceiverStream;
use tower_http::cors::{Any, CorsLayer};
use uuid::Uuid;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone)]
pub struct BridgeConfig {
    pub host: String,
    pub port: u16,
    pub opencode_bin: String,
    pub default_model: String,
    pub attach_url: Option<String>,
    pub daemon_password: Option<String>,
    pub warm_daemon: bool,
    pub workdir: PathBuf,
    pub timeout_secs: u64,
    pub max_concurrent: usize,
    pub api_key: Option<String>,
}

impl Default for BridgeConfig {
    fn default() -> Self {
        let home = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .unwrap_or_else(|_| ".".to_string());
        Self {
            host: "127.0.0.1".to_string(),
            port: 8787,
            opencode_bin: "opencode".to_string(),
            default_model: "opencode/deepseek-v4.1-flash-free".to_string(),
            attach_url: None,
            daemon_password: None,
            warm_daemon: true,
            workdir: PathBuf::from(home).join("opencode-local-bridge-sandbox"),
            timeout_secs: 180,
            max_concurrent: 2,
            api_key: None,
        }
    }
}

#[derive(Clone)]
pub struct RequestRecord {
    pub id: String,
    pub time: String,
    pub endpoint: String,
    pub model: String,
    pub ok: bool,
    pub duration_ms: u128,
    pub files_count: usize,
    pub prompt_preview: String,
    pub reply_preview: String,
}

#[derive(Clone)]
pub struct RequestHistory {
    records: Arc<Mutex<Vec<RequestRecord>>>,
}

impl RequestHistory {
    pub fn new() -> Self {
        Self {
            records: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn push(&self, rec: RequestRecord) {
        let mut guard = self.records.lock().unwrap();
        guard.insert(0, rec);
        if guard.len() > 100 {
            guard.truncate(100);
        }
    }

    pub fn snapshot(&self) -> Vec<RequestRecord> {
        self.records.lock().unwrap().clone()
    }

    pub fn clear(&self) {
        self.records.lock().unwrap().clear();
    }

    pub fn stats(&self) -> (usize, usize, usize, u128) {
        let guard = self.records.lock().unwrap();
        let total = guard.len();
        let ok = guard.iter().filter(|r| r.ok).count();
        let err = total.saturating_sub(ok);
        let avg_ms = if total == 0 {
            0
        } else {
            guard.iter().map(|r| r.duration_ms).sum::<u128>() / (total as u128)
        };
        (total, ok, err, avg_ms)
    }
}

pub fn is_vision_model(model: &str) -> bool {
    let low = model.to_lowercase();
    [
        "-vl",
        "vision",
        "omni",
        "deepseek-v4",
        "mimo-v2",
        "muse-ember",
        "muse-glimmer",
        "gemma-4",
        "qwen4",
        "qwen3.8",
        "claude",
        "gpt-4",
        "gpt-5",
        "gemini",
    ]
    .iter()
    .any(|kw| low.contains(kw))
}

pub fn bundled_opencode_path() -> Option<PathBuf> {
    find_existing_opencode()
}

pub fn resolve_opencode_bin(configured: &str) -> String {
    let trimmed = configured.trim();
    if trimmed.is_empty() || trimmed == "opencode" || trimmed == "opencode.exe" {
        if let Some(found) = find_existing_opencode() {
            return found.to_string_lossy().to_string();
        }
        return if cfg!(target_os = "windows") {
            "opencode.exe".to_string()
        } else {
            "opencode".to_string()
        };
    }
    trimmed.to_string()
}

fn augmented_path() -> String {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_default();
    let current = std::env::var("PATH").unwrap_or_default();

    if cfg!(target_os = "windows") {
        let mut extras = vec![
            format!("{home}\\.opencode\\bin"),
            format!("{home}\\.cargo\\bin"),
        ];
        if !current.is_empty() {
            extras.push(current);
        }
        extras.join(";")
    } else {
        let mut extras = vec![
            format!("{home}/.opencode/bin"),
            format!("{home}/.local/bin"),
            "/opt/homebrew/bin".to_string(),
            "/usr/local/bin".to_string(),
            format!("{home}/.cargo/bin"),
        ];
        if !current.is_empty() {
            extras.push(current);
        }
        extras.join(":")
    }
}

fn new_opencode_cmd(bin: &str) -> Command {
    let mut cmd = Command::new(bin);
    cmd.env("PATH", augmented_path());
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

#[derive(Clone)]
pub struct LogBuffer {
    entries: Arc<Mutex<Vec<String>>>,
}

impl LogBuffer {
    pub fn new() -> Self {
        Self {
            entries: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn push(&self, msg: impl Into<String>) {
        let mut guard = self.entries.lock().unwrap();
        let line = format!("[{}] {}", short_time(), msg.into());
        guard.push(line);
        if guard.len() > 300 {
            let drain = guard.len() - 300;
            guard.drain(0..drain);
        }
    }

    pub fn snapshot(&self) -> Vec<String> {
        self.entries.lock().unwrap().clone()
    }

    pub fn clear(&self) {
        self.entries.lock().unwrap().clear();
    }
}

#[derive(Clone)]
struct AppState {
    config: BridgeConfig,
    active_model: Arc<RwLock<String>>,
    semaphore: Arc<Semaphore>,
    logs: LogBuffer,
    history: RequestHistory,
}

pub struct ServerHandle {
    shutdown_tx: Option<oneshot::Sender<()>>,
    daemon_child: Option<Child>,
    pub bind_addr: String,
    pub warm_daemon_active: bool,
}

impl ServerHandle {
    pub fn stop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(mut child) = self.daemon_child.take() {
            let _ = child.start_kill();
        }
    }
}

#[derive(Deserialize)]
struct SimpleChatRequest {
    prompt: String,
    model: Option<String>,
    /// Danh sách ảnh: có thể là đường dẫn file local hoặc chuỗi data:image/...;base64,...
    #[serde(default)]
    images: Vec<String>,
}

#[derive(Serialize)]
struct SimpleChatResponse {
    model: String,
    reply: String,
    duration_ms: u128,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct McpServerEntry {
    pub name: String,
    pub kind: String,   // "local" | "remote"
    pub target: String, // command string (local) or URL (remote)
    pub enabled: bool,
}

pub fn load_opencode_mcp_config(workdir: &PathBuf) -> Vec<McpServerEntry> {
    let cfg_path = workdir.join("opencode.json");
    let Ok(text) = fs::read_to_string(&cfg_path) else {
        return Vec::new();
    };
    let Ok(v) = serde_json::from_str::<Value>(&text) else {
        return Vec::new();
    };
    let Some(mcp_obj) = v.get("mcp").and_then(|m| m.as_object()) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for (name, spec) in mcp_obj {
        let kind = spec
            .get("type")
            .and_then(|t| t.as_str())
            .unwrap_or("local")
            .to_string();
        let enabled = spec
            .get("enabled")
            .and_then(|b| b.as_bool())
            .unwrap_or(true);
        let target = if kind == "remote" {
            spec.get("url")
                .and_then(|u| u.as_str())
                .unwrap_or("")
                .to_string()
        } else {
            spec.get("command")
                .and_then(|c| c.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str())
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .unwrap_or_default()
        };
        out.push(McpServerEntry {
            name: name.clone(),
            kind,
            target,
            enabled,
        });
    }
    out
}

pub fn save_opencode_mcp_config(
    workdir: &PathBuf,
    entries: &[McpServerEntry],
) -> Result<(), String> {
    fs::create_dir_all(workdir)
        .map_err(|e| format!("Không tạo được thư mục {:?}: {e}", workdir))?;
    let mut mcp_map = serde_json::Map::new();
    for e in entries {
        let name = e.name.trim();
        let target = e.target.trim();
        if name.is_empty() || target.is_empty() {
            continue;
        }
        if e.kind == "remote" {
            mcp_map.insert(
                name.to_string(),
                json!({
                    "type": "remote",
                    "url": target,
                    "enabled": e.enabled
                }),
            );
        } else {
            let cmd_parts: Vec<String> = target.split_whitespace().map(|s| s.to_string()).collect();
            mcp_map.insert(
                name.to_string(),
                json!({
                    "type": "local",
                    "command": cmd_parts,
                    "enabled": e.enabled
                }),
            );
        }
    }

    let doc = json!({
        "$schema": "https://opencode.ai/config.json",
        "mcp": Value::Object(mcp_map)
    });
    let pretty = serde_json::to_string_pretty(&doc)
        .map_err(|e| format!("Lỗi serialize opencode.json: {e}"))?;
    fs::write(workdir.join("opencode.json"), pretty)
        .map_err(|e| format!("Không ghi được opencode.json: {e}"))?;
    Ok(())
}

#[derive(Deserialize)]
struct OpenAIChatRequest {
    model: Option<String>,
    messages: Vec<OpenAIMessage>,
    #[serde(default)]
    stream: bool,
    #[serde(default)]
    tools: Option<Vec<Value>>,
    #[serde(default)]
    tool_choice: Option<Value>,
}

#[derive(Deserialize)]
struct OpenAIMessage {
    role: String,
    #[serde(default)]
    content: Value,
    #[serde(default)]
    tool_calls: Option<Vec<Value>>,
    #[serde(default)]
    tool_call_id: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize)]
struct ParsedToolCall {
    name: String,
    #[serde(default)]
    arguments: Value,
}

#[derive(Serialize)]
struct ErrorResponse {
    error: ErrorDetail,
}

#[derive(Serialize)]
struct ErrorDetail {
    message: String,
    #[serde(rename = "type")]
    error_type: String,
}

pub async fn start_server(
    mut config: BridgeConfig,
    active_model: Arc<RwLock<String>>,
    logs: LogBuffer,
    history: RequestHistory,
) -> Result<ServerHandle, String> {
    if let Err(e) = fs::create_dir_all(&config.workdir) {
        logs.push(format!(
            "Cảnh báo: không tạo được thư mục sandbox {:?}: {e}",
            config.workdir
        ));
    }

    // Tự động bật warm `opencode serve` chạy ngầm để tăng tốc (giảm cold-start)
    let mut daemon_child: Option<Child> = None;
    let mut warm_daemon_active = false;
    if config.warm_daemon && config.attach_url.is_none() {
        let daemon_port = if config.port == 4096 { 4097 } else { 4096 };
        let daemon_pw = Uuid::new_v4().simple().to_string();
        let resolved = resolve_opencode_bin(&config.opencode_bin);
        let mut dcmd = new_opencode_cmd(&resolved);
        dcmd.env("OPENCODE_PASSWORD", &daemon_pw)
            .env("OPENCODE_SERVER_PASSWORD", &daemon_pw)
            .arg("serve")
            .arg("--hostname")
            .arg("127.0.0.1")
            .arg("--port")
            .arg(daemon_port.to_string())
            .current_dir(&config.workdir)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);

        match dcmd.spawn() {
            Ok(child) => {
                daemon_child = Some(child);
                warm_daemon_active = true;
                let url = format!("http://127.0.0.1:{daemon_port}");
                config.attach_url = Some(url.clone());
                config.daemon_password = Some(daemon_pw);
                logs.push(format!(
                    "Warm Daemon `opencode serve` đã khởi chạy tại {url}"
                ));
                tokio::time::sleep(Duration::from_millis(450)).await;
            }
            Err(e) => {
                logs.push(format!(
                    "Không bật được Warm Daemon (chuyển sang chế độ thường): {e}"
                ));
            }
        }
    }

    let bind_addr = format!("{}:{}", config.host.trim(), config.port);
    let listener = tokio::net::TcpListener::bind(&bind_addr)
        .await
        .map_err(|e| {
            if let Some(mut c) = daemon_child.take() {
                let _ = c.start_kill();
            }
            format!("Không mở được port {bind_addr}: {e}")
        })?;

    let state = AppState {
        semaphore: Arc::new(Semaphore::new(config.max_concurrent.max(1))),
        active_model,
        config,
        logs: logs.clone(),
        history,
    };

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let app = Router::new()
        .route("/", get(swagger_ui_handler))
        .route("/docs", get(swagger_ui_handler))
        .route("/swagger", get(swagger_ui_handler))
        .route("/openapi.json", get(openapi_spec_handler))
        .route("/health", get(health_handler))
        .route("/mcp", post(mcp_jsonrpc_handler))
        .route("/v1/models", get(models_handler))
        .route("/api/v0/models", get(lmstudio_models_handler))
        .route("/api/v1/models", get(lmstudio_models_handler))
        .route("/api/v0/chat/completions", post(openai_chat_handler))
        .route("/chat", post(simple_chat_handler))
        .route("/chat/upload", post(multipart_chat_handler))
        .route("/v1/chat/upload", post(multipart_chat_handler))
        .route("/v1/chat/completions", post(openai_chat_handler))
        .layer(DefaultBodyLimit::max(50 * 1024 * 1024))
        .layer(cors)
        .with_state(state);

    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
    let addr_for_log = bind_addr.clone();
    let logs_task = logs.clone();

    tokio::spawn(async move {
        logs_task.push(format!("Server đã mở tại http://{addr_for_log}"));
        let server = axum::serve(listener, app).with_graceful_shutdown(async move {
            let _ = shutdown_rx.await;
        });
        if let Err(e) = server.await {
            logs_task.push(format!("Server dừng với lỗi: {e}"));
        } else {
            logs_task.push(format!("Server tại http://{addr_for_log} đã dừng."));
        }
    });

    Ok(ServerHandle {
        shutdown_tx: Some(shutdown_tx),
        daemon_child,
        bind_addr,
        warm_daemon_active,
    })
}

pub async fn list_opencode_models(opencode_bin: &str) -> Result<Vec<String>, String> {
    let resolved = resolve_opencode_bin(opencode_bin);
    let out = new_opencode_cmd(&resolved)
        .arg("models")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|e| format!("Không tìm thấy '{resolved}': {e}."))?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(format!("Lệnh `opencode models` lỗi: {stderr}"));
    }

    let text = String::from_utf8_lossy(&out.stdout);
    let models: Vec<String> = text
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with("Provider"))
        .map(|l| l.to_string())
        .collect();

    Ok(models)
}

pub async fn invoke_opencode(
    config: &BridgeConfig,
    semaphore: &Semaphore,
    model: &str,
    prompt: &str,
    raw_images: &[String],
) -> Result<String, String> {
    let _permit = semaphore
        .acquire()
        .await
        .map_err(|e| format!("Semaphore error: {e}"))?;

    if let Err(e) = fs::create_dir_all(&config.workdir) {
        return Err(format!(
            "Không tạo được thư mục sandbox {:?}: {e}",
            config.workdir
        ));
    }

    let (mut attach_files, mut temp_files) = prepare_image_files(&config.workdir, raw_images)?;

    // An toàn cho Cline / Vibecode trên Windows (tránh giới hạn 32KB command-line):
    // Nếu prompt dài (> 12KB), ghi ra file tạm và gắn qua --file
    let cli_prompt = if prompt.len() > 12_000 {
        let prompt_file = config.workdir.join(format!("prompt_{}.md", Uuid::new_v4()));
        fs::write(&prompt_file, prompt)
            .map_err(|e| format!("Không ghi được file prompt tạm: {e}"))?;
        attach_files.push(prompt_file.clone());
        temp_files.push(prompt_file);
        "Read the attached prompt markdown file and respond directly and accurately to the user's latest request."
            .to_string()
    } else {
        prompt.to_string()
    };

    let resolved = resolve_opencode_bin(&config.opencode_bin);
    let mut cmd = new_opencode_cmd(&resolved);
    cmd.arg("run")
        .arg("--model")
        .arg(model)
        .arg("--format")
        .arg("json");

    if let Some(pw) = &config.daemon_password {
        cmd.env("OPENCODE_PASSWORD", pw)
            .env("OPENCODE_SERVER_PASSWORD", pw);
    }

    if let Some(url) = &config.attach_url {
        if !url.trim().is_empty() {
            cmd.arg("--server").arg(url.trim());
        }
    }

    for file_path in &attach_files {
        cmd.arg("--file").arg(file_path);
    }

    cmd.arg(&cli_prompt)
        .current_dir(&config.workdir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let result = async {
        let child = cmd
            .spawn()
            .map_err(|e| format!("Không chạy được '{resolved}': {e}"))?;

        let output = timeout(
            Duration::from_secs(config.timeout_secs.max(10)),
            child.wait_with_output(),
        )
        .await
        .map_err(|_| format!("OpenCode timeout sau {} giây", config.timeout_secs))?
        .map_err(|e| format!("Lỗi khi chờ OpenCode: {e}"))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
            return Err(format!(
                "OpenCode thoát với mã {:?}. stderr: {} | stdout: {}",
                output.status.code(),
                stderr,
                stdout
            ));
        }

        let raw = String::from_utf8_lossy(&output.stdout);
        Ok(parse_opencode_output(&raw))
    }
    .await;

    // Dọn file ảnh tạm đã decode từ base64
    for tmp in temp_files {
        let _ = fs::remove_file(tmp);
    }

    result
}

/// Chuyển danh sách ảnh (đường dẫn local hoặc `data:image/...;base64,...`) thành file để gắn `--file`.
fn prepare_image_files(
    workdir: &PathBuf,
    raw_images: &[String],
) -> Result<(Vec<PathBuf>, Vec<PathBuf>), String> {
    let mut attach_files = Vec::new();
    let mut temp_files = Vec::new();

    for raw in raw_images {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }

        if let Some(rest) = trimmed.strip_prefix("data:") {
            // Format: data:image/png;base64,iVBOR...
            let (meta, b64_data) = rest
                .split_once(',')
                .ok_or_else(|| "Chuỗi data URL ảnh không hợp lệ (thiếu dấu phẩy)".to_string())?;
            let ext = if meta.contains("jpeg") || meta.contains("jpg") {
                "jpg"
            } else if meta.contains("webp") {
                "webp"
            } else if meta.contains("gif") {
                "gif"
            } else {
                "png"
            };
            let cleaned: String = b64_data.chars().filter(|c| !c.is_whitespace()).collect();
            let bytes = BASE64
                .decode(cleaned)
                .map_err(|e| format!("Decode base64 ảnh thất bại: {e}"))?;
            let tmp_path = workdir.join(format!("img_{}.{}", Uuid::new_v4(), ext));
            fs::write(&tmp_path, bytes)
                .map_err(|e| format!("Không ghi được file ảnh tạm {:?}: {e}", tmp_path))?;
            attach_files.push(tmp_path.clone());
            temp_files.push(tmp_path);
        } else {
            let path = PathBuf::from(trimmed.strip_prefix("file://").unwrap_or(trimmed));
            if !path.is_file() {
                return Err(format!("Không tìm thấy file ảnh: {:?}", path));
            }
            attach_files.push(path);
        }
    }

    Ok((attach_files, temp_files))
}

fn check_auth(headers: &HeaderMap, expected: &Option<String>) -> Result<(), Response> {
    let Some(secret) = expected.as_deref().filter(|s| !s.trim().is_empty()) else {
        return Ok(());
    };
    let provided = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .unwrap_or("");
    if provided != secret {
        return Err(error_response(
            StatusCode::UNAUTHORIZED,
            "Invalid or missing Bearer token",
            "authentication_error",
        ));
    }
    Ok(())
}

fn error_response(status: StatusCode, msg: impl Into<String>, err_type: &str) -> Response {
    (
        status,
        Json(ErrorResponse {
            error: ErrorDetail {
                message: msg.into(),
                error_type: err_type.to_string(),
            },
        }),
    )
        .into_response()
}

async fn swagger_ui_handler() -> Html<&'static str> {
    Html(
        r#"<!DOCTYPE html>
<html lang="vi">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>OpenCode Local Bridge — Swagger OpenAPI Docs</title>
  <link rel="stylesheet" href="https://unpkg.com/swagger-ui-dist@5/swagger-ui.css" />
  <style>
    body { margin: 0; background: #0d1117; color: #e6edf3; font-family: -apple-system, BlinkMacSystemFont, sans-serif; }
    .topbar { background: #11161e !important; border-bottom: 1px solid #2a3241; }
    .swagger-ui { background: #ffffff; min-height: 100vh; }
    .banner {
      background: linear-gradient(90deg, #0d1117, #162238);
      color: #e6edf3;
      padding: 12px 24px;
      display: flex;
      justify-content: space-between;
      align-items: center;
      border-bottom: 1px solid #2a3241;
      font-size: 13px;
    }
    .banner strong { color: #38bdf8; }
  </style>
</head>
<body>
  <div class="banner">
    <div><strong>OpenCode Local Bridge v0.8</strong> — Enterprise Local AI Gateway &amp; Cline/OpenAI-Compatible API</div>
    <div>Made by <strong>Khoi Nguyen</strong></div>
  </div>
  <div id="swagger-ui"></div>
  <script src="https://unpkg.com/swagger-ui-dist@5/swagger-ui-bundle.js"></script>
  <script>
    window.onload = () => {
      window.ui = SwaggerUIBundle({
        url: '/openapi.json',
        dom_id: '#swagger-ui',
        deepLinking: true,
        persistAuthorization: true,
        presets: [SwaggerUIBundle.presets.apis]
      });
    };
  </script>
</body>
</html>"#,
    )
}

async fn openapi_spec_handler(State(state): State<AppState>) -> Json<Value> {
    let default_model = state.active_model.read().unwrap().clone();
    let supports_vision = is_vision_model(&default_model);
    let server_url = format!("http://{}:{}", state.config.host, state.config.port);

    let mut paths = serde_json::Map::new();
    paths.insert(
        "/health".to_string(),
        json!({
            "get": {
                "tags": ["System"],
                "summary": "Kiểm tra trạng thái server & OpenCode Engine",
                "responses": {
                    "200": { "description": "Trạng thái server, phiên bản OpenCode và model đang chọn" }
                }
            }
        }),
    );
    paths.insert(
        "/v1/models".to_string(),
        json!({
            "get": {
                "tags": ["OpenAI Compatible (Cline / Vibecode)"],
                "summary": "Lấy danh sách model khả dụng chuẩn OpenAI",
                "responses": {
                    "200": { "description": "Danh sách model OpenAI format" }
                }
            }
        }),
    );
    paths.insert(
        "/v1/chat/completions".to_string(),
        json!({
            "post": {
                "tags": ["OpenAI Compatible (Cline / Vibecode)"],
                "summary": "Chat Completions chuẩn OpenAI (hỗ trợ Cline, Roo Code & SSE Stream)",
                "requestBody": {
                    "required": true,
                    "content": {
                        "application/json": {
                            "schema": {
                                "type": "object",
                                "required": ["messages"],
                                "properties": {
                                    "model": { "type": "string", "example": default_model },
                                    "stream": { "type": "boolean", "default": false },
                                    "messages": {
                                        "type": "array",
                                        "items": {
                                            "type": "object",
                                            "properties": {
                                                "role": { "type": "string", "example": "user" },
                                                "content": { "type": "string", "example": "Xin chào, trả lời ngắn gọn bằng tiếng Việt" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                },
                "responses": {
                    "200": { "description": "Phản hồi chuẩn OpenAI chat.completion hoặc SSE stream" }
                }
            }
        }),
    );

    if supports_vision {
        paths.insert(
            "/chat/upload".to_string(),
            json!({
                "post": {
                    "tags": ["Vision & Multi-File Upload"],
                    "summary": "Upload nhiều ảnh/PDF chuẩn multipart/form-data (tối đa 50 MB)",
                    "requestBody": {
                        "required": true,
                        "content": {
                            "multipart/form-data": {
                                "schema": {
                                    "type": "object",
                                    "required": ["prompt"],
                                    "properties": {
                                        "model": { "type": "string", "example": default_model },
                                        "prompt": { "type": "string", "example": "Phân tích các ảnh/file đính kèm bằng tiếng Việt" },
                                        "files": {
                                            "type": "array",
                                            "items": { "type": "string", "format": "binary" },
                                            "description": "Chọn 1 hoặc nhiều file ảnh (.png, .jpg, .webp) hoặc PDF"
                                        }
                                    }
                                }
                            }
                        }
                    },
                    "responses": {
                        "200": { "description": "Kết quả phân tích từ OpenCode" }
                    }
                }
            }),
        );
    }

    let chat_props = if supports_vision {
        json!({
            "model": { "type": "string", "example": default_model },
            "prompt": { "type": "string", "example": "Viết hàm kiểm tra số nguyên tố bằng Rust" },
            "images": {
                "type": "array",
                "items": { "type": "string" },
                "description": "Tùy chọn: danh sách đường dẫn file local hoặc data:image/...;base64,..."
            }
        })
    } else {
        json!({
            "model": { "type": "string", "example": default_model },
            "prompt": { "type": "string", "example": "Viết hàm kiểm tra số nguyên tố bằng Rust" }
        })
    };

    paths.insert(
        "/chat".to_string(),
        json!({
            "post": {
                "tags": ["Simple Chat"],
                "summary": "Gọi nhanh bằng JSON đơn giản",
                "requestBody": {
                    "required": true,
                    "content": {
                        "application/json": {
                            "schema": {
                                "type": "object",
                                "required": ["prompt"],
                                "properties": chat_props
                            }
                        }
                    }
                },
                "responses": {
                    "200": { "description": "Trả về model, reply và duration_ms" }
                }
            }
        }),
    );

    paths.insert(
        "/mcp".to_string(),
        json!({
            "post": {
                "tags": ["MCP Server (Model Context Protocol)"],
                "summary": "MCP Streamable HTTP JSON-RPC 2.0 (initialize, tools/list, tools/call)",
                "requestBody": {
                    "required": true,
                    "content": {
                        "application/json": {
                            "schema": {
                                "type": "object",
                                "properties": {
                                    "jsonrpc": { "type": "string", "example": "2.0" },
                                    "id": { "type": "integer", "example": 1 },
                                    "method": { "type": "string", "example": "tools/list" },
                                    "params": { "type": "object", "example": {} }
                                }
                            }
                        }
                    }
                },
                "responses": {
                    "200": { "description": "Phản hồi chuẩn MCP JSON-RPC 2.0" }
                }
            }
        }),
    );

    Json(json!({
        "openapi": "3.0.3",
        "info": {
            "title": "OpenCode Local Bridge API",
            "version": "0.9.0",
            "description": format!(
                "Local AI Gateway kết nối OpenCode — Hỗ trợ OpenAI Tool Calling, MCP Server (/mcp), Cline/Vibecode & Upload nhiều ảnh (Model đang chọn: {} — {}). Made by Khoi Nguyen.",
                default_model,
                if supports_vision { "Hỗ trợ Vision / Ảnh" } else { "Chỉ hỗ trợ Text" }
            )
        },
        "servers": [
            { "url": server_url, "description": "Local OpenCode Bridge Server" }
        ],
        "components": {
            "securitySchemes": {
                "BearerAuth": {
                    "type": "http",
                    "scheme": "bearer",
                    "description": "Chỉ bắt buộc nếu bạn có đặt Bearer API Key trong Settings của app."
                }
            }
        },
        "security": [{ "BearerAuth": [] }],
        "paths": Value::Object(paths)
    }))
}

async fn health_handler(State(state): State<AppState>) -> Json<Value> {
    let resolved = resolve_opencode_bin(&state.config.opencode_bin);
    let version_check = new_opencode_cmd(&resolved)
        .arg("--version")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await;

    let (opencode_ready, version) = match version_check {
        Ok(out) if out.status.success() => (
            true,
            String::from_utf8_lossy(&out.stdout).trim().to_string(),
        ),
        Ok(out) => (
            false,
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
        ),
        Err(e) => (false, format!("Not found ({e})")),
    };

    let current_default = state.active_model.read().unwrap().clone();
    Json(json!({
        "status": if opencode_ready { "ok" } else { "opencode_cli_missing" },
        "opencode_bin": resolved,
        "bundled": bundled_opencode_path().is_some(),
        "opencode_version": version,
        "default_model": current_default,
        "vision_supported": is_vision_model(&current_default),
        "attach_url": state.config.attach_url,
    }))
}

async fn lmstudio_models_handler(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(resp) = check_auth(&headers, &state.config.api_key) {
        return resp;
    }

    let active_model = state.active_model.read().unwrap().clone();
    let list = list_opencode_models(&state.config.opencode_bin)
        .await
        .unwrap_or_else(|_| vec![active_model.clone()]);

    let data: Vec<Value> = list
        .into_iter()
        .map(|id| {
            let vision = is_vision_model(&id);
            json!({
                "id": id,
                "object": "model",
                "type": if vision { "vlm" } else { "llm" },
                "publisher": "opencode",
                "arch": "opencode",
                "compatibility_type": "openai",
                "quantization": "cloud",
                "state": "loaded",
                "max_context_length": 131072,
                "loaded_context_length": 131072,
                "capabilities": if vision { json!(["tool_use", "vision"]) } else { json!(["tool_use"]) }
            })
        })
        .collect();

    Json(json!({ "object": "list", "data": data })).into_response()
}

async fn models_handler(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(resp) = check_auth(&headers, &state.config.api_key) {
        return resp;
    }

    let now = unix_ts();
    let fallback_model = state.active_model.read().unwrap().clone();
    let list = list_opencode_models(&state.config.opencode_bin)
        .await
        .unwrap_or_else(|_| vec![fallback_model]);

    let data: Vec<Value> = list
        .into_iter()
        .map(|id| {
            let vision = is_vision_model(&id);
            json!({
                "id": id,
                "object": "model",
                "created": now,
                "owned_by": "opencode-local",
                "vision": vision
            })
        })
        .collect();

    Json(json!({ "object": "list", "data": data })).into_response()
}

async fn simple_chat_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<SimpleChatRequest>,
) -> Response {
    if let Err(resp) = check_auth(&headers, &state.config.api_key) {
        return resp;
    }

    let prompt = req.prompt.trim();
    if prompt.is_empty() {
        return error_response(
            StatusCode::BAD_REQUEST,
            "prompt không được rỗng",
            "invalid_request",
        );
    }

    let model = req
        .model
        .filter(|m| !m.trim().is_empty())
        .unwrap_or_else(|| state.active_model.read().unwrap().clone());

    if !req.images.is_empty() && !is_vision_model(&model) {
        return error_response(
            StatusCode::BAD_REQUEST,
            format!("Model '{model}' không hỗ trợ input ảnh. Hãy chọn model có nhãn VISION (vd: opencode/deepseek-v4.1-flash-free, opencode/nemotron-3.5-super-vl-free)."),
            "unsupported_modality",
        );
    }

    state.logs.push(format!(
        "POST /chat -> model={model} images={}",
        req.images.len()
    ));
    let start = Instant::now();

    match invoke_opencode(&state.config, &state.semaphore, &model, prompt, &req.images).await {
        Ok(reply) => {
            let ms = start.elapsed().as_millis();
            state.logs.push(format!("POST /chat OK ({ms} ms)"));
            state.history.push(RequestRecord {
                id: Uuid::new_v4().simple().to_string()[..8].to_string(),
                time: short_time(),
                endpoint: "POST /chat".to_string(),
                model: model.clone(),
                ok: true,
                duration_ms: ms,
                files_count: req.images.len(),
                prompt_preview: truncate_str(prompt, 240),
                reply_preview: truncate_str(&reply, 2000),
            });
            Json(SimpleChatResponse {
                model,
                reply,
                duration_ms: ms,
            })
            .into_response()
        }
        Err(e) => {
            let ms = start.elapsed().as_millis();
            state.logs.push(format!("POST /chat ERR: {e}"));
            state.history.push(RequestRecord {
                id: Uuid::new_v4().simple().to_string()[..8].to_string(),
                time: short_time(),
                endpoint: "POST /chat".to_string(),
                model,
                ok: false,
                duration_ms: ms,
                files_count: req.images.len(),
                prompt_preview: truncate_str(prompt, 240),
                reply_preview: e.clone(),
            });
            error_response(StatusCode::BAD_GATEWAY, e, "opencode_error")
        }
    }
}

async fn multipart_chat_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Response {
    if let Err(resp) = check_auth(&headers, &state.config.api_key) {
        return resp;
    }

    if let Err(e) = fs::create_dir_all(&state.config.workdir) {
        return error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Không tạo được thư mục sandbox: {e}"),
            "server_error",
        );
    }

    let mut prompt = String::new();
    let mut model_opt: Option<String> = None;
    let mut uploaded_paths: Vec<PathBuf> = Vec::new();

    while let Ok(Some(field)) = multipart.next_field().await {
        let name = field.name().unwrap_or("").to_lowercase();
        let file_name = field.file_name().map(|s| s.to_string());

        if let Some(orig_name) = file_name {
            // File upload field (files, file, image, images, attachment...)
            let bytes = match field.bytes().await {
                Ok(b) => b,
                Err(e) => {
                    for p in &uploaded_paths {
                        let _ = fs::remove_file(p);
                    }
                    return error_response(
                        StatusCode::BAD_REQUEST,
                        format!("Lỗi đọc file '{orig_name}': {e}"),
                        "invalid_request",
                    );
                }
            };
            if bytes.is_empty() {
                continue;
            }
            let ext = PathBuf::from(&orig_name)
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| {
                    s.chars()
                        .filter(|c| c.is_ascii_alphanumeric())
                        .collect::<String>()
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "bin".to_string());

            let tmp_path = state
                .config
                .workdir
                .join(format!("upload_{}.{}", Uuid::new_v4(), ext));
            if let Err(e) = fs::write(&tmp_path, &bytes) {
                for p in &uploaded_paths {
                    let _ = fs::remove_file(p);
                }
                return error_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("Không lưu được file tạm: {e}"),
                    "server_error",
                );
            }
            uploaded_paths.push(tmp_path);
        } else {
            let text = field.text().await.unwrap_or_default();
            match name.as_str() {
                "prompt" | "message" | "text" => prompt = text,
                "model" => {
                    if !text.trim().is_empty() {
                        model_opt = Some(text.trim().to_string());
                    }
                }
                _ => {}
            }
        }
    }

    let prompt_trimmed = prompt.trim();
    if prompt_trimmed.is_empty() {
        for p in &uploaded_paths {
            let _ = fs::remove_file(p);
        }
        return error_response(
            StatusCode::BAD_REQUEST,
            "Thiếu trường 'prompt' trong form-data",
            "invalid_request",
        );
    }

    let model = model_opt.unwrap_or_else(|| state.active_model.read().unwrap().clone());
    if !uploaded_paths.is_empty() && !is_vision_model(&model) {
        for p in &uploaded_paths {
            let _ = fs::remove_file(p);
        }
        return error_response(
            StatusCode::BAD_REQUEST,
            format!("Model '{model}' không hỗ trợ input ảnh/file Vision. Hãy chọn model có nhãn VISION (vd: opencode/deepseek-v4.1-flash-free, opencode/nemotron-3.5-super-vl-free)."),
            "unsupported_modality",
        );
    }
    let file_strings: Vec<String> = uploaded_paths
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();

    state.logs.push(format!(
        "POST /chat/upload (form-data) -> model={model} files={}",
        file_strings.len()
    ));
    let start = Instant::now();

    let result = invoke_opencode(
        &state.config,
        &state.semaphore,
        &model,
        prompt_trimmed,
        &file_strings,
    )
    .await;

    // Dọn toàn bộ file upload tạm sau khi OpenCode xử lý xong
    for p in &uploaded_paths {
        let _ = fs::remove_file(p);
    }

    match result {
        Ok(reply) => {
            let ms = start.elapsed().as_millis();
            state.logs.push(format!("POST /chat/upload OK ({ms} ms)"));
            state.history.push(RequestRecord {
                id: Uuid::new_v4().simple().to_string()[..8].to_string(),
                time: short_time(),
                endpoint: "POST /chat/upload".to_string(),
                model: model.clone(),
                ok: true,
                duration_ms: ms,
                files_count: file_strings.len(),
                prompt_preview: truncate_str(prompt_trimmed, 240),
                reply_preview: truncate_str(&reply, 2000),
            });
            Json(json!({
                "model": model,
                "files_count": file_strings.len(),
                "reply": reply,
                "duration_ms": ms
            }))
            .into_response()
        }
        Err(e) => {
            let ms = start.elapsed().as_millis();
            state.logs.push(format!("POST /chat/upload ERR: {e}"));
            state.history.push(RequestRecord {
                id: Uuid::new_v4().simple().to_string()[..8].to_string(),
                time: short_time(),
                endpoint: "POST /chat/upload".to_string(),
                model,
                ok: false,
                duration_ms: ms,
                files_count: file_strings.len(),
                prompt_preview: truncate_str(prompt_trimmed, 240),
                reply_preview: e.clone(),
            });
            error_response(StatusCode::BAD_GATEWAY, e, "opencode_error")
        }
    }
}

async fn mcp_jsonrpc_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if let Err(resp) = check_auth(&headers, &state.config.api_key) {
        return resp;
    }

    let id = body.get("id").cloned().unwrap_or(Value::Null);
    let method = body.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let params = body.get("params").cloned().unwrap_or_else(|| json!({}));

    state.logs.push(format!("POST /mcp -> method={method}"));

    match method {
        "initialize" => Json(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "protocolVersion": "2024-11-05",
                "capabilities": {
                    "tools": {}
                },
                "serverInfo": {
                    "name": "opencode-local-bridge",
                    "version": "0.9.0"
                }
            }
        }))
        .into_response(),

        "notifications/initialized" | "ping" => Json(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {}
        }))
        .into_response(),

        "tools/list" => {
            let active = state.active_model.read().unwrap().clone();
            let mut tools = vec![
                json!({
                    "name": "opencode_chat",
                    "description": format!("Gửi câu hỏi hoặc yêu cầu viết code tới OpenCode Local Bridge (mặc định: {active})."),
                    "inputSchema": {
                        "type": "object",
                        "required": ["prompt"],
                        "properties": {
                            "prompt": { "type": "string", "description": "Nội dung yêu cầu" },
                            "model": { "type": "string", "description": "Tùy chọn: Model ID cụ thể" }
                        }
                    }
                }),
                json!({
                    "name": "opencode_list_models",
                    "description": "Liệt kê toàn bộ danh sách model đang khả dụng trên OpenCode.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {}
                    }
                }),
            ];

            if is_vision_model(&active) {
                tools.push(json!({
                    "name": "opencode_analyze_files",
                    "description": "Phân tích 1 hoặc nhiều file ảnh (.png, .jpg, .webp) hoặc PDF bằng model Vision.",
                    "inputSchema": {
                        "type": "object",
                        "required": ["prompt", "files"],
                        "properties": {
                            "prompt": { "type": "string", "description": "Câu hỏi về các ảnh/file" },
                            "files": {
                                "type": "array",
                                "items": { "type": "string" },
                                "description": "Danh sách đường dẫn file local hoặc chuỗi data:image/...;base64,..."
                            },
                            "model": { "type": "string", "description": "Tùy chọn: Model Vision ID" }
                        }
                    }
                }));
            }

            Json(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "tools": tools }
            }))
            .into_response()
        }

        "tools/call" => {
            let tool_name = params.get("name").and_then(|n| n.as_str()).unwrap_or("");
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));

            match tool_name {
                "opencode_list_models" => {
                    let list = list_opencode_models(&state.config.opencode_bin)
                        .await
                        .unwrap_or_else(|_| vec![state.active_model.read().unwrap().clone()]);
                    Json(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "content": [{ "type": "text", "text": list.join("\n") }]
                        }
                    }))
                    .into_response()
                }
                "opencode_chat" => {
                    let prompt = args
                        .get("prompt")
                        .and_then(|p| p.as_str())
                        .unwrap_or("")
                        .trim();
                    if prompt.is_empty() {
                        return Json(json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": { "code": -32602, "message": "Missing required argument: prompt" }
                        }))
                        .into_response();
                    }
                    let model = args
                        .get("model")
                        .and_then(|m| m.as_str())
                        .filter(|s| !s.trim().is_empty())
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| state.active_model.read().unwrap().clone());

                    match invoke_opencode(&state.config, &state.semaphore, &model, prompt, &[])
                        .await
                    {
                        Ok(reply) => Json(json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "content": [{ "type": "text", "text": reply }]
                            }
                        }))
                        .into_response(),
                        Err(e) => Json(json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "isError": true,
                                "content": [{ "type": "text", "text": e }]
                            }
                        }))
                        .into_response(),
                    }
                }
                "opencode_analyze_files" => {
                    let prompt = args
                        .get("prompt")
                        .and_then(|p| p.as_str())
                        .unwrap_or("")
                        .trim();
                    let files: Vec<String> = args
                        .get("files")
                        .and_then(|f| f.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                                .collect()
                        })
                        .unwrap_or_default();
                    let model = args
                        .get("model")
                        .and_then(|m| m.as_str())
                        .filter(|s| !s.trim().is_empty())
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| state.active_model.read().unwrap().clone());

                    if !is_vision_model(&model) {
                        return Json(json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "isError": true,
                                "content": [{ "type": "text", "text": format!("Model '{model}' không hỗ trợ Vision/Ảnh.") }]
                            }
                        }))
                        .into_response();
                    }

                    match invoke_opencode(&state.config, &state.semaphore, &model, prompt, &files)
                        .await
                    {
                        Ok(reply) => Json(json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "content": [{ "type": "text", "text": reply }]
                            }
                        }))
                        .into_response(),
                        Err(e) => Json(json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "isError": true,
                                "content": [{ "type": "text", "text": e }]
                            }
                        }))
                        .into_response(),
                    }
                }
                _ => Json(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": -32601, "message": format!("Unknown MCP tool: {tool_name}") }
                }))
                .into_response(),
            }
        }

        _ => Json(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32601, "message": format!("Method not found: {method}") }
        }))
        .into_response(),
    }
}

async fn openai_chat_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<OpenAIChatRequest>,
) -> Response {
    if let Err(resp) = check_auth(&headers, &state.config.api_key) {
        return resp;
    }

    if req.messages.is_empty() {
        return error_response(
            StatusCode::BAD_REQUEST,
            "messages không được rỗng",
            "invalid_request_error",
        );
    }

    let model = req
        .model
        .filter(|m| !m.trim().is_empty())
        .unwrap_or_else(|| state.active_model.read().unwrap().clone());

    let (base_prompt, images) = extract_openai_prompt_and_images(&req.messages);
    if !images.is_empty() && !is_vision_model(&model) {
        return error_response(
            StatusCode::BAD_REQUEST,
            format!("Model '{model}' không hỗ trợ input ảnh. Hãy chọn model có nhãn VISION."),
            "unsupported_modality",
        );
    }

    let has_tools = req.tools.as_ref().map(|t| !t.is_empty()).unwrap_or(false)
        && req.tool_choice.as_ref().and_then(|v| v.as_str()) != Some("none");

    let final_prompt = if has_tools {
        build_tool_calling_prompt(&base_prompt, req.tools.as_ref().unwrap(), &req.tool_choice)
    } else {
        base_prompt
    };

    state.logs.push(format!(
        "POST /v1/chat/completions -> model={model} images={} tools={} stream={}",
        images.len(),
        req.tools.as_ref().map(|t| t.len()).unwrap_or(0),
        req.stream
    ));
    let start = Instant::now();

    // Real-time Token-by-Token SSE Streaming trực tiếp qua HTTP/SSE của Warm Daemon `opencode serve`
    // (hỗ trợ cả chế độ Agent có `tools` nhờ smart lookahead `<tool_calls>`)
    if req.stream && images.is_empty() {
        if let (Some(daemon_url), Some(daemon_pw)) = (
            state.config.attach_url.clone(),
            state.config.daemon_password.clone(),
        ) {
            return stream_via_opencode_serve(
                state,
                daemon_url,
                daemon_pw,
                model,
                final_prompt,
                has_tools,
                start,
            )
            .await;
        }
        if !has_tools {
            return stream_openai_realtime(state, model, final_prompt, images, start).await;
        }
    }

    let reply = match invoke_opencode(
        &state.config,
        &state.semaphore,
        &model,
        &final_prompt,
        &images,
    )
    .await
    {
        Ok(text) => {
            let ms = start.elapsed().as_millis();
            state
                .logs
                .push(format!("POST /v1/chat/completions OK ({ms} ms)"));
            state.history.push(RequestRecord {
                id: Uuid::new_v4().simple().to_string()[..8].to_string(),
                time: short_time(),
                endpoint: "POST /v1/chat/completions".to_string(),
                model: model.clone(),
                ok: true,
                duration_ms: ms,
                files_count: images.len(),
                prompt_preview: truncate_str(&final_prompt, 240),
                reply_preview: truncate_str(&text, 2000),
            });
            text
        }
        Err(e) => {
            let ms = start.elapsed().as_millis();
            state
                .logs
                .push(format!("POST /v1/chat/completions ERR: {e}"));
            state.history.push(RequestRecord {
                id: Uuid::new_v4().simple().to_string()[..8].to_string(),
                time: short_time(),
                endpoint: "POST /v1/chat/completions".to_string(),
                model,
                ok: false,
                duration_ms: ms,
                files_count: images.len(),
                prompt_preview: truncate_str(&final_prompt, 240),
                reply_preview: e.clone(),
            });
            return error_response(StatusCode::BAD_GATEWAY, e, "opencode_error");
        }
    };

    let id = format!("chatcmpl-{}", Uuid::new_v4());
    let created = unix_ts();
    let parsed_calls = if has_tools {
        parse_tool_calls_from_reply(&reply)
    } else {
        None
    };

    if let Some(calls) = parsed_calls {
        let openai_tool_calls: Vec<Value> = calls
            .into_iter()
            .enumerate()
            .map(|(idx, c)| {
                let args_str = if c.arguments.is_string() {
                    c.arguments.as_str().unwrap_or("{}").to_string()
                } else {
                    c.arguments.to_string()
                };
                json!({
                    "index": idx,
                    "id": format!("call_{}", &Uuid::new_v4().simple().to_string()[..16]),
                    "type": "function",
                    "function": {
                        "name": c.name,
                        "arguments": args_str
                    }
                })
            })
            .collect();

        if req.stream {
            let chunk1 = json!({
                "id": id,
                "object": "chat.completion.chunk",
                "created": created,
                "model": model,
                "choices": [{
                    "index": 0,
                    "delta": {
                        "role": "assistant",
                        "content": Value::Null,
                        "tool_calls": openai_tool_calls
                    },
                    "finish_reason": Value::Null
                }]
            });
            let chunk2 = json!({
                "id": id,
                "object": "chat.completion.chunk",
                "created": created,
                "model": model,
                "choices": [{
                    "index": 0,
                    "delta": {},
                    "finish_reason": "tool_calls"
                }]
            });
            let events = vec![
                Ok::<Event, Infallible>(Event::default().data(chunk1.to_string())),
                Ok(Event::default().data(chunk2.to_string())),
                Ok(Event::default().data("[DONE]")),
            ];
            return Sse::new(tokio_stream::iter(events))
                .keep_alive(KeepAlive::default())
                .into_response();
        }

        return Json(json!({
            "id": id,
            "object": "chat.completion",
            "created": created,
            "model": model,
            "choices": [{
                "index": 0,
                "message": {
                    "role": "assistant",
                    "content": Value::Null,
                    "tool_calls": openai_tool_calls
                },
                "finish_reason": "tool_calls"
            }],
            "usage": {
                "prompt_tokens": 0,
                "completion_tokens": 0,
                "total_tokens": 0
            }
        }))
        .into_response();
    }

    if req.stream {
        let chunk1 = json!({
            "id": id,
            "object": "chat.completion.chunk",
            "created": created,
            "model": model,
            "choices": [{
                "index": 0,
                "delta": { "role": "assistant", "content": reply },
                "finish_reason": Value::Null
            }]
        });
        let chunk2 = json!({
            "id": id,
            "object": "chat.completion.chunk",
            "created": created,
            "model": model,
            "choices": [{
                "index": 0,
                "delta": {},
                "finish_reason": "stop"
            }]
        });

        let events = vec![
            Ok::<Event, Infallible>(Event::default().data(chunk1.to_string())),
            Ok(Event::default().data(chunk2.to_string())),
            Ok(Event::default().data("[DONE]")),
        ];
        return Sse::new(tokio_stream::iter(events))
            .keep_alive(KeepAlive::default())
            .into_response();
    }

    Json(json!({
        "id": id,
        "object": "chat.completion",
        "created": created,
        "model": model,
        "choices": [{
            "index": 0,
            "message": {
                "role": "assistant",
                "content": reply
            },
            "finish_reason": "stop"
        }],
        "usage": {
            "prompt_tokens": 0,
            "completion_tokens": 0,
            "total_tokens": 0
        }
    }))
    .into_response()
}

fn build_tool_calling_prompt(
    base_prompt: &str,
    tools: &[Value],
    tool_choice: &Option<Value>,
) -> String {
    let tools_json = serde_json::to_string_pretty(tools).unwrap_or_else(|_| "[]".to_string());
    let choice_hint = match tool_choice {
        Some(Value::String(s)) if s == "required" => {
            "You MUST call at least one of the provided tools."
        }
        Some(Value::Object(obj)) => {
            if let Some(name) = obj
                .get("function")
                .and_then(|f| f.get("name"))
                .and_then(|n| n.as_str())
            {
                return format!(
                    "You MUST call the tool named '{name}'. Respond ONLY with:\n<tool_calls>[{{\"name\":\"{name}\",\"arguments\":{{...}}}}]</tool_calls>\n\nAvailable tools:\n{tools_json}\n\nConversation:\n{base_prompt}"
                );
            }
            "Call a tool only if needed; otherwise answer directly."
        }
        _ => "Call a tool only if needed; otherwise answer directly.",
    };

    format!(
        "You have access to the following external function tools (JSON Schema):\n{tools_json}\n\nINSTRUCTIONS FOR TOOL CALLING:\n- IMPORTANT: Do NOT invoke your own built-in/internal tools (such as bash, read, write, edit, glob, grep). Only use the external function tools defined above.\n- {choice_hint}\n- If you decide to call one or more external tools, respond ONLY with a single XML-wrapped JSON array and NO extra prose:\n<tool_calls>[{{\"name\":\"tool_name\",\"arguments\":{{\"param\":\"value\"}}}}]</tool_calls>\n- If you do NOT need to call any tool, answer normally without <tool_calls> tags.\n\nConversation:\n{base_prompt}"
    )
}

fn parse_tool_calls_from_reply(reply: &str) -> Option<Vec<ParsedToolCall>> {
    let start = reply.find("<tool_calls>")?;
    let after = &reply[start + "<tool_calls>".len()..];
    let end = after.find("</tool_calls>")?;
    let json_str = after[..end].trim();
    let calls: Vec<ParsedToolCall> = serde_json::from_str(json_str).ok()?;
    if calls.is_empty() {
        None
    } else {
        Some(calls)
    }
}

fn extract_openai_prompt_and_images(messages: &[OpenAIMessage]) -> (String, Vec<String>) {
    let mut images = Vec::new();

    if messages.len() == 1 {
        let text = extract_content_and_images(&messages[0].content, &mut images);
        return (text, images);
    }

    let mut out = String::new();
    for msg in messages {
        let text = extract_content_and_images(&msg.content, &mut images);
        if msg.role.eq_ignore_ascii_case("tool") {
            let call_id = msg.tool_call_id.as_deref().unwrap_or("unknown");
            let name = msg.name.as_deref().unwrap_or("tool");
            out.push_str(&format!("[TOOL RESULT {name} (id={call_id})]:\n{text}\n\n"));
            continue;
        }
        if let Some(calls) = &msg.tool_calls {
            if !calls.is_empty() {
                let calls_str = serde_json::to_string(calls).unwrap_or_default();
                out.push_str(&format!("[ASSISTANT TOOL_CALLS]:\n{calls_str}\n\n"));
            }
        }
        if text.is_empty() {
            continue;
        }
        out.push_str(&format!("[{}]:\n{}\n\n", msg.role.to_uppercase(), text));
    }
    (out.trim().to_string(), images)
}

fn extract_content_and_images(val: &Value, images: &mut Vec<String>) -> String {
    match val {
        Value::String(s) => s.clone(),
        Value::Array(items) => {
            let mut texts = Vec::new();
            for item in items {
                match item.get("type").and_then(|t| t.as_str()) {
                    Some("text") => {
                        if let Some(t) = item.get("text").and_then(|t| t.as_str()) {
                            texts.push(t.to_string());
                        }
                    }
                    Some("image_url") => {
                        if let Some(url) = item.get("image_url").and_then(|u| {
                            u.get("url").and_then(|s| s.as_str()).or_else(|| u.as_str())
                        }) {
                            images.push(url.to_string());
                        }
                    }
                    _ => {}
                }
            }
            texts.join("\n")
        }
        _ => val.to_string(),
    }
}

fn parse_opencode_output(raw: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
            if let Some(text) = v
                .get("part")
                .and_then(|p| p.get("text"))
                .and_then(|t| t.as_str())
            {
                parts.push(text.to_string());
            } else if let Some(text) = v.get("text").and_then(|t| t.as_str()) {
                parts.push(text.to_string());
            } else if let Some(text) = v.get("content").and_then(|t| t.as_str()) {
                parts.push(text.to_string());
            }
        }
    }

    if !parts.is_empty() {
        parts.join("")
    } else {
        raw.trim().to_string()
    }
}

fn unix_ts() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn short_time() -> String {
    let secs = unix_ts() % 86400;
    let h = (secs / 3600 + 7) % 24;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    let mut out: String = s.chars().take(max_chars).collect();
    if s.chars().count() > max_chars {
        out.push_str("...");
    }
    out
}

/// Real-time Token-by-Token SSE Streaming gọi trực tiếp HTTP + `/api/event` SSE của `opencode serve`.
/// Hỗ trợ cả Agent mode (`has_tools == true`) bằng smart lookahead 14 ký tự đầu để phát hiện `<tool_calls>`.
async fn stream_via_opencode_serve(
    state: AppState,
    daemon_url: String,
    daemon_pw: String,
    model: String,
    prompt: String,
    has_tools: bool,
    start: Instant,
) -> Response {
    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(128);
    let id = format!("chatcmpl-{}", Uuid::new_v4());
    let created = unix_ts();

    tokio::spawn(async move {
        let _permit = match state.semaphore.acquire().await {
            Ok(p) => p,
            Err(_) => return,
        };

        let client = reqwest::Client::new();
        let base = daemon_url.trim_end_matches('/');

        // 1. Mở sẵn SSE stream `/api/event` trước khi gửi prompt để không lỡ token đầu tiên
        let sse_resp = match client
            .get(format!("{base}/api/event"))
            .basic_auth("opencode", Some(&daemon_pw))
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => r,
            Ok(r) => {
                let msg = format!("Warm Daemon /api/event trả lỗi {}", r.status());
                state.logs.push(format!("SSE ERR: {msg}"));
                let _ = tx.send(Ok(Event::default().data("[DONE]"))).await;
                return;
            }
            Err(e) => {
                let msg = format!("Không kết nối được Warm Daemon /api/event: {e}");
                state.logs.push(format!("SSE ERR: {msg}"));
                let _ = tx.send(Ok(Event::default().data("[DONE]"))).await;
                return;
            }
        };

        // 2. Tạo session mới trên Warm Daemon
        let session_id = match client
            .post(format!("{base}/api/session"))
            .basic_auth("opencode", Some(&daemon_pw))
            .json(&json!({}))
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => {
                let body = r.text().await.unwrap_or_default();
                serde_json::from_str::<Value>(&body)
                    .ok()
                    .and_then(|v| {
                        v.get("data")
                            .and_then(|d| d.get("id"))
                            .and_then(|x| x.as_str())
                            .map(|s| s.to_string())
                    })
                    .unwrap_or_default()
            }
            _ => String::new(),
        };

        if session_id.is_empty() {
            state
                .logs
                .push("SSE ERR: Không tạo được session trên opencode serve");
            let _ = tx.send(Ok(Event::default().data("[DONE]"))).await;
            return;
        }

        // 3. Gán đúng model cho session
        let (provider_id, model_id) = match model.split_once('/') {
            Some((p, m)) => (p.to_string(), m.to_string()),
            None => ("opencode".to_string(), model.clone()),
        };
        let _ = client
            .post(format!("{base}/api/session/{session_id}/model"))
            .basic_auth("opencode", Some(&daemon_pw))
            .json(&json!({
                "model": {
                    "providerID": provider_id,
                    "modelID": model_id
                }
            }))
            .send()
            .await;

        // 4. Gửi prompt bất đồng bộ vào session
        let prompt_res = client
            .post(format!("{base}/api/session/{session_id}/prompt"))
            .basic_auth("opencode", Some(&daemon_pw))
            .json(&json!({ "text": prompt }))
            .send()
            .await;

        if let Err(e) = prompt_res {
            state.logs.push(format!("SSE ERR gửi prompt: {e}"));
            let _ = tx.send(Ok(Event::default().data("[DONE]"))).await;
            return;
        }

        // 5. Đọc SSE real-time từng token cho đúng `session_id`
        let mut byte_stream = sse_resp.bytes_stream();
        let mut line_buf = String::new();
        let mut full_reply = String::new();
        let mut sent_role = false;

        // Smart lookahead cho chế độ Agent có `tools`:
        // - Nếu chưa chắc là `<tool_calls>`, đệm tối đa 14 ký tự đầu.
        // - Ngay khi thấy không bắt đầu bằng `<`, xả buffer và stream từng token real-time!
        let mut buffering_tools = has_tools;
        let mut pending_buf = String::new();
        let mut ok_finished = false;

        let deadline =
            tokio::time::Instant::now() + Duration::from_secs(state.config.timeout_secs.max(30));

        'outer: loop {
            let next_chunk = tokio::time::timeout_at(deadline, byte_stream.next()).await;
            let Some(chunk_res) = (match next_chunk {
                Ok(v) => v,
                Err(_) => {
                    state
                        .logs
                        .push("SSE ERR: Timeout chờ token từ opencode serve");
                    break 'outer;
                }
            }) else {
                break 'outer;
            };

            let Ok(bytes) = chunk_res else {
                break 'outer;
            };
            line_buf.push_str(&String::from_utf8_lossy(&bytes));

            while let Some(pos) = line_buf.find('\n') {
                let raw_line = line_buf[..pos].trim_end_matches('\r').to_string();
                line_buf.drain(..=pos);

                let Some(json_str) = raw_line.strip_prefix("data:").map(|s| s.trim()) else {
                    continue;
                };
                if json_str.is_empty() {
                    continue;
                }
                let Ok(evt) = serde_json::from_str::<Value>(json_str) else {
                    continue;
                };
                let evt_type = evt.get("type").and_then(|t| t.as_str()).unwrap_or("");
                let evt_sid = evt
                    .get("data")
                    .and_then(|d| d.get("sessionID"))
                    .and_then(|s| s.as_str())
                    .unwrap_or("");
                if evt_sid != session_id {
                    continue;
                }

                match evt_type {
                    "session.text.delta" => {
                        let delta_text = evt
                            .get("data")
                            .and_then(|d| d.get("delta"))
                            .and_then(|s| s.as_str())
                            .unwrap_or("");
                        if delta_text.is_empty() {
                            continue;
                        }
                        full_reply.push_str(delta_text);

                        if buffering_tools {
                            pending_buf.push_str(delta_text);
                            let trimmed = pending_buf.trim_start();
                            if !trimmed.is_empty() {
                                let could_be_tool = "<tool_calls>".starts_with(trimmed)
                                    || trimmed.starts_with("<tool_calls>");
                                if !could_be_tool {
                                    // Chắc chắn là trả lời chữ thường -> xả buffer & stream real-time luôn!
                                    buffering_tools = false;
                                    let to_send = std::mem::take(&mut pending_buf);
                                    let delta_obj = if !sent_role {
                                        sent_role = true;
                                        json!({ "role": "assistant", "content": to_send })
                                    } else {
                                        json!({ "content": to_send })
                                    };
                                    let chunk = json!({
                                        "id": id,
                                        "object": "chat.completion.chunk",
                                        "created": created,
                                        "model": model,
                                        "choices": [{
                                            "index": 0,
                                            "delta": delta_obj,
                                            "finish_reason": Value::Null
                                        }]
                                    });
                                    if tx
                                        .send(Ok(Event::default().data(chunk.to_string())))
                                        .await
                                        .is_err()
                                    {
                                        break 'outer;
                                    }
                                }
                            }
                        } else {
                            let delta_obj = if !sent_role {
                                sent_role = true;
                                json!({ "role": "assistant", "content": delta_text })
                            } else {
                                json!({ "content": delta_text })
                            };
                            let chunk = json!({
                                "id": id,
                                "object": "chat.completion.chunk",
                                "created": created,
                                "model": model,
                                "choices": [{
                                    "index": 0,
                                    "delta": delta_obj,
                                    "finish_reason": Value::Null
                                }]
                            });
                            if tx
                                .send(Ok(Event::default().data(chunk.to_string())))
                                .await
                                .is_err()
                            {
                                break 'outer;
                            }
                        }
                    }
                    "session.step.ended" => {
                        let finish = evt
                            .get("data")
                            .and_then(|d| d.get("finish"))
                            .and_then(|s| s.as_str())
                            .unwrap_or("stop");
                        if finish != "tool-calls" && finish != "tool_calls" {
                            ok_finished = true;
                            break 'outer;
                        }
                    }
                    "session.idle" => {
                        if !full_reply.is_empty() {
                            ok_finished = true;
                            break 'outer;
                        }
                    }
                    "session.error" => {
                        let err_msg = evt
                            .get("data")
                            .map(|d| d.to_string())
                            .unwrap_or_else(|| "OpenCode session error".to_string());
                        state.logs.push(format!("SSE ERR: {err_msg}"));
                        break 'outer;
                    }
                    _ => {}
                }
            }
        }

        // Kết thúc: xử lý nếu còn nằm trong buffer `<tool_calls>` hoặc kết thúc bình thường
        let mut finish_reason = "stop";
        if buffering_tools && !pending_buf.is_empty() {
            if let Some(calls) = parse_tool_calls_from_reply(&pending_buf) {
                finish_reason = "tool_calls";
                let openai_tool_calls: Vec<Value> = calls
                    .into_iter()
                    .enumerate()
                    .map(|(idx, c)| {
                        let args_str = if c.arguments.is_string() {
                            c.arguments.as_str().unwrap_or("{}").to_string()
                        } else {
                            c.arguments.to_string()
                        };
                        json!({
                            "index": idx,
                            "id": format!("call_{}", &Uuid::new_v4().simple().to_string()[..16]),
                            "type": "function",
                            "function": {
                                "name": c.name,
                                "arguments": args_str
                            }
                        })
                    })
                    .collect();
                let tc_chunk = json!({
                    "id": id,
                    "object": "chat.completion.chunk",
                    "created": created,
                    "model": model,
                    "choices": [{
                        "index": 0,
                        "delta": {
                            "role": "assistant",
                            "content": Value::Null,
                            "tool_calls": openai_tool_calls
                        },
                        "finish_reason": Value::Null
                    }]
                });
                let _ = tx
                    .send(Ok(Event::default().data(tc_chunk.to_string())))
                    .await;
            } else {
                // Không phải JSON tool_calls hợp lệ -> xả text bình thường
                let delta_obj = if !sent_role {
                    json!({ "role": "assistant", "content": pending_buf })
                } else {
                    json!({ "content": pending_buf })
                };
                let chunk = json!({
                    "id": id,
                    "object": "chat.completion.chunk",
                    "created": created,
                    "model": model,
                    "choices": [{
                        "index": 0,
                        "delta": delta_obj,
                        "finish_reason": Value::Null
                    }]
                });
                let _ = tx.send(Ok(Event::default().data(chunk.to_string()))).await;
            }
        }

        let end_chunk = json!({
            "id": id,
            "object": "chat.completion.chunk",
            "created": created,
            "model": model,
            "choices": [{
                "index": 0,
                "delta": {},
                "finish_reason": finish_reason
            }]
        });
        let _ = tx
            .send(Ok(Event::default().data(end_chunk.to_string())))
            .await;
        let _ = tx.send(Ok(Event::default().data("[DONE]"))).await;

        // Dọn session tạm trên Warm Daemon
        let _ = client
            .delete(format!("{base}/api/session/{session_id}"))
            .basic_auth("opencode", Some(&daemon_pw))
            .send()
            .await;

        let ms = start.elapsed().as_millis();
        state.logs.push(format!(
            "POST /v1/chat/completions (Live SSE) {} ({ms} ms)",
            if ok_finished { "OK" } else { "ERR" }
        ));
        state.history.push(RequestRecord {
            id: Uuid::new_v4().simple().to_string()[..8].to_string(),
            time: short_time(),
            endpoint: "POST /v1/chat/completions (Live SSE)".to_string(),
            model,
            ok: ok_finished,
            duration_ms: ms,
            files_count: 0,
            prompt_preview: truncate_str(&prompt, 240),
            reply_preview: truncate_str(&full_reply, 2000),
        });
    });

    Sse::new(ReceiverStream::new(rx))
        .keep_alive(KeepAlive::default())
        .into_response()
}

/// Real-time SSE Streaming (fallback qua CLI khi không bật Warm Daemon hoặc có ảnh đính kèm).
async fn stream_openai_realtime(
    state: AppState,
    model: String,
    prompt: String,
    raw_images: Vec<String>,
    start: Instant,
) -> Response {
    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);
    let id = format!("chatcmpl-{}", Uuid::new_v4());
    let created = unix_ts();

    tokio::spawn(async move {
        let _permit = match state.semaphore.acquire().await {
            Ok(p) => p,
            Err(_) => return,
        };

        let (mut attach_files, mut temp_files) =
            match prepare_image_files(&state.config.workdir, &raw_images) {
                Ok(pair) => pair,
                Err(e) => {
                    let _ = tx
                        .send(Ok(Event::default().data(json!({ "error": e }).to_string())))
                        .await;
                    let _ = tx.send(Ok(Event::default().data("[DONE]"))).await;
                    return;
                }
            };

        let cli_prompt = if prompt.len() > 12_000 {
            let pf = state
                .config
                .workdir
                .join(format!("prompt_{}.md", Uuid::new_v4()));
            if fs::write(&pf, &prompt).is_ok() {
                attach_files.push(pf.clone());
                temp_files.push(pf);
                "Read the attached prompt markdown file and respond directly to the user's latest request."
                    .to_string()
            } else {
                prompt.clone()
            }
        } else {
            prompt.clone()
        };

        let resolved = resolve_opencode_bin(&state.config.opencode_bin);
        let mut cmd = new_opencode_cmd(&resolved);
        cmd.arg("run")
            .arg("--model")
            .arg(&model)
            .arg("--format")
            .arg("json");
        if let Some(pw) = &state.config.daemon_password {
            cmd.env("OPENCODE_PASSWORD", pw)
                .env("OPENCODE_SERVER_PASSWORD", pw);
        }
        if let Some(url) = &state.config.attach_url {
            if !url.trim().is_empty() {
                cmd.arg("--server").arg(url.trim());
            }
        }
        for fp in &attach_files {
            cmd.arg("--file").arg(fp);
        }
        cmd.arg(&cli_prompt)
            .current_dir(&state.config.workdir)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let msg = format!("Không chạy được OpenCode: {e}");
                state.logs.push(format!("SSE ERR: {msg}"));
                let _ = tx.send(Ok(Event::default().data("[DONE]"))).await;
                for t in temp_files {
                    let _ = fs::remove_file(t);
                }
                return;
            }
        };

        let mut full_reply = String::new();
        let mut sent_role = false;

        if let Some(stdout) = child.stdout.take() {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let text_piece = if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
                    v.get("part")
                        .and_then(|p| p.get("text"))
                        .and_then(|t| t.as_str())
                        .or_else(|| v.get("text").and_then(|t| t.as_str()))
                        .map(|s| s.to_string())
                } else {
                    Some(format!("{trimmed}\n"))
                };

                if let Some(piece) = text_piece {
                    if piece.is_empty() {
                        continue;
                    }
                    full_reply.push_str(&piece);
                    let delta = if !sent_role {
                        sent_role = true;
                        json!({ "role": "assistant", "content": piece })
                    } else {
                        json!({ "content": piece })
                    };
                    let chunk = json!({
                        "id": id,
                        "object": "chat.completion.chunk",
                        "created": created,
                        "model": model,
                        "choices": [{
                            "index": 0,
                            "delta": delta,
                            "finish_reason": Value::Null
                        }]
                    });
                    if tx
                        .send(Ok(Event::default().data(chunk.to_string())))
                        .await
                        .is_err()
                    {
                        let _ = child.start_kill();
                        break;
                    }
                }
            }
        }

        let status = child.wait().await;
        for t in temp_files {
            let _ = fs::remove_file(t);
        }

        let end_chunk = json!({
            "id": id,
            "object": "chat.completion.chunk",
            "created": created,
            "model": model,
            "choices": [{
                "index": 0,
                "delta": {},
                "finish_reason": "stop"
            }]
        });
        let _ = tx
            .send(Ok(Event::default().data(end_chunk.to_string())))
            .await;
        let _ = tx.send(Ok(Event::default().data("[DONE]"))).await;

        let ms = start.elapsed().as_millis();
        let ok = status.map(|s| s.success()).unwrap_or(false);
        state.logs.push(format!(
            "POST /v1/chat/completions (SSE) {} ({ms} ms)",
            if ok { "OK" } else { "ERR" }
        ));
        state.history.push(RequestRecord {
            id: Uuid::new_v4().simple().to_string()[..8].to_string(),
            time: short_time(),
            endpoint: "POST /v1/chat/completions (SSE)".to_string(),
            model,
            ok,
            duration_ms: ms,
            files_count: raw_images.len(),
            prompt_preview: truncate_str(&prompt, 240),
            reply_preview: truncate_str(&full_reply, 2000),
        });
    });

    Sse::new(ReceiverStream::new(rx))
        .keep_alive(KeepAlive::default())
        .into_response()
}
