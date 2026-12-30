#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod engine;
mod server;
mod ui;

use config::{load_persisted_config, save_persisted_config, PersistedConfig};
use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke, Vec2};
use engine::{download_and_install_opencode, find_existing_opencode, DownloadStatus};
use server::{
    invoke_opencode, is_vision_model, list_opencode_models, load_opencode_mcp_config, start_server,
    BridgeConfig, LogBuffer, McpServerEntry, RequestHistory, ServerHandle,
};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, RwLock},
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;
use ui::{
    components::{
        confirmation_dialog, primary_button, secondary_button, status_indicator,
        toast_notification, LogFilter, Tone,
    },
    screens::*,
    theme::*,
};

const LOGO_PNG: &[u8] = include_bytes!("../assets/logo-ui.png");

#[derive(PartialEq, Clone, Copy)]
pub enum ActiveTab {
    Gateway,
    Vibecode,
    McpTools,
    Inspector,
    Playground,
    Settings,
    Logs,
}

impl ActiveTab {
    fn title(self) -> (&'static str, &'static str) {
        match self {
            ActiveTab::Gateway => (
                "Gateway Overview",
                "Manage local server, switch models, and generate API snippets",
            ),
            ActiveTab::Vibecode => (
                "Cline & Swagger",
                "OpenAI-compatible agent configuration and interactive OpenAPI documentation",
            ),
            ActiveTab::McpTools => (
                "MCP & Tools",
                "Model Context Protocol server endpoint and external tool integrations",
            ),
            ActiveTab::Inspector => (
                "Request Inspector",
                "Monitor live throughput, latency metrics, and recent API payloads",
            ),
            ActiveTab::Playground => (
                "AI Playground",
                "Test models directly with text prompts and multi-file image previews",
            ),
            ActiveTab::Settings => (
                "Settings",
                "Engine management, network binding, security, and startup preferences",
            ),
            ActiveTab::Logs => (
                "Live Logs",
                "Filterable real-time gateway and engine diagnostic output",
            ),
        }
    }
}

#[derive(PartialEq, Clone, Copy)]
pub enum CurlKind {
    FormDataMulti,
    OpenAI,
    ToolCalling,
    VisionOpenAI,
    SimpleChat,
    StreamSSE,
    Health,
}

#[derive(Clone)]
pub struct ChatMessage {
    pub role: String,
    pub meta: String,
    pub content: String,
}

pub struct OpenCodeDesktopApp {
    pub rt: tokio::runtime::Runtime,
    pub logo_texture: Option<egui::TextureHandle>,
    pub active_tab: ActiveTab,
    pub curl_kind: CurlKind,

    // Config
    pub host: String,
    pub port_text: String,
    pub opencode_bin: String,
    pub default_model: String,
    pub active_model_shared: Arc<RwLock<String>>,
    pub attach_url: String,
    pub workdir: String,
    pub timeout_text: String,
    pub api_key: String,
    pub auto_start_server: bool,
    pub warm_daemon: bool,
    pub dark_mode: bool,

    // Server & Inspector
    pub server: Option<ServerHandle>,
    pub logs: LogBuffer,
    pub history: RequestHistory,
    pub selected_req_id: Option<String>,
    pub confirm_stop_open: bool,

    // Models
    pub model_search: String,
    pub only_vision: bool,
    pub available_models: Arc<Mutex<Vec<String>>>,
    pub models_loading: Arc<Mutex<bool>>,

    // Playground
    pub test_prompt: String,
    pub test_file_input: String,
    pub test_files: Vec<String>,
    pub chat_messages: Arc<Mutex<Vec<ChatMessage>>>,
    pub test_busy: Arc<Mutex<bool>>,
    pub test_semaphore: Arc<Semaphore>,
    pub thumb_cache: HashMap<String, Option<egui::TextureHandle>>,

    // Engine auto-download state
    pub download_status: Arc<Mutex<DownloadStatus>>,

    // MCP servers
    pub mcp_servers: Vec<McpServerEntry>,
    pub new_mcp_name: String,
    pub new_mcp_kind: String,
    pub new_mcp_target: String,

    // LogViewer state
    pub log_filter: LogFilter,
    pub log_search: String,
    pub log_auto_scroll: bool,

    // Toast feedback
    pub toast: Option<(String, Tone, Instant)>,
}

impl OpenCodeDesktopApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_enterprise_fonts(&cc.egui_ctx);
        let saved = load_persisted_config();
        apply_enterprise_theme(&cc.egui_ctx, saved.dark_mode);
        let logo_texture = load_logo_texture(&cc.egui_ctx);

        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("Failed to initialize Tokio runtime");

        let logs = LogBuffer::new();
        let has_engine = find_existing_opencode();
        if let Some(p) = &has_engine {
            logs.push(format!("OpenCode Engine ready at {:?}", p));
        } else {
            logs.push("OpenCode Engine not found — starting automatic first-run download...");
        }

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
            dark_mode: saved.dark_mode,
            server: None,
            logs,
            history: RequestHistory::new(),
            selected_req_id: None,
            confirm_stop_open: false,
            model_search: String::new(),
            only_vision: false,
            available_models: Arc::new(Mutex::new(vec![
                "opencode/deepseek-v4.1-flash-free".to_string(),
                "opencode/nemotron-3.5-super-vl-free".to_string(),
                "opencode/mimo-v2.6-flash-free".to_string(),
                "opencode/muse-ember-1.1-free".to_string(),
            ])),
            models_loading: Arc::new(Mutex::new(false)),
            test_prompt: String::new(),
            test_file_input: String::new(),
            test_files: Vec::new(),
            chat_messages: Arc::new(Mutex::new(Vec::new())),
            test_busy: Arc::new(Mutex::new(false)),
            test_semaphore: Arc::new(Semaphore::new(1)),
            thumb_cache: HashMap::new(),
            download_status: Arc::new(Mutex::new(DownloadStatus::default())),
            mcp_servers,
            new_mcp_name: String::new(),
            new_mcp_kind: "local".to_string(),
            new_mcp_target: String::new(),
            log_filter: LogFilter::All,
            log_search: String::new(),
            log_auto_scroll: true,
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

    pub fn set_toast(&mut self, msg: impl Into<String>, tone: Tone) {
        self.toast = Some((msg.into(), tone, Instant::now()));
    }

    pub fn set_dark_mode(&mut self, ctx: &egui::Context, dark: bool) {
        self.dark_mode = dark;
        apply_enterprise_theme(ctx, dark);
        self.persist_current_config();
        self.set_toast(
            if dark {
                "Switched to Dark Mode"
            } else {
                "Switched to Light Mode"
            },
            Tone::Neutral,
        );
    }

    pub fn persist_current_config(&self) {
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
            dark_mode: self.dark_mode,
        });
    }

    pub fn select_model(&mut self, model: String) {
        self.default_model = model.clone();
        *self.active_model_shared.write().unwrap() = model.clone();
        if !is_vision_model(&model) {
            if matches!(
                self.curl_kind,
                CurlKind::FormDataMulti | CurlKind::VisionOpenAI
            ) {
                self.curl_kind = CurlKind::OpenAI;
            }
            self.test_files.clear();
        }
        self.persist_current_config();
        self.logs.push(format!("Active model switched to {model}"));
    }

    pub fn build_config(&self) -> Result<BridgeConfig, String> {
        let port: u16 = self
            .port_text
            .trim()
            .parse()
            .map_err(|_| "Invalid port (expected 1-65535)".to_string())?;
        let timeout_secs: u64 = self.timeout_text.trim().parse().unwrap_or(180);

        Ok(BridgeConfig {
            host: self.host.trim().to_string(),
            port,
            opencode_bin: self.opencode_bin.trim().to_string(),
            default_model: self.default_model.trim().to_string(),
            attach_url: (!self.attach_url.trim().is_empty())
                .then(|| self.attach_url.trim().to_string()),
            daemon_password: None,
            warm_daemon: self.warm_daemon,
            workdir: PathBuf::from(self.workdir.trim()),
            timeout_secs,
            max_concurrent: 2,
            api_key: (!self.api_key.trim().is_empty()).then(|| self.api_key.trim().to_string()),
        })
    }

    pub fn toggle_server(&mut self) {
        if let Some(mut handle) = self.server.take() {
            handle.stop();
            self.set_toast("Gateway server stopped", Tone::Neutral);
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
                        let msg = format!("Gateway running at http://{}", handle.bind_addr);
                        self.server = Some(handle);
                        self.set_toast(msg, Tone::Success);
                    }
                    Err(e) => {
                        self.logs.push(format!("ERR starting server: {e}"));
                        self.set_toast(format!("Failed to bind port: {e}"), Tone::Danger);
                    }
                }
            }
            Err(e) => {
                self.logs.push(format!("ERR config: {e}"));
                self.set_toast(e, Tone::Danger);
            }
        }
    }

    pub fn refresh_models(&self, ctx: egui::Context) {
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

        logs.push("Fetching model catalog from OpenCode...");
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
                    logs.push(format!("Loaded {} models from OpenCode.", list.len()));
                    *models_arc.lock().unwrap() = list;
                }
                Err(e) => {
                    logs.push(format!("ERR loading models: {e}"));
                }
            }
            *loading_arc.lock().unwrap() = false;
            ctx.request_repaint();
        });
    }

    pub fn trigger_engine_download(&self, ctx: egui::Context) {
        {
            if self.download_status.lock().unwrap().active {
                return;
            }
        }
        let status_arc = self.download_status.clone();
        let logs = self.logs.clone();
        let models_arc = self.available_models.clone();
        let loading_arc = self.models_loading.clone();

        logs.push("Starting automatic OpenCode Engine download...");
        self.rt.spawn(async move {
            match download_and_install_opencode(status_arc.clone()).await {
                Ok((path, version)) => {
                    logs.push(format!("✓ Installed OpenCode v{version} at {:?}", path));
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
                            } else {
                                3
                            }
                        });
                        *models_arc.lock().unwrap() = list;
                    }
                    *loading_arc.lock().unwrap() = false;
                }
                Err(e) => {
                    logs.push(format!("ERR downloading engine: {e}"));
                    let mut s = status_arc.lock().unwrap();
                    s.active = false;
                    s.error = Some(e);
                }
            }
            ctx.request_repaint();
        });
    }

    pub fn send_test_prompt(&mut self, ctx: egui::Context) {
        let mut busy = self.test_busy.lock().unwrap();
        if *busy {
            return;
        }
        let cfg = match self.build_config() {
            Ok(c) => c,
            Err(e) => {
                drop(busy);
                self.set_toast(e, Tone::Danger);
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

        let user_display = if files.is_empty() {
            prompt.clone()
        } else {
            format!("{prompt}\n\n[Attached {} file(s)]", files.len())
        };

        self.chat_messages.lock().unwrap().push(ChatMessage {
            role: "user".to_string(),
            meta: "You".to_string(),
            content: user_display,
        });
        self.test_prompt.clear();

        *busy = true;
        drop(busy);

        let messages_arc = self.chat_messages.clone();
        let busy_arc = self.test_busy.clone();
        let sem = self.test_semaphore.clone();
        let logs = self.logs.clone();
        let model = cfg.default_model.clone();

        logs.push(format!("Playground -> model={model} files={}", files.len()));
        self.rt.spawn(async move {
            let start = Instant::now();
            match invoke_opencode(&cfg, &sem, &model, &prompt, &files).await {
                Ok(reply) => {
                    let ms = start.elapsed().as_millis();
                    logs.push(format!("Playground OK ({ms} ms)"));
                    messages_arc.lock().unwrap().push(ChatMessage {
                        role: "assistant".to_string(),
                        meta: format!("{model} · {ms} ms"),
                        content: reply,
                    });
                }
                Err(e) => {
                    logs.push(format!("Playground ERR: {e}"));
                    messages_arc.lock().unwrap().push(ChatMessage {
                        role: "assistant".to_string(),
                        meta: format!("{model} · Error"),
                        content: format!("Error: {e}"),
                    });
                }
            }
            *busy_arc.lock().unwrap() = false;
            ctx.request_repaint();
        });
    }

    pub fn get_or_load_thumbnail(
        &mut self,
        ctx: &egui::Context,
        path: &str,
    ) -> Option<egui::TextureHandle> {
        if let Some(cached) = self.thumb_cache.get(path) {
            return cached.clone();
        }
        let lower = path.to_lowercase();
        let is_img = lower.ends_with(".png")
            || lower.ends_with(".jpg")
            || lower.ends_with(".jpeg")
            || lower.ends_with(".webp")
            || lower.ends_with(".gif");
        let loaded = if is_img {
            image::open(path).ok().map(|img| {
                let small = img.thumbnail(96, 96).to_rgba8();
                let size = [small.width() as usize, small.height() as usize];
                let color_image = egui::ColorImage::from_rgba_unmultiplied(size, small.as_raw());
                ctx.load_texture(
                    format!("thumb_{path}"),
                    color_image,
                    egui::TextureOptions::LINEAR,
                )
            })
        } else {
            None
        };
        self.thumb_cache.insert(path.to_string(), loaded.clone());
        loaded
    }

    pub fn current_base_url(&self) -> String {
        if let Some(handle) = &self.server {
            format!("http://{}", handle.bind_addr)
        } else {
            format!("http://{}:{}", self.host.trim(), self.port_text.trim())
        }
    }

    pub fn build_curl_snippet(&self) -> String {
        let base = self.current_base_url();
        let model = self.default_model.trim();
        let auth_line = if !self.api_key.trim().is_empty() {
            format!(
                "  -H \"Authorization: Bearer {}\" \\\n",
                self.api_key.trim()
            )
        } else {
            String::new()
        };

        match self.curl_kind {
            CurlKind::FormDataMulti => format!(
                "curl -X POST {base}/chat/upload \\\n{auth_line}  -F \"model={model}\" \\\n  -F \"prompt=Analyze and compare these files\" \\\n  -F \"files=@/path/to/image1.png\" \\\n  -F \"files=@/path/to/image2.jpg\""
            ),
            CurlKind::OpenAI => format!(
                "curl -X POST {base}/v1/chat/completions \\\n  -H \"Content-Type: application/json\" \\\n{auth_line}  -d '{{\n    \"model\": \"{model}\",\n    \"messages\": [\n      {{\"role\": \"user\", \"content\": \"Hello! Explain Rust ownership concisely.\"}}\n    ]\n  }}'"
            ),
            CurlKind::ToolCalling => format!(
                "curl -X POST {base}/v1/chat/completions \\\n  -H \"Content-Type: application/json\" \\\n{auth_line}  -d '{{\n    \"model\": \"{model}\",\n    \"messages\": [{{\"role\": \"user\", \"content\": \"What is the weather in Hanoi?\"}}],\n    \"tools\": [{{\n      \"type\": \"function\",\n      \"function\": {{\n        \"name\": \"get_weather\",\n        \"description\": \"Get current weather by city\",\n        \"parameters\": {{\n          \"type\": \"object\",\n          \"properties\": {{\"city\": {{\"type\": \"string\"}}}},\n          \"required\": [\"city\"]\n        }}\n      }}\n    }}]\n  }}'"
            ),
            CurlKind::VisionOpenAI => format!(
                "curl -X POST {base}/v1/chat/completions \\\n  -H \"Content-Type: application/json\" \\\n{auth_line}  -d '{{\n    \"model\": \"{model}\",\n    \"messages\": [\n      {{\n        \"role\": \"user\",\n        \"content\": [\n          {{\"type\": \"text\", \"text\": \"Describe this image\"}},\n          {{\"type\": \"image_url\", \"image_url\": {{\"url\": \"data:image/png;base64,<BASE64_DATA>\"}}}}\n        ]\n      }}\n    ]\n  }}'"
            ),
            CurlKind::SimpleChat => format!(
                "curl -X POST {base}/chat \\\n  -H \"Content-Type: application/json\" \\\n{auth_line}  -d '{{\n    \"model\": \"{model}\",\n    \"prompt\": \"Write a prime checker function in Rust\"\n  }}'"
            ),
            CurlKind::StreamSSE => format!(
                "curl -N -X POST {base}/v1/chat/completions \\\n  -H \"Content-Type: application/json\" \\\n{auth_line}  -d '{{\n    \"model\": \"{model}\",\n    \"stream\": true,\n    \"messages\": [\n      {{\"role\": \"user\", \"content\": \"Stream a short haiku about Rust\"}}\n    ]\n  }}'"
            ),
            CurlKind::Health => format!("curl {base}/health\n\ncurl {base}/v1/models"),
        }
    }

    // Component: AppSidebar (Deep Navy Navigation)
    fn render_app_sidebar(&mut self, ctx: &egui::Context) {
        let p = Palette::from_dark(self.dark_mode);
        egui::SidePanel::left("app_sidebar")
            .resizable(false)
            .exact_width(232.0)
            .frame(
                egui::Frame::new()
                    .fill(p.sidebar_bg)
                    .stroke(Stroke::new(1.0_f32, p.sidebar_border))
                    .inner_margin(Margin::symmetric(14, 16)),
            )
            .show(ctx, |ui| {
                // Brand header
                ui.horizontal(|ui| {
                    if let Some(tex) = &self.logo_texture {
                        ui.add(
                            egui::Image::new(tex)
                                .fit_to_exact_size(Vec2::new(32.0, 32.0))
                                .corner_radius(CornerRadius::same(7)),
                        );
                        ui.add_space(6.0);
                    }
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("OpenCode Bridge")
                                .size(14.5)
                                .strong()
                                .color(p.sidebar_text),
                        );
                        ui.label(
                            RichText::new("Local AI Gateway")
                                .size(11.0)
                                .color(p.sidebar_muted),
                        );
                    });
                });

                ui.add_space(18.0);

                let sections: &[(&str, &[(ActiveTab, &str)])] = &[
                    (
                        "PLATFORM",
                        &[
                            (ActiveTab::Gateway, "Gateway"),
                            (ActiveTab::Vibecode, "Cline & Swagger"),
                            (ActiveTab::McpTools, "MCP & Tools"),
                        ],
                    ),
                    (
                        "DEVELOPER",
                        &[
                            (ActiveTab::Playground, "Playground"),
                            (ActiveTab::Inspector, "Inspector"),
                            (ActiveTab::Logs, "Live Logs"),
                        ],
                    ),
                    ("SYSTEM", &[(ActiveTab::Settings, "Settings")]),
                ];

                for (section_label, items) in sections {
                    ui.label(
                        RichText::new(*section_label)
                            .size(10.0)
                            .strong()
                            .color(p.sidebar_muted),
                    );
                    ui.add_space(4.0);
                    for (tab, label) in *items {
                        let selected = self.active_tab == *tab;
                        let fill = if selected {
                            p.sidebar_surface
                        } else {
                            Color32::TRANSPARENT
                        };
                        let stroke = if selected {
                            Stroke::new(1.0_f32, p.sidebar_border)
                        } else {
                            Stroke::NONE
                        };
                        let text_color = if selected {
                            p.sidebar_text
                        } else {
                            p.sidebar_muted
                        };
                        let btn =
                            egui::Button::new(RichText::new(*label).size(13.0).color(text_color))
                                .fill(fill)
                                .stroke(stroke)
                                .corner_radius(CornerRadius::same(RADIUS_SM))
                                .min_size(Vec2::new(ui.available_width(), 32.0));

                        if ui.add(btn).clicked() {
                            self.active_tab = *tab;
                        }
                        ui.add_space(2.0);
                    }
                    ui.add_space(12.0);
                }

                // Bottom Active Model & Author footer
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.label(
                        RichText::new("v1.1.1 · Made by Khoi Nguyen")
                            .size(10.8)
                            .color(p.sidebar_muted),
                    );
                    ui.add_space(8.0);
                    egui::Frame::new()
                        .fill(p.sidebar_surface)
                        .stroke(Stroke::new(1.0_f32, p.sidebar_border))
                        .corner_radius(CornerRadius::same(RADIUS_MD))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new("ACTIVE MODEL")
                                    .size(9.5)
                                    .strong()
                                    .color(p.sidebar_muted),
                            );
                            ui.add_space(3.0);
                            ui.label(
                                RichText::new(&self.default_model)
                                    .monospace()
                                    .size(11.0)
                                    .color(p.code_accent),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(format!(
                                    "{}:{}",
                                    self.host.trim(),
                                    self.port_text.trim()
                                ))
                                .size(11.0)
                                .color(p.sidebar_muted),
                            );
                        });
                });
            });
    }

    // Component: AppHeader (Adaptive Light / Dark Top Bar)
    fn render_app_header(&mut self, ctx: &egui::Context) {
        let p = Palette::from_dark(self.dark_mode);
        let is_running = self.server.is_some();
        let (title, subtitle) = self.active_tab.title();

        egui::TopBottomPanel::top("app_header")
            .frame(
                egui::Frame::new()
                    .fill(p.surface_bg)
                    .stroke(Stroke::new(1.0_f32, p.border_default))
                    .inner_margin(Margin::symmetric(20, 12)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(title)
                                .size(16.5)
                                .strong()
                                .color(p.ink_primary),
                        );
                        ui.label(RichText::new(subtitle).size(11.8).color(p.ink_muted));
                    });

                    ui.add_space(16.0);

                    if let Some(handle) = &self.server {
                        status_indicator(ui, "Running", Tone::Success, true);
                        if handle.warm_daemon_active {
                            status_indicator(ui, "Warm", Tone::Primary, false);
                        }
                    } else {
                        status_indicator(ui, "Stopped", Tone::Danger, true);
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if is_running {
                            if primary_button(ui, "Stop Server", p.danger, 108.0).clicked() {
                                self.confirm_stop_open = true;
                            }
                        } else if primary_button(ui, "Start Server", p.primary, 108.0).clicked() {
                            self.toggle_server();
                        }

                        if secondary_button(ui, "Swagger /docs", 108.0).clicked() {
                            if self.server.is_none() {
                                self.toggle_server();
                            }
                            let url = format!("{}/docs", self.current_base_url());
                            let _ = webbrowser::open(&url);
                            self.set_toast("Opened Swagger UI in browser", Tone::Primary);
                        }

                        let theme_label = if self.dark_mode {
                            "Light Mode"
                        } else {
                            "Dark Mode"
                        };
                        if secondary_button(ui, theme_label, 92.0).clicked() {
                            self.set_dark_mode(ctx, !self.dark_mode);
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

        // Handle drag-and-drop image/file attachments
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if !dropped.is_empty() {
            if !is_vision_model(&self.default_model) {
                self.set_toast(
                    "Active model is text-only — switch to a VISION model to attach images",
                    Tone::Warning,
                );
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
                    self.set_toast(
                        format!("Attached {added} file(s) to Playground"),
                        Tone::Success,
                    );
                }
            }
        }

        if let Some((_, _, ts)) = &self.toast {
            if ts.elapsed() > Duration::from_millis(2600) {
                self.toast = None;
            }
        }

        // Render Sidebar + Header
        self.render_app_sidebar(ctx);
        self.render_app_header(ctx);

        // ConfirmationDialog before stopping a running server
        if self.confirm_stop_open {
            if let Some(confirmed) = confirmation_dialog(
                ctx,
                "Stop Local Gateway?",
                "Active IDE agents (Cline / Roo Code), MCP clients, and in-flight requests will lose connection until you restart the server.",
                "Stop Server",
            ) {
                self.confirm_stop_open = false;
                if confirmed {
                    self.toggle_server();
                }
            }
        }

        // Main Adaptive Workspace Canvas
        let p = Palette::from_dark(self.dark_mode);
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(p.canvas_bg)
                    .inner_margin(Margin::same(20)),
            )
            .show(ctx, |ui| {
                // Engine auto-download progress banner
                let dl = self.download_status.lock().unwrap().clone();
                if dl.active {
                    egui::Frame::new()
                        .fill(p.primary_soft)
                        .stroke(Stroke::new(1.0_f32, p.primary))
                        .corner_radius(CornerRadius::same(RADIUS_MD))
                        .inner_margin(Margin::same(12))
                        .show(ui, |ui| {
                            ui.label(RichText::new(&dl.message).strong().color(p.primary));
                            ui.add_space(6.0);
                            ui.add(
                                egui::ProgressBar::new(dl.progress)
                                    .show_percentage()
                                    .animate(true),
                            );
                        });
                    ui.add_space(SPACE_MD);
                } else if let Some(err) = &dl.error {
                    egui::Frame::new()
                        .fill(p.danger_soft)
                        .stroke(Stroke::new(1.0_f32, p.danger))
                        .corner_radius(CornerRadius::same(RADIUS_MD))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("Engine download failed: {err}"))
                                        .color(p.danger),
                                );
                                if secondary_button(ui, "Retry", 70.0).clicked() {
                                    self.trigger_engine_download(ctx.clone());
                                }
                            });
                        });
                    ui.add_space(SPACE_MD);
                }

                // ToastNotification
                if let Some((msg, tone, _)) = &self.toast {
                    toast_notification(ui, msg, *tone);
                    ui.add_space(SPACE_MD);
                }

                egui::ScrollArea::vertical().show(ui, |ui| match self.active_tab {
                    ActiveTab::Gateway => render_gateway_screen(self, ui, ctx),
                    ActiveTab::Vibecode => render_vibecode_screen(self, ui, ctx),
                    ActiveTab::McpTools => render_mcp_screen(self, ui, ctx),
                    ActiveTab::Inspector => render_inspector_screen(self, ui, ctx),
                    ActiveTab::Playground => render_playground_screen(self, ui, ctx),
                    ActiveTab::Settings => render_settings_screen(self, ui, ctx),
                    ActiveTab::Logs => render_logs_screen(self, ui, ctx),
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

fn main() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1080.0, 760.0])
        .with_min_inner_size([900.0, 640.0])
        .with_title("OpenCode Local Bridge — Enterprise Local AI Gateway");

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
