#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod engine;
mod server;

use config::{load_persisted_config, save_persisted_config, PersistedConfig};
use eframe::egui::{self, Color32, CornerRadius, FontId, Margin, RichText, Stroke, Vec2};
use engine::{download_and_install_opencode, find_existing_opencode, DownloadStatus};
use server::{
    invoke_opencode, is_vision_model, list_opencode_models, load_opencode_mcp_config,
    resolve_opencode_bin, save_opencode_mcp_config, start_server, BridgeConfig, LogBuffer,
    McpServerEntry, RequestHistory, ServerHandle,
};
use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex, RwLock},
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;

const LOGO_PNG: &[u8] = include_bytes!("../assets/logo-ui.png");

// Enterprise Dark Palette
const BG_APP: Color32 = Color32::from_rgb(12, 16, 22);
const BG_SIDEBAR: Color32 = Color32::from_rgb(16, 21, 29);
const BG_CARD: Color32 = Color32::from_rgb(22, 28, 38);
const BG_CODE: Color32 = Color32::from_rgb(9, 12, 17);
const BORDER_SUBTLE: Color32 = Color32::from_rgb(40, 49, 64);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(236, 241, 248);
const TEXT_MUTED: Color32 = Color32::from_rgb(138, 148, 166);
const ACCENT_BLUE: Color32 = Color32::from_rgb(59, 130, 246);
const ACCENT_CYAN: Color32 = Color32::from_rgb(6, 182, 212);
const ACCENT_PURPLE: Color32 = Color32::from_rgb(168, 85, 247);
const ACCENT_GREEN: Color32 = Color32::from_rgb(16, 185, 129);
const ACCENT_RED: Color32 = Color32::from_rgb(239, 68, 68);
const ACCENT_AMBER: Color32 = Color32::from_rgb(245, 158, 11);

#[derive(PartialEq, Clone, Copy)]
enum ActiveTab {
    Gateway,
    Vibecode,
    McpTools,
    Inspector,
    Playground,
    Settings,
    Logs,
}

#[derive(PartialEq, Clone, Copy)]
enum CurlKind {
    FormDataMulti,
    OpenAI,
    ToolCalling,
    VisionOpenAI,
    SimpleChat,
    StreamSSE,
    Health,
}

struct OpenCodeDesktopApp {
    rt: tokio::runtime::Runtime,
    logo_texture: Option<egui::TextureHandle>,
    active_tab: ActiveTab,
    curl_kind: CurlKind,

    // Config
    host: String,
    port_text: String,
    opencode_bin: String,
    default_model: String,
    active_model_shared: Arc<RwLock<String>>,
    attach_url: String,
    workdir: String,
    timeout_text: String,
    api_key: String,
    auto_start_server: bool,
    warm_daemon: bool,

    // Server & Inspector
    server: Option<ServerHandle>,
    logs: LogBuffer,
    history: RequestHistory,
    selected_req_id: Option<String>,

    // Models
    model_search: String,
    only_vision: bool,
    available_models: Arc<Mutex<Vec<String>>>,
    models_loading: Arc<Mutex<bool>>,

    // Playground (multi-file)
    test_prompt: String,
    test_file_input: String,
    test_files: Vec<String>,
    test_reply: Arc<Mutex<String>>,
    test_busy: Arc<Mutex<bool>>,
    test_semaphore: Arc<Semaphore>,

    // Engine auto-download state
    download_status: Arc<Mutex<DownloadStatus>>,

    // MCP servers managed in <workdir>/opencode.json
    mcp_servers: Vec<McpServerEntry>,
    new_mcp_name: String,
    new_mcp_kind: String,
    new_mcp_target: String,

    // Toast feedback
    toast: Option<(String, Instant)>,
}

impl OpenCodeDesktopApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_vietnamese_font(&cc.egui_ctx);
        apply_enterprise_theme(&cc.egui_ctx);
        let logo_texture = load_logo_texture(&cc.egui_ctx);

        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("Không khởi tạo được Tokio runtime");

        let logs = LogBuffer::new();
        let has_engine = find_existing_opencode();
        if let Some(p) = &has_engine {
            logs.push(format!("OpenCode Engine sẵn sàng tại {:?}", p));
        } else {
            logs.push("Chưa có OpenCode Engine trên máy — đang tự động tải lần đầu...");
        }
        logs.push("Sẵn sàng. Chọn model và bấm Start Server để mở port local.");

        let saved = load_persisted_config();
        let active_model_shared = Arc::new(RwLock::new(saved.default_model.clone()));
        let mcp_servers = load_opencode_mcp_config(&PathBuf::from(&saved.workdir));

        let mut app = Self {
            rt,
            logo_texture,
            active_tab: ActiveTab::Gateway,
            curl_kind: CurlKind::FormDataMulti,
            host: saved.host,
            port_text: saved.port.to_string(),
            opencode_bin: saved.opencode_bin,
            default_model: saved.default_model,
            active_model_shared,
            attach_url: saved.attach_url,
            workdir: saved.workdir,
            timeout_text: saved.timeout_secs.to_string(),
            api_key: saved.api_key,
            auto_start_server: saved.auto_start_server,
            warm_daemon: saved.warm_daemon,
            server: None,
            logs,
            history: RequestHistory::new(),
            selected_req_id: None,
            model_search: String::new(),
            only_vision: false,
            available_models: Arc::new(Mutex::new(vec![
                "opencode/deepseek-v4.1-flash-free".to_string(),
                "opencode/nemotron-3.5-super-vl-free".to_string(),
                "opencode/mimo-v2.6-flash-free".to_string(),
                "opencode/muse-ember-1.1-free".to_string(),
            ])),
            models_loading: Arc::new(Mutex::new(false)),
            test_prompt: "Phân tích nội dung và trả lời ngắn gọn bằng tiếng Việt.".to_string(),
            test_file_input: String::new(),
            test_files: Vec::new(),
            test_reply: Arc::new(Mutex::new(String::new())),
            test_busy: Arc::new(Mutex::new(false)),
            test_semaphore: Arc::new(Semaphore::new(1)),
            download_status: Arc::new(Mutex::new(DownloadStatus::default())),
            mcp_servers,
            new_mcp_name: String::new(),
            new_mcp_kind: "local".to_string(),
            new_mcp_target: String::new(),
            toast: None,
        };

        if has_engine.is_some() {
            app.refresh_models(cc.egui_ctx.clone());
            if app.auto_start_server {
                app.toggle_server();
            }
        } else {
            app.trigger_engine_download(cc.egui_ctx.clone());
        }
        app
    }

    fn persist_current_config(&self) {
        let port = self.port_text.trim().parse().unwrap_or(8787);
        let timeout_secs = self.timeout_text.trim().parse().unwrap_or(180);
        save_persisted_config(&PersistedConfig {
            host: self.host.trim().to_string(),
            port,
            opencode_bin: self.opencode_bin.trim().to_string(),
            default_model: self.default_model.trim().to_string(),
            attach_url: self.attach_url.trim().to_string(),
            workdir: self.workdir.trim().to_string(),
            timeout_secs,
            api_key: self.api_key.trim().to_string(),
            auto_start_server: self.auto_start_server,
            warm_daemon: self.warm_daemon,
        });
    }

    fn trigger_engine_download(&self, ctx: egui::Context) {
        {
            let s = self.download_status.lock().unwrap();
            if s.active {
                return;
            }
        }
        let status_arc = self.download_status.clone();
        let logs = self.logs.clone();
        let models_arc = self.available_models.clone();
        let loading_arc = self.models_loading.clone();

        logs.push("Bắt đầu tải OpenCode Engine tự động...");
        self.rt.spawn(async move {
            match download_and_install_opencode(status_arc.clone()).await {
                Ok((path, version)) => {
                    logs.push(format!("✓ Cài xong OpenCode v{version} tại {:?}", path));
                    // Tự động nạp danh sách model ngay sau khi tải xong
                    *loading_arc.lock().unwrap() = true;
                    if let Ok(mut list) = list_opencode_models(&path.to_string_lossy()).await {
                        list.sort_by_key(|m| {
                            let low = m.to_lowercase();
                            if low.contains("deepseek") && low.contains("free") {
                                0
                            } else if low.contains("free") && is_vision_model(m) {
                                1
                            } else if low.contains("free") {
                                2
                            } else if low.contains("deepseek") {
                                3
                            } else {
                                4
                            }
                        });
                        logs.push(format!("Đã nạp {} model từ OpenCode.", list.len()));
                        *models_arc.lock().unwrap() = list;
                    }
                    *loading_arc.lock().unwrap() = false;
                }
                Err(e) => {
                    logs.push(format!("Lỗi tải OpenCode Engine: {e}"));
                    let mut s = status_arc.lock().unwrap();
                    s.active = false;
                    s.error = Some(e);
                }
            }
            ctx.request_repaint();
        });
    }

    fn set_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    fn select_model(&mut self, model: String) {
        self.default_model = model.clone();
        *self.active_model_shared.write().unwrap() = model.clone();
        if !is_vision_model(&model) {
            if matches!(self.curl_kind, CurlKind::FormDataMulti | CurlKind::VisionOpenAI) {
                self.curl_kind = CurlKind::OpenAI;
            }
            self.test_files.clear();
        }
        self.persist_current_config();
        self.logs.push(format!("Đã chọn model: {model}"));
    }

    fn build_config(&self) -> Result<BridgeConfig, String> {
        let port: u16 = self
            .port_text
            .trim()
            .parse()
            .map_err(|_| "Port không hợp lệ (nhập số 1–65535)".to_string())?;
        let timeout_secs: u64 = self.timeout_text.trim().parse().unwrap_or(180);

        Ok(BridgeConfig {
            host: self.host.trim().to_string(),
            port,
            opencode_bin: self.opencode_bin.trim().to_string(),
            default_model: self.default_model.trim().to_string(),
            attach_url: (!self.attach_url.trim().is_empty())
                .then(|| self.attach_url.trim().to_string()),
            warm_daemon: self.warm_daemon,
            workdir: PathBuf::from(self.workdir.trim()),
            timeout_secs,
            max_concurrent: 2,
            api_key: (!self.api_key.trim().is_empty()).then(|| self.api_key.trim().to_string()),
        })
    }

    fn toggle_server(&mut self) {
        if let Some(mut handle) = self.server.take() {
            handle.stop();
            self.set_toast("Đã dừng server");
            return;
        }

        *self.active_model_shared.write().unwrap() = self.default_model.trim().to_string();
        self.persist_current_config();

        match self.build_config() {
            Ok(cfg) => {
                let logs = self.logs.clone();
                let active_model = self.active_model_shared.clone();
                let history = self.history.clone();
                match self
                    .rt
                    .block_on(start_server(cfg, active_model, logs, history))
                {
                    Ok(handle) => {
                        let msg = format!("Đã mở port http://{}", handle.bind_addr);
                        self.server = Some(handle);
                        self.set_toast(msg);
                    }
                    Err(e) => {
                        self.logs.push(format!("Lỗi khởi động server: {e}"));
                        self.set_toast("Không mở được port (xem Logs)");
                    }
                }
            }
            Err(e) => {
                self.logs.push(format!("Lỗi cấu hình: {e}"));
                self.set_toast(e);
            }
        }
    }

    fn refresh_models(&self, ctx: egui::Context) {
        let mut loading = self.models_loading.lock().unwrap();
        if *loading {
            return;
        }
        *loading = true;
        drop(loading);

        let bin = self.opencode_bin.trim().to_string();
        let models_arc = self.available_models.clone();
        let loading_arc = self.models_loading.clone();
        let logs = self.logs.clone();

        logs.push("Đang nạp danh sách model từ OpenCode...");
        self.rt.spawn(async move {
            match list_opencode_models(&bin).await {
                Ok(mut list) => {
                    list.sort_by_key(|m| {
                        let low = m.to_lowercase();
                        if low.contains("deepseek") && low.contains("free") {
                            0
                        } else if low.contains("free") && is_vision_model(m) {
                            1
                        } else if low.contains("free") {
                            2
                        } else if low.contains("deepseek") {
                            3
                        } else {
                            4
                        }
                    });
                    logs.push(format!("Đã nạp {} model từ OpenCode.", list.len()));
                    *models_arc.lock().unwrap() = list;
                }
                Err(e) => {
                    logs.push(e);
                }
            }
            *loading_arc.lock().unwrap() = false;
            ctx.request_repaint();
        });
    }

    fn send_test_prompt(&self, ctx: egui::Context) {
        let mut busy = self.test_busy.lock().unwrap();
        if *busy {
            return;
        }
        let cfg = match self.build_config() {
            Ok(c) => c,
            Err(e) => {
                *self.test_reply.lock().unwrap() = format!("Lỗi cấu hình: {e}");
                return;
            }
        };
        let prompt = self.test_prompt.trim().to_string();
        if prompt.is_empty() {
            return;
        }

        let files = if is_vision_model(&cfg.default_model) {
            self.test_files.clone()
        } else {
            Vec::new()
        };
        *busy = true;
        drop(busy);
        *self.test_reply.lock().unwrap() = "Đang gọi OpenCode...".to_string();

        let reply_arc = self.test_reply.clone();
        let busy_arc = self.test_busy.clone();
        let sem = self.test_semaphore.clone();
        let logs = self.logs.clone();
        let model = cfg.default_model.clone();

        logs.push(format!(
            "Playground -> model={model} files={}",
            files.len()
        ));
        self.rt.spawn(async move {
            let start = Instant::now();
            match invoke_opencode(&cfg, &sem, &model, &prompt, &files).await {
                Ok(reply) => {
                    let ms = start.elapsed().as_millis();
                    logs.push(format!("Playground OK ({ms} ms)"));
                    *reply_arc.lock().unwrap() = format!("{reply}\n\n⏱ Thời gian phản hồi: {ms} ms");
                }
                Err(e) => {
                    logs.push(format!("Playground ERR: {e}"));
                    *reply_arc.lock().unwrap() = format!("LỖI:\n{e}");
                }
            }
            *busy_arc.lock().unwrap() = false;
            ctx.request_repaint();
        });
    }

    fn current_base_url(&self) -> String {
        if let Some(handle) = &self.server {
            format!("http://{}", handle.bind_addr)
        } else {
            format!("http://{}:{}", self.host.trim(), self.port_text.trim())
        }
    }

    fn build_curl_snippet(&self) -> String {
        let base = self.current_base_url();
        let model = self.default_model.trim();
        let auth_line = if !self.api_key.trim().is_empty() {
            format!("  -H \"Authorization: Bearer {}\" \\\n", self.api_key.trim())
        } else {
            String::new()
        };

        match self.curl_kind {
            CurlKind::FormDataMulti => format!(
                "curl -X POST {base}/chat/upload \\\n{auth_line}  -F \"model={model}\" \\\n  -F \"prompt=Phân tích và so sánh các ảnh/file này bằng tiếng Việt\" \\\n  -F \"files=@/duong/dan/anh1.png\" \\\n  -F \"files=@/duong/dan/anh2.jpg\""
            ),
            CurlKind::OpenAI => format!(
                "curl -X POST {base}/v1/chat/completions \\\n  -H \"Content-Type: application/json\" \\\n{auth_line}  -d '{{\n    \"model\": \"{model}\",\n    \"messages\": [\n      {{\"role\": \"user\", \"content\": \"Xin chào, hãy trả lời bằng tiếng Việt\"}}\n    ]\n  }}'"
            ),
            CurlKind::ToolCalling => format!(
                "curl -X POST {base}/v1/chat/completions \\\n  -H \"Content-Type: application/json\" \\\n{auth_line}  -d '{{\n    \"model\": \"{model}\",\n    \"messages\": [{{\"role\": \"user\", \"content\": \"Thời tiết Hà Nội hôm nay thế nào?\"}}],\n    \"tools\": [{{\n      \"type\": \"function\",\n      \"function\": {{\n        \"name\": \"get_weather\",\n        \"description\": \"Lấy thời tiết hiện tại theo thành phố\",\n        \"parameters\": {{\n          \"type\": \"object\",\n          \"properties\": {{\"city\": {{\"type\": \"string\"}}}},\n          \"required\": [\"city\"]\n        }}\n      }}\n    }}]\n  }}'"
            ),
            CurlKind::VisionOpenAI => format!(
                "curl -X POST {base}/v1/chat/completions \\\n  -H \"Content-Type: application/json\" \\\n{auth_line}  -d '{{\n    \"model\": \"{model}\",\n    \"messages\": [\n      {{\n        \"role\": \"user\",\n        \"content\": [\n          {{\"type\": \"text\", \"text\": \"Mô tả ảnh này bằng tiếng Việt\"}},\n          {{\"type\": \"image_url\", \"image_url\": {{\"url\": \"data:image/png;base64,<BASE64_DATA>\"}}}}\n        ]\n      }}\n    ]\n  }}'"
            ),
            CurlKind::SimpleChat => format!(
                "curl -X POST {base}/chat \\\n  -H \"Content-Type: application/json\" \\\n{auth_line}  -d '{{\n    \"model\": \"{model}\",\n    \"prompt\": \"Xin chào, hãy trả lời bằng tiếng Việt\"\n  }}'"
            ),
            CurlKind::StreamSSE => format!(
                "curl -N -X POST {base}/v1/chat/completions \\\n  -H \"Content-Type: application/json\" \\\n{auth_line}  -d '{{\n    \"model\": \"{model}\",\n    \"stream\": true,\n    \"messages\": [\n      {{\"role\": \"user\", \"content\": \"Viết hàm Rust kiểm tra số nguyên tố\"}}\n    ]\n  }}'"
            ),
            CurlKind::Health => format!("curl {base}/health\n\ncurl {base}/v1/models"),
        }
    }

    fn render_gateway_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let is_running = self.server.is_some();

        // Card 1: Model Selection
        enterprise_card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("1. Chọn Model để chạy")
                        .size(15.0)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let loading = *self.models_loading.lock().unwrap();
                    if ui
                        .add_enabled(
                            !loading,
                            egui::Button::new(if loading {
                                "Đang nạp..."
                            } else {
                                "↻ Nạp Models"
                            })
                            .corner_radius(CornerRadius::same(6)),
                        )
                        .clicked()
                    {
                        self.refresh_models(ctx.clone());
                    }
                });
            });

            ui.add_space(4.0);
            ui.label(
                RichText::new("Đổi model có hiệu lực ngay lập tức không cần tắt server. Nhãn VISION hỗ trợ gửi ảnh/file đầu vào.")
                    .size(12.0)
                    .color(TEXT_MUTED),
            );
            ui.add_space(8.0);

            ui.horizontal(|ui| {
                ui.label(RichText::new("Model đang chọn:").color(TEXT_MUTED));
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.default_model)
                        .desired_width(340.0)
                        .font(FontId::monospace(13.0)),
                );
                if resp.changed() {
                    *self.active_model_shared.write().unwrap() = self.default_model.clone();
                }
                if is_vision_model(&self.default_model) {
                    badge(ui, "VISION", ACCENT_PURPLE);
                } else {
                    badge(ui, "TEXT ONLY", TEXT_MUTED);
                }
                if ui.button("Copy ID").clicked() {
                    ctx.copy_text(self.default_model.clone());
                    self.set_toast("✓ Đã copy Model ID");
                }
            });

            ui.add_space(8.0);

            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.model_search)
                        .hint_text("Lọc model (vd: deepseek, free, nemotron, mimo...)")
                        .desired_width(270.0),
                );
                for chip in ["deepseek", "free", "mimo", ""] {
                    let label = if chip.is_empty() { "Tất cả" } else { chip };
                    let active = !self.only_vision && self.model_search.eq_ignore_ascii_case(chip);
                    if ui
                        .selectable_label(active, RichText::new(label).size(12.0))
                        .clicked()
                    {
                        self.only_vision = false;
                        self.model_search = chip.to_string();
                    }
                }
                if ui
                    .selectable_label(
                        self.only_vision,
                        RichText::new("Chỉ Vision (Ảnh)")
                            .size(12.0)
                            .color(ACCENT_PURPLE),
                    )
                    .clicked()
                {
                    self.only_vision = !self.only_vision;
                }
            });

            ui.add_space(8.0);

            let all_models = self.available_models.lock().unwrap().clone();
            let q = self.model_search.trim().to_lowercase();
            let filtered: Vec<String> = all_models
                .into_iter()
                .filter(|m| {
                    let match_q = q.is_empty() || m.to_lowercase().contains(&q);
                    let match_v = !self.only_vision || is_vision_model(m);
                    match_q && match_v
                })
                .collect();

            egui::Frame::new()
                .fill(BG_CODE)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(6))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("model_list_scroll")
                        .max_height(145.0)
                        .show(ui, |ui| {
                            if filtered.is_empty() {
                                ui.label(
                                    RichText::new("Không tìm thấy model khớp bộ lọc.")
                                        .color(TEXT_MUTED),
                                );
                            } else {
                                let mut clicked_model: Option<String> = None;
                                for m in &filtered {
                                    let selected = self.default_model == *m;
                                    let is_free = m.to_lowercase().contains("free");
                                    let has_vision = is_vision_model(m);
                                    let badge_reserve = (if is_free { 58.0 } else { 0.0 })
                                        + (if has_vision { 68.0 } else { 0.0 });
                                    ui.horizontal(|ui| {
                                        let btn_text = if selected {
                                            RichText::new(format!("●  {m}"))
                                                .strong()
                                                .color(ACCENT_GREEN)
                                                .monospace()
                                        } else {
                                            RichText::new(format!("○  {m}"))
                                                .color(TEXT_PRIMARY)
                                                .monospace()
                                        };
                                        if ui
                                            .add(
                                                egui::Button::new(btn_text)
                                                    .selected(selected)
                                                    .min_size(Vec2::new(
                                                        (ui.available_width() - badge_reserve)
                                                            .max(200.0),
                                                        26.0,
                                                    )),
                                            )
                                            .clicked()
                                        {
                                            clicked_model = Some(m.clone());
                                        }
                                        if has_vision {
                                            badge(ui, "VISION", ACCENT_PURPLE);
                                        }
                                        if is_free {
                                            badge(ui, "FREE", ACCENT_BLUE);
                                        }
                                    });
                                }
                                if let Some(m) = clicked_model {
                                    self.select_model(m);
                                    self.set_toast("✓ Đã đổi model đang chạy");
                                }
                            }
                        });
                });
        });

        ui.add_space(12.0);

        // Card 2: Live cURL Generator & Copy
        enterprise_card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("2. Copy lệnh cURL gọi Local API")
                        .size(15.0)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                if !is_running {
                    ui.add_space(8.0);
                    badge(ui, "CHƯA START SERVER", ACCENT_AMBER);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let curl = self.build_curl_snippet();
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Copy cURL").strong().color(Color32::WHITE),
                            )
                            .fill(ACCENT_BLUE)
                            .corner_radius(CornerRadius::same(6))
                            .min_size(Vec2::new(105.0, 28.0)),
                        )
                        .clicked()
                    {
                        ctx.copy_text(curl);
                        self.set_toast("✓ Đã copy lệnh cURL vào clipboard!");
                    }

                    if ui
                        .add(
                            egui::Button::new("Copy Base URL (/v1)")
                                .corner_radius(CornerRadius::same(6))
                                .min_size(Vec2::new(130.0, 28.0)),
                        )
                        .clicked()
                    {
                        ctx.copy_text(format!("{}/v1", self.current_base_url()));
                        self.set_toast("✓ Đã copy OpenAI Base URL (/v1)");
                    }
                });
            });

            ui.add_space(8.0);

            // Format selector tabs (ẩn các tab gửi ảnh nếu model hiện tại chỉ hỗ trợ Text)
            let supports_vision = is_vision_model(&self.default_model);
            if !supports_vision
                && matches!(self.curl_kind, CurlKind::FormDataMulti | CurlKind::VisionOpenAI)
            {
                self.curl_kind = CurlKind::OpenAI;
            }

            let curl_tabs: Vec<(CurlKind, &str)> = if supports_vision {
                vec![
                    (CurlKind::FormDataMulti, "Form-Data (Nhiều Ảnh/File)"),
                    (CurlKind::OpenAI, "OpenAI Chat"),
                    (CurlKind::ToolCalling, "Tool Calling"),
                    (CurlKind::VisionOpenAI, "OpenAI Vision (Base64)"),
                    (CurlKind::SimpleChat, "Simple (/chat)"),
                    (CurlKind::StreamSSE, "Streaming SSE"),
                    (CurlKind::Health, "Health & Models"),
                ]
            } else {
                vec![
                    (CurlKind::OpenAI, "OpenAI Chat"),
                    (CurlKind::ToolCalling, "Tool Calling"),
                    (CurlKind::SimpleChat, "Simple (/chat)"),
                    (CurlKind::StreamSSE, "Streaming SSE"),
                    (CurlKind::Health, "Health & Models"),
                ]
            };

            ui.horizontal_wrapped(|ui| {
                for (kind, label) in curl_tabs {
                    let selected = self.curl_kind == kind;
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(label).size(12.2).color(if selected {
                                    Color32::WHITE
                                } else {
                                    TEXT_MUTED
                                }),
                            )
                            .selected(selected)
                            .corner_radius(CornerRadius::same(6)),
                        )
                        .clicked()
                    {
                        self.curl_kind = kind;
                    }
                }
            });

            if self.curl_kind == CurlKind::FormDataMulti {
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Mẹo Postman: Chọn Body -> form-data, thêm key 'prompt' (Text), 'model' (Text) và 'files' (File — chọn nhiều file ảnh/PDF cùng lúc, tối đa 50 MB).")
                        .size(11.8)
                        .color(ACCENT_CYAN),
                );
            }

            ui.add_space(8.0);

            let snippet = self.build_curl_snippet();
            egui::Frame::new()
                .fill(BG_CODE)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut snippet.as_str())
                            .font(FontId::monospace(12.5))
                            .text_color(Color32::from_rgb(165, 214, 255))
                            .desired_width(f32::INFINITY)
                            .desired_rows(7)
                            .frame(false),
                    );
                });
        });
    }

    fn render_vibecode_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let base_v1 = format!("{}/v1", self.current_base_url());
        let swagger_url = format!("{}/docs", self.current_base_url());
        let model = self.default_model.clone();
        let api_key_display = if self.api_key.trim().is_empty() {
            "opencode-local".to_string()
        } else {
            self.api_key.trim().to_string()
        };

        // Card 1: Cline / Roo Code / Continue Quick Connect
        enterprise_card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Kết nối Vibecode (Cline / Roo Code / Continue / Cursor)")
                        .size(15.0)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    badge(ui, "OPENAI COMPATIBLE", ACCENT_GREEN);
                });
            });
            ui.add_space(6.0);
            ui.label(
                RichText::new("Mở cài đặt (⚙) của Cline / Roo Code trong VS Code hoặc Antigravity IDE, chọn API Provider là 'OpenAI Compatible' rồi dán 3 thông số dưới đây:")
                    .size(12.2)
                    .color(TEXT_MUTED),
            );
            ui.add_space(10.0);

            egui::Grid::new("cline_connect_grid")
                .num_columns(3)
                .spacing([14.0, 10.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("1. API Provider").color(TEXT_MUTED));
                    ui.label(
                        RichText::new("OpenAI Compatible")
                            .strong()
                            .color(ACCENT_CYAN),
                    );
                    ui.label("");
                    ui.end_row();

                    ui.label(RichText::new("2. Base URL").color(TEXT_MUTED));
                    ui.label(RichText::new(&base_v1).monospace().color(TEXT_PRIMARY));
                    if ui.button("Copy Base URL").clicked() {
                        ctx.copy_text(base_v1.clone());
                        self.set_toast("✓ Đã copy Base URL cho Cline");
                    }
                    ui.end_row();

                    ui.label(RichText::new("3. API Key").color(TEXT_MUTED));
                    ui.label(
                        RichText::new(&api_key_display)
                            .monospace()
                            .color(TEXT_PRIMARY),
                    );
                    if ui.button("Copy API Key").clicked() {
                        ctx.copy_text(api_key_display.clone());
                        self.set_toast("✓ Đã copy API Key cho Cline");
                    }
                    ui.end_row();

                    ui.label(RichText::new("4. Model ID").color(TEXT_MUTED));
                    ui.label(RichText::new(&model).monospace().color(ACCENT_GREEN));
                    if ui.button("Copy Model ID").clicked() {
                        ctx.copy_text(model.clone());
                        self.set_toast("✓ Đã copy Model ID cho Cline");
                    }
                    ui.end_row();
                });

            ui.add_space(10.0);
            ui.label(
                RichText::new("Lưu ý: Hỗ trợ prompt rất dài (tự động chuyển qua file tạm khi >12KB để không bị lỗi giới hạn dòng lệnh trên Windows) và hỗ trợ gửi ảnh UI cho model có nhãn VISION.")
                    .size(11.8)
                    .color(TEXT_MUTED),
            );
        });

        ui.add_space(12.0);

        // Card 2: Swagger OpenAPI Interactive Docs
        enterprise_card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Swagger UI & OpenAPI 3.1 Specification")
                        .size(15.0)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Mở Swagger UI (/docs)")
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(ACCENT_BLUE)
                            .corner_radius(CornerRadius::same(6))
                            .min_size(Vec2::new(160.0, 30.0)),
                        )
                        .clicked()
                    {
                        if self.server.is_none() {
                            self.toggle_server();
                        }
                        let _ = webbrowser::open(&swagger_url);
                        self.set_toast("✓ Đã mở Swagger UI trên trình duyệt");
                    }
                });
            });
            ui.add_space(6.0);
            ui.label(
                RichText::new("Test trực tiếp toàn bộ API (bao gồm upload nhiều file/ảnh form-data, OpenAI chat completions, health, models) ngay trên trình duyệt:")
                    .size(12.2)
                    .color(TEXT_MUTED),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Swagger UI:").color(TEXT_MUTED));
                ui.label(RichText::new(&swagger_url).monospace().color(ACCENT_CYAN));
                if ui.button("Copy").clicked() {
                    ctx.copy_text(swagger_url.clone());
                    self.set_toast("✓ Đã copy link Swagger UI");
                }
            });
            let spec_url = format!("{}/openapi.json", self.current_base_url());
            ui.horizontal(|ui| {
                ui.label(RichText::new("OpenAPI JSON:").color(TEXT_MUTED));
                ui.label(RichText::new(&spec_url).monospace().color(TEXT_PRIMARY));
                if ui.button("Copy").clicked() {
                    ctx.copy_text(spec_url);
                    self.set_toast("✓ Đã copy link OpenAPI JSON");
                }
            });
        });
    }

    fn render_mcp_tools_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mcp_url = format!("{}/mcp", self.current_base_url());
        let mcp_config_json = format!(
            "{{\n  \"mcpServers\": {{\n    \"opencode-local-bridge\": {{\n      \"url\": \"{mcp_url}\"\n    }}\n  }}\n}}"
        );

        // Card 1: Expose Bridge as an MCP Server
        enterprise_card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("1. Kết nối Bridge như một MCP Server (JSON-RPC 2.0)")
                        .size(15.0)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Copy MCP Config JSON")
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(ACCENT_BLUE)
                            .corner_radius(CornerRadius::same(6)),
                        )
                        .clicked()
                    {
                        ctx.copy_text(mcp_config_json.clone());
                        self.set_toast("✓ Đã copy cấu hình MCP JSON");
                    }
                });
            });
            ui.add_space(6.0);
            ui.label(
                RichText::new("Dán vào Antigravity, Cursor, Claude Desktop hoặc bất kỳ MCP Client nào hỗ trợ Streamable HTTP MCP:")
                    .size(12.0)
                    .color(TEXT_MUTED),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("MCP Endpoint:").color(TEXT_MUTED));
                ui.label(RichText::new(&mcp_url).monospace().color(ACCENT_CYAN));
                if ui.button("Copy URL").clicked() {
                    ctx.copy_text(mcp_url.clone());
                    self.set_toast("✓ Đã copy MCP Endpoint URL");
                }
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Tools có sẵn:").color(TEXT_MUTED));
                badge(ui, "opencode_chat", ACCENT_GREEN);
                badge(ui, "opencode_list_models", ACCENT_BLUE);
                if is_vision_model(&self.default_model) {
                    badge(ui, "opencode_analyze_files", ACCENT_PURPLE);
                }
            });
            ui.add_space(8.0);
            egui::Frame::new()
                .fill(BG_CODE)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut mcp_config_json.as_str())
                            .font(FontId::monospace(12.0))
                            .text_color(Color32::from_rgb(165, 214, 255))
                            .desired_width(f32::INFINITY)
                            .desired_rows(6)
                            .frame(false),
                    );
                });
        });

        ui.add_space(12.0);

        // Card 2: Manage External MCP Servers inside OpenCode (<workdir>/opencode.json)
        enterprise_card(ui, |ui| {
            ui.label(
                RichText::new("2. Gắn thêm MCP Server ngoài cho OpenCode dùng (opencode.json)")
                    .size(15.0)
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!(
                    "Lưu tự động vào {}/opencode.json — OpenCode sẽ tự gọi các MCP tool này khi xử lý prompt.",
                    self.workdir
                ))
                .size(12.0)
                .color(TEXT_MUTED),
            );
            ui.add_space(10.0);

            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.new_mcp_name)
                        .hint_text("Tên (vd: github, db)")
                        .desired_width(130.0),
                );
                egui::ComboBox::from_id_salt("mcp_kind_picker")
                    .width(90.0)
                    .selected_text(&self.new_mcp_kind)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.new_mcp_kind, "local".to_string(), "local");
                        ui.selectable_value(&mut self.new_mcp_kind, "remote".to_string(), "remote");
                    });
                ui.add(
                    egui::TextEdit::singleline(&mut self.new_mcp_target)
                        .hint_text(if self.new_mcp_kind == "remote" {
                            "URL (vd: https://example.com/mcp)"
                        } else {
                            "Lệnh (vd: npx -y @modelcontextprotocol/server-filesystem .)"
                        })
                        .desired_width((ui.available_width() - 95.0).max(200.0)),
                );
                if ui
                    .add(
                        egui::Button::new(RichText::new("+ Thêm").strong().color(Color32::WHITE))
                            .fill(ACCENT_GREEN)
                            .corner_radius(CornerRadius::same(6)),
                    )
                    .clicked()
                {
                    let name = self.new_mcp_name.trim().to_string();
                    let target = self.new_mcp_target.trim().to_string();
                    if !name.is_empty() && !target.is_empty() {
                        self.mcp_servers.push(McpServerEntry {
                            name,
                            kind: self.new_mcp_kind.clone(),
                            target,
                            enabled: true,
                        });
                        self.new_mcp_name.clear();
                        self.new_mcp_target.clear();
                        let wd = PathBuf::from(self.workdir.trim());
                        match save_opencode_mcp_config(&wd, &self.mcp_servers) {
                            Ok(()) => self.set_toast("✓ Đã lưu MCP vào opencode.json"),
                            Err(e) => self.set_toast(e),
                        }
                    }
                }
            });

            ui.add_space(10.0);

            if self.mcp_servers.is_empty() {
                ui.label(
                    RichText::new("Chưa gắn MCP Server ngoài nào. Bạn có thể thêm ở dòng trên.")
                        .color(TEXT_MUTED),
                );
            } else {
                let mut changed = false;
                let mut remove_idx: Option<usize> = None;
                for (i, entry) in self.mcp_servers.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.checkbox(&mut entry.enabled, "").changed() {
                            changed = true;
                        }
                        badge(
                            ui,
                            if entry.kind == "remote" { "REMOTE" } else { "LOCAL" },
                            ACCENT_BLUE,
                        );
                        ui.label(RichText::new(&entry.name).strong().color(TEXT_PRIMARY));
                        ui.label(
                            RichText::new(&entry.target)
                                .monospace()
                                .size(11.5)
                                .color(TEXT_MUTED),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Xoá").clicked() {
                                remove_idx = Some(i);
                            }
                        });
                    });
                }
                if let Some(idx) = remove_idx {
                    self.mcp_servers.remove(idx);
                    changed = true;
                }
                if changed {
                    let wd = PathBuf::from(self.workdir.trim());
                    match save_opencode_mcp_config(&wd, &self.mcp_servers) {
                        Ok(()) => self.set_toast("✓ Đã cập nhật opencode.json"),
                        Err(e) => self.set_toast(e),
                    }
                }
            }
        });
    }

    fn render_inspector_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let (total, ok, err, avg_ms) = self.history.stats();
        let records = self.history.snapshot();

        // KPI Row
        ui.columns(4, |cols| {
            kpi_card(&mut cols[0], "TỔNG REQUEST", &total.to_string(), ACCENT_BLUE);
            kpi_card(&mut cols[1], "THÀNH CÔNG", &ok.to_string(), ACCENT_GREEN);
            kpi_card(&mut cols[2], "LỖI", &err.to_string(), ACCENT_RED);
            kpi_card(
                &mut cols[3],
                "ĐỘ TRỄ TB",
                &format!("{avg_ms} ms"),
                ACCENT_CYAN,
            );
        });

        ui.add_space(12.0);

        enterprise_card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("Lịch sử Request ({}/100 gần nhất)", records.len()))
                        .size(15.0)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Xoá lịch sử").clicked() {
                        self.history.clear();
                        self.selected_req_id = None;
                    }
                });
            });
            ui.add_space(8.0);

            if records.is_empty() {
                ui.label(
                    RichText::new("Chưa có request nào được gọi tới server. Thử gửi từ cURL, Postman, Swagger hoặc Cline!")
                        .color(TEXT_MUTED),
                );
            } else {
                egui::Frame::new()
                    .fill(BG_CODE)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(6))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("inspector_list")
                            .max_height(190.0)
                            .show(ui, |ui| {
                                for rec in &records {
                                    let selected = self.selected_req_id.as_deref() == Some(&rec.id);
                                    let status_tag = if rec.ok { "OK " } else { "ERR" };
                                    let color = if rec.ok { ACCENT_GREEN } else { ACCENT_RED };
                                    let line = format!(
                                        "[{}] {}  {}  |  {}  ({} ms)",
                                        rec.time, status_tag, rec.endpoint, rec.model, rec.duration_ms
                                    );
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(line).monospace().size(12.0).color(color),
                                            )
                                            .selected(selected)
                                            .min_size(Vec2::new(ui.available_width(), 26.0)),
                                        )
                                        .clicked()
                                    {
                                        self.selected_req_id = Some(rec.id.clone());
                                    }
                                }
                            });
                    });

                // Detail panel for selected request
                let selected_rec = self
                    .selected_req_id
                    .as_deref()
                    .and_then(|id| records.iter().find(|r| r.id == id))
                    .or_else(|| records.first());

                if let Some(rec) = selected_rec {
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "Chi tiết #{} — {} ({} ms)",
                                rec.id, rec.endpoint, rec.duration_ms
                            ))
                            .strong()
                            .color(TEXT_PRIMARY),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Copy Reply").clicked() {
                                ctx.copy_text(rec.reply_preview.clone());
                                self.set_toast("✓ Đã copy nội dung phản hồi");
                            }
                        });
                    });
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!("Prompt: {}", rec.prompt_preview))
                            .size(11.8)
                            .color(TEXT_MUTED),
                    );
                    ui.add_space(4.0);
                    egui::Frame::new()
                        .fill(BG_CODE)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("inspector_detail_scroll")
                                .max_height(140.0)
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::TextEdit::multiline(&mut rec.reply_preview.as_str())
                                            .desired_width(f32::INFINITY)
                                            .frame(false),
                                    );
                                });
                        });
                }
            }
        });
    }

    fn render_playground_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let supports_vision = is_vision_model(&self.default_model);

        enterprise_card(ui, |ui| {
            ui.horizontal(|ui| {
                let title = if supports_vision {
                    "Playground — Test trực tiếp Text & Nhiều File/Ảnh"
                } else {
                    "Playground — Test trực tiếp Text"
                };
                ui.label(
                    RichText::new(title)
                        .size(15.0)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    badge(ui, &self.default_model, ACCENT_BLUE);
                    if supports_vision {
                        badge(ui, "VISION", ACCENT_PURPLE);
                    } else {
                        badge(ui, "TEXT ONLY", TEXT_MUTED);
                    }
                });
            });
            ui.add_space(8.0);

            if supports_vision {
                // Multi-file attachment row (native disk picker + drag-and-drop + manual path)
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Thêm file/ảnh:").color(TEXT_MUTED));
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Chọn ảnh/file từ ổ...").strong().color(Color32::WHITE),
                            )
                            .fill(ACCENT_PURPLE)
                            .corner_radius(CornerRadius::same(6)),
                        )
                        .clicked()
                    {
                        if let Some(paths) = rfd::FileDialog::new()
                            .set_title("Chọn ảnh hoặc file PDF")
                            .add_filter("Ảnh & PDF", &["png", "jpg", "jpeg", "webp", "gif", "pdf"])
                            .add_filter("Tất cả file", &["*"])
                            .pick_files()
                        {
                            let mut added = 0;
                            for p in paths {
                                let s = p.to_string_lossy().to_string();
                                if !self.test_files.contains(&s) {
                                    self.test_files.push(s);
                                    added += 1;
                                }
                            }
                            if added > 0 {
                                self.set_toast(format!("✓ Đã chọn {added} file từ ổ đĩa"));
                            }
                        }
                    }
                    ui.add(
                        egui::TextEdit::singleline(&mut self.test_file_input)
                            .hint_text("Hoặc kéo thả / dán đường dẫn...")
                            .desired_width((ui.available_width() - 140.0).max(160.0)),
                    );
                    if ui.button("+ Thêm").clicked() {
                        let p = self.test_file_input.trim().to_string();
                        if !p.is_empty() {
                            if !self.test_files.contains(&p) {
                                self.test_files.push(p);
                            }
                            self.test_file_input.clear();
                        } else if let Some(paths) = rfd::FileDialog::new()
                            .set_title("Chọn ảnh hoặc file PDF")
                            .add_filter("Ảnh & PDF", &["png", "jpg", "jpeg", "webp", "gif", "pdf"])
                            .add_filter("Tất cả file", &["*"])
                            .pick_files()
                        {
                            let mut added = 0;
                            for path in paths {
                                let s = path.to_string_lossy().to_string();
                                if !self.test_files.contains(&s) {
                                    self.test_files.push(s);
                                    added += 1;
                                }
                            }
                            if added > 0 {
                                self.set_toast(format!("✓ Đã chọn {added} file từ ổ đĩa"));
                            }
                        }
                    }
                    if !self.test_files.is_empty() && ui.button("Xoá hết").clicked() {
                        self.test_files.clear();
                    }
                });

                if !self.test_files.is_empty() {
                    ui.add_space(6.0);
                    let mut remove_idx: Option<usize> = None;
                    ui.horizontal_wrapped(|ui| {
                        for (idx, path) in self.test_files.iter().enumerate() {
                            let short = PathBuf::from(path)
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_else(|| path.clone());
                            egui::Frame::new()
                                .fill(Color32::from_rgb(30, 41, 59))
                                .stroke(Stroke::new(1.0_f32, ACCENT_PURPLE))
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::symmetric(8, 3))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(short)
                                                .size(11.5)
                                                .color(TEXT_PRIMARY),
                                        );
                                        if ui
                                            .add(egui::Button::new(RichText::new("✕").size(10.5).color(ACCENT_RED)).frame(false))
                                            .clicked()
                                        {
                                            remove_idx = Some(idx);
                                        }
                                    });
                                });
                        }
                    });
                    if let Some(i) = remove_idx {
                        self.test_files.remove(i);
                    }
                }
            } else {
                ui.label(
                    RichText::new("Model đang chọn chỉ hỗ trợ Text. Hãy chuyển sang model có nhãn VISION (vd: deepseek-v4.1-flash-free, nemotron-3.5-super-vl-free) để mở tính năng gửi ảnh.")
                        .size(12.0)
                        .color(TEXT_MUTED),
                );
            }

            ui.add_space(8.0);

            ui.add(
                egui::TextEdit::multiline(&mut self.test_prompt)
                    .desired_rows(4)
                    .desired_width(f32::INFINITY)
                    .hint_text("Nhập prompt để test gọi OpenCode..."),
            );
            ui.add_space(8.0);

            let busy = *self.test_busy.lock().unwrap();
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(
                            RichText::new(if busy {
                                "Đang gọi model..."
                            } else {
                                "▶ Gửi Prompt"
                            })
                            .strong()
                            .color(Color32::WHITE),
                        )
                        .fill(ACCENT_BLUE)
                        .corner_radius(CornerRadius::same(6))
                        .min_size(Vec2::new(130.0, 30.0)),
                    )
                    .clicked()
                {
                    self.send_test_prompt(ctx.clone());
                }

                let reply = self.test_reply.lock().unwrap().clone();
                if !reply.is_empty() && ui.button("Copy Kết Quả").clicked() {
                    ctx.copy_text(reply);
                    self.set_toast("✓ Đã copy kết quả");
                }
            });

            ui.add_space(10.0);
            let reply = self.test_reply.lock().unwrap().clone();
            egui::Frame::new()
                .fill(BG_CODE)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("playground_reply_scroll")
                        .max_height(235.0)
                        .show(ui, |ui| {
                            if reply.is_empty() {
                                ui.label(
                                    RichText::new("Kéo thả nhiều file ảnh (.png, .jpg, .webp) hoặc PDF trực tiếp vào cửa sổ app để test!")
                                        .color(TEXT_MUTED),
                                );
                            } else {
                                ui.add(
                                    egui::TextEdit::multiline(&mut reply.as_str())
                                        .desired_width(f32::INFINITY)
                                        .frame(false),
                                );
                            }
                        });
                });
        });
    }

    fn render_settings_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let is_running = self.server.is_some();
        let dl = self.download_status.lock().unwrap().clone();

        enterprise_card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("OpenCode Engine (Tự động cài đặt)")
                        .size(15.0)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(
                            !dl.active,
                            egui::Button::new(
                                RichText::new(if dl.active {
                                    "Đang tải Engine..."
                                } else {
                                    "↻ Tải / Cập nhật OpenCode Engine"
                                })
                                .color(Color32::WHITE),
                            )
                            .fill(ACCENT_BLUE)
                            .corner_radius(CornerRadius::same(6)),
                        )
                        .clicked()
                    {
                        self.trigger_engine_download(ctx.clone());
                    }
                });
            });
            ui.add_space(6.0);
            let resolved = resolve_opencode_bin(&self.opencode_bin);
            ui.label(
                RichText::new(format!("Đường dẫn Engine đang dùng: {resolved}"))
                    .monospace()
                    .size(11.5)
                    .color(TEXT_MUTED),
            );
        });

        ui.add_space(12.0);

        enterprise_card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Cấu hình Server & Bảo mật")
                        .size(15.0)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                if is_running {
                    ui.add_space(8.0);
                    badge(ui, "STOP SERVER ĐỂ SỬA CẤU HÌNH", ACCENT_AMBER);
                }
            });
            ui.add_space(10.0);

            egui::Grid::new("enterprise_settings_grid")
                .num_columns(2)
                .spacing([16.0, 10.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("Host / Port").color(TEXT_MUTED));
                    ui.horizontal(|ui| {
                        ui.add_enabled(
                            !is_running,
                            egui::TextEdit::singleline(&mut self.host).desired_width(140.0),
                        );
                        ui.label(":");
                        ui.add_enabled(
                            !is_running,
                            egui::TextEdit::singleline(&mut self.port_text).desired_width(80.0),
                        );
                    });
                    ui.end_row();

                    ui.label(RichText::new("OpenCode CLI").color(TEXT_MUTED));
                    ui.horizontal(|ui| {
                        ui.add_enabled(
                            !is_running,
                            egui::TextEdit::singleline(&mut self.opencode_bin)
                                .desired_width(220.0),
                        );
                        if find_existing_opencode().is_some() {
                            badge(ui, "✓ ENGINE READY", ACCENT_GREEN);
                        }
                    });
                    ui.end_row();

                    ui.label(RichText::new("Attach URL (tùy chọn)").color(TEXT_MUTED));
                    ui.add_enabled(
                        !is_running,
                        egui::TextEdit::singleline(&mut self.attach_url)
                            .hint_text("http://127.0.0.1:4096 (nếu chạy sẵn opencode serve)")
                            .desired_width(360.0),
                    );
                    ui.end_row();

                    ui.label(RichText::new("Thư mục Sandbox").color(TEXT_MUTED));
                    ui.add_enabled(
                        !is_running,
                        egui::TextEdit::singleline(&mut self.workdir).desired_width(360.0),
                    );
                    ui.end_row();

                    ui.label(RichText::new("Timeout (giây)").color(TEXT_MUTED));
                    ui.add_enabled(
                        !is_running,
                        egui::TextEdit::singleline(&mut self.timeout_text).desired_width(90.0),
                    );
                    ui.end_row();

                    ui.label(RichText::new("Bearer API Key").color(TEXT_MUTED));
                    ui.add_enabled(
                        !is_running,
                        egui::TextEdit::singleline(&mut self.api_key)
                            .password(true)
                            .hint_text("Để trống nếu gọi nội bộ không cần key")
                            .desired_width(360.0),
                    );
                    ui.end_row();

                    ui.label(RichText::new("Tự động khởi động").color(TEXT_MUTED));
                    ui.checkbox(
                        &mut self.auto_start_server,
                        "Tự động bật Server ngay khi mở app",
                    );
                    ui.end_row();

                    ui.label(RichText::new("Chế độ Tăng Tốc").color(TEXT_MUTED));
                    ui.add_enabled(
                        !is_running,
                        egui::Checkbox::new(
                            &mut self.warm_daemon,
                            "Warm Daemon (tự chạy ngầm `opencode serve` giảm độ trễ)",
                        ),
                    );
                    ui.end_row();
                });

            ui.add_space(10.0);
            if ui
                .add(
                    egui::Button::new(
                        RichText::new("Lưu cấu hình (config.json)")
                            .strong()
                            .color(Color32::WHITE),
                    )
                    .fill(ACCENT_GREEN)
                    .corner_radius(CornerRadius::same(6)),
                )
                .clicked()
            {
                self.persist_current_config();
                self.set_toast("✓ Đã lưu cấu hình vào ~/.opencode-local-bridge/config.json");
            }
        });
    }

    fn render_logs_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        enterprise_card(ui, |ui| {
            let lines = self.logs.snapshot();
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("Live Server Logs ({} dòng)", lines.len()))
                        .size(15.0)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Clear Logs").clicked() {
                        self.logs.clear();
                    }
                    if ui.button("Copy All").clicked() {
                        ctx.copy_text(lines.join("\n"));
                        self.set_toast("✓ Đã copy toàn bộ logs");
                    }
                });
            });
            ui.add_space(8.0);

            egui::Frame::new()
                .fill(BG_CODE)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("full_logs_scroll")
                        .max_height(410.0)
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            for line in &lines {
                                let color = if line.contains("ERR") || line.contains("Lỗi") {
                                    ACCENT_RED
                                } else if line.contains("OK") || line.contains("đã mở") {
                                    ACCENT_GREEN
                                } else {
                                    Color32::from_rgb(185, 198, 218)
                                };
                                ui.label(RichText::new(line).monospace().size(12.0).color(color));
                            }
                        });
                });
        });
    }
}

impl Drop for OpenCodeDesktopApp {
    fn drop(&mut self) {
        if let Some(mut handle) = self.server.take() {
            handle.stop();
        }
    }
}

impl eframe::App for OpenCodeDesktopApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let is_running = self.server.is_some();

        // Kéo thả nhiều file vào cửa sổ app -> tự gắn vào Playground (chỉ khi model hỗ trợ Vision)
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if !dropped.is_empty() {
            if !is_vision_model(&self.default_model) {
                self.set_toast("Model hiện tại không hỗ trợ ảnh — hãy chọn model có nhãn VISION!");
            } else {
                let mut added = 0;
                for file in dropped {
                    if let Some(path) = file.path {
                        let s = path.to_string_lossy().to_string();
                        if !self.test_files.contains(&s) {
                            self.test_files.push(s);
                            added += 1;
                        }
                    }
                }
                if added > 0 {
                    self.active_tab = ActiveTab::Playground;
                    self.set_toast(format!("✓ Đã đính kèm thêm {added} file vào Playground"));
                }
            }
        }

        if let Some((_, ts)) = &self.toast {
            if ts.elapsed() > Duration::from_millis(2500) {
                self.toast = None;
            }
        }

        // Top Enterprise Header with Logo
        egui::TopBottomPanel::top("enterprise_header")
            .frame(
                egui::Frame::new()
                    .fill(BG_SIDEBAR)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(Margin::symmetric(16, 10)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some(tex) = &self.logo_texture {
                        ui.add(
                            egui::Image::new(tex)
                                .fit_to_exact_size(Vec2::new(38.0, 38.0))
                                .corner_radius(CornerRadius::same(8)),
                        );
                        ui.add_space(6.0);
                    }

                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("OpenCode Local Bridge")
                                .size(17.0)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.label(
                            RichText::new("Enterprise Local AI Gateway · Made by Khoi Nguyen")
                                .size(11.5)
                                .color(ACCENT_CYAN),
                        );
                    });

                    ui.add_space(14.0);

                    if let Some(handle) = &self.server {
                        badge(
                            ui,
                            &format!("● RUNNING  http://{}", handle.bind_addr),
                            ACCENT_GREEN,
                        );
                        if handle.warm_daemon_active {
                            badge(ui, "⚡ WARM", ACCENT_CYAN);
                        }
                    } else {
                        badge(ui, "● STOPPED", ACCENT_RED);
                    }

                    let dl_snapshot = self.download_status.lock().unwrap().clone();
                    if dl_snapshot.active {
                        badge(ui, "⬇ DOWNLOADING ENGINE", ACCENT_AMBER);
                    } else if find_existing_opencode().is_some() {
                        badge(ui, "✓ ENGINE READY", ACCENT_BLUE);
                    } else {
                        badge(ui, "⚠ ENGINE MISSING", ACCENT_AMBER);
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (label, fill) = if is_running {
                            ("■  Stop Server", ACCENT_RED)
                        } else {
                            ("▶  Start Server", ACCENT_GREEN)
                        };
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(label).strong().color(Color32::WHITE),
                                )
                                .fill(fill)
                                .corner_radius(CornerRadius::same(7))
                                .min_size(Vec2::new(130.0, 34.0)),
                            )
                            .clicked()
                        {
                            self.toggle_server();
                        }

                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Swagger /docs").color(TEXT_PRIMARY),
                                )
                                .corner_radius(CornerRadius::same(7))
                                .min_size(Vec2::new(115.0, 34.0)),
                            )
                            .clicked()
                        {
                            if self.server.is_none() {
                                self.toggle_server();
                            }
                            let url = format!("{}/docs", self.current_base_url());
                            let _ = webbrowser::open(&url);
                            self.set_toast("✓ Đã mở Swagger UI trên trình duyệt");
                        }
                    });
                });
            });

        // Bottom Enterprise Status Bar
        egui::TopBottomPanel::bottom("enterprise_footer")
            .frame(
                egui::Frame::new()
                    .fill(BG_SIDEBAR)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(Margin::symmetric(16, 6)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("OpenCode Local Bridge v1.0 Pro · Real-time SSE · Warm Daemon · Tool Calling · MCP")
                            .size(11.0)
                            .color(TEXT_MUTED),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new("Made by Khoi Nguyen")
                                .size(11.5)
                                .strong()
                                .color(ACCENT_CYAN),
                        );
                    });
                });
            });

        // Left Enterprise Navigation Sidebar
        egui::SidePanel::left("enterprise_sidebar")
            .resizable(false)
            .exact_width(215.0)
            .frame(
                egui::Frame::new()
                    .fill(BG_SIDEBAR)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(Margin::same(12)),
            )
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("WORKSPACE")
                        .size(11.0)
                        .strong()
                        .color(TEXT_MUTED),
                );
                ui.add_space(6.0);

                let playground_title = if is_vision_model(&self.default_model) {
                    "💬  Playground (Ảnh)"
                } else {
                    "💬  Playground"
                };
                for (tab, title) in [
                    (ActiveTab::Gateway, "⚡  Gateway & cURL"),
                    (ActiveTab::Vibecode, "🔌  Cline & Swagger"),
                    (ActiveTab::McpTools, "🧩  MCP & Tools"),
                    (ActiveTab::Inspector, "📊  Inspector"),
                    (ActiveTab::Playground, playground_title),
                    (ActiveTab::Settings, "⚙  Settings"),
                    (ActiveTab::Logs, "📜  Live Logs"),
                ] {
                    let selected = self.active_tab == tab;
                    let text = RichText::new(title).size(13.5).color(if selected {
                        Color32::WHITE
                    } else {
                        TEXT_MUTED
                    });
                    let btn = egui::Button::new(text)
                        .fill(if selected {
                            Color32::from_rgb(28, 54, 102)
                        } else {
                            Color32::TRANSPARENT
                        })
                        .stroke(if selected {
                            Stroke::new(1.0_f32, ACCENT_BLUE)
                        } else {
                            Stroke::NONE
                        })
                        .corner_radius(CornerRadius::same(7))
                        .min_size(Vec2::new(ui.available_width(), 34.0));

                    if ui.add(btn).clicked() {
                        self.active_tab = tab;
                    }
                    ui.add_space(4.0);
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    egui::Frame::new()
                        .fill(BG_CARD)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("ACTIVE MODEL")
                                    .size(10.0)
                                    .strong()
                                    .color(TEXT_MUTED),
                            );
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(&self.default_model)
                                    .monospace()
                                    .size(11.0)
                                    .color(ACCENT_GREEN),
                            );
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("Port: {}", self.port_text))
                                        .size(11.0)
                                        .color(TEXT_MUTED),
                                );
                                if is_vision_model(&self.default_model) {
                                    badge(ui, "VISION", ACCENT_PURPLE);
                                }
                            });
                        });
                });
            });

        // Main Content Canvas
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG_APP).inner_margin(Margin::same(16)))
            .show(ctx, |ui| {
                let dl = self.download_status.lock().unwrap().clone();
                if dl.active {
                    egui::Frame::new()
                        .fill(Color32::from_rgb(20, 34, 58))
                        .stroke(Stroke::new(1.0_f32, ACCENT_BLUE))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(12))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(&dl.message)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            );
                            ui.add_space(6.0);
                            ui.add(
                                egui::ProgressBar::new(dl.progress)
                                    .show_percentage()
                                    .animate(true),
                            );
                        });
                    ui.add_space(10.0);
                } else if let Some(err) = &dl.error {
                    egui::Frame::new()
                        .fill(Color32::from_rgb(60, 20, 24))
                        .stroke(Stroke::new(1.0_f32, ACCENT_RED))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("Lỗi tải OpenCode Engine: {err}"))
                                        .color(Color32::WHITE),
                                );
                                if ui.button("↻ Thử lại").clicked() {
                                    self.trigger_engine_download(ctx.clone());
                                }
                            });
                        });
                    ui.add_space(10.0);
                }

                if let Some((msg, _)) = &self.toast {
                    egui::Frame::new()
                        .fill(Color32::from_rgb(16, 60, 48))
                        .stroke(Stroke::new(1.0_f32, ACCENT_GREEN))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(12, 6))
                        .show(ui, |ui| {
                            ui.label(RichText::new(msg).color(Color32::WHITE).strong());
                        });
                    ui.add_space(10.0);
                }

                egui::ScrollArea::vertical().show(ui, |ui| match self.active_tab {
                    ActiveTab::Gateway => self.render_gateway_tab(ui, ctx),
                    ActiveTab::Vibecode => self.render_vibecode_tab(ui, ctx),
                    ActiveTab::McpTools => self.render_mcp_tools_tab(ui, ctx),
                    ActiveTab::Inspector => self.render_inspector_tab(ui, ctx),
                    ActiveTab::Playground => self.render_playground_tab(ui, ctx),
                    ActiveTab::Settings => self.render_settings_tab(ui, ctx),
                    ActiveTab::Logs => self.render_logs_tab(ui, ctx),
                });
            });

        let dl_active = self.download_status.lock().unwrap().active;
        if is_running || self.toast.is_some() || dl_active {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }
}

fn load_logo_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let img = image::load_from_memory(LOGO_PNG).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color_image = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture("app_logo", color_image, egui::TextureOptions::LINEAR))
}

fn load_window_icon() -> Option<Arc<egui::IconData>> {
    let img = image::load_from_memory(LOGO_PNG).ok()?.to_rgba8();
    Some(Arc::new(egui::IconData {
        width: img.width(),
        height: img.height(),
        rgba: img.into_raw(),
    }))
}

fn kpi_card(ui: &mut egui::Ui, label: &str, value: &str, color: Color32) {
    egui::Frame::new()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(label).size(10.5).strong().color(TEXT_MUTED));
            ui.add_space(4.0);
            ui.label(RichText::new(value).size(20.0).strong().color(color));
        });
}

fn enterprise_card(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui);
        });
}

fn badge(ui: &mut egui::Ui, text: &str, color: Color32) {
    let bg = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 36);
    egui::Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, color))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(10.5).strong().color(color));
        });
}

fn apply_enterprise_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG_APP;
    visuals.window_fill = BG_CARD;
    visuals.extreme_bg_color = BG_CODE;
    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(30, 37, 49);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(40, 50, 68);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT_BLUE);
    visuals.widgets.active.bg_fill = ACCENT_BLUE;
    visuals.selection.bg_fill = Color32::from_rgb(30, 64, 130);
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT_BLUE);
    ctx.set_visuals(visuals);
}

fn install_vietnamese_font(ctx: &egui::Context) {
    let candidates: &[&str] = if cfg!(target_os = "windows") {
        &[
            "C:\\Windows\\Fonts\\segoeui.ttf",
            "C:\\Windows\\Fonts\\arial.ttf",
        ]
    } else {
        &[
            "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
            "/System/Library/Fonts/Supplemental/Arial.ttf",
            "/System/Library/Fonts/SFNS.ttf",
        ]
    };

    for path in candidates {
        if let Ok(bytes) = fs::read(path) {
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert(
                "sys_vn".to_owned(),
                egui::FontData::from_owned(bytes).into(),
            );
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "sys_vn".to_owned());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push("sys_vn".to_owned());
            ctx.set_fonts(fonts);
            return;
        }
    }
}

fn main() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1000.0, 740.0])
        .with_min_inner_size([860.0, 640.0])
        .with_title("OpenCode Local Bridge — Made by Khoi Nguyen");

    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "OpenCode Local Bridge",
        options,
        Box::new(|cc| Ok(Box::new(OpenCodeDesktopApp::new(cc)))),
    )
}
