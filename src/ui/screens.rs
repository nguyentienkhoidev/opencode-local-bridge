use crate::engine::find_existing_opencode;
use crate::server::{
    is_vision_model, resolve_opencode_bin, save_opencode_mcp_config, McpServerEntry,
};
use crate::ui::components::*;
use crate::ui::theme::*;
use crate::{CurlKind, OpenCodeDesktopApp};
use eframe::egui::{self, Color32, CornerRadius, FontId, Margin, RichText, Stroke, Vec2};
use std::path::PathBuf;

// ============================================================================
// 1. Dashboard / Gateway Screen
// ============================================================================
pub fn render_gateway_screen(app: &mut OpenCodeDesktopApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    let p = Palette::of(ui);
    let is_running = app.server.is_some();
    let engine_ready = find_existing_opencode().is_some();
    let supports_vision = is_vision_model(&app.default_model);
    let (total_req, ok_req, _, avg_ms) = app.history.stats();

    ui.columns(4, |cols| {
        status_card(
            &mut cols[0],
            "GATEWAY STATUS",
            if is_running { "Running" } else { "Stopped" },
            &app.current_base_url(),
            if is_running {
                Tone::Success
            } else {
                Tone::Danger
            },
        );
        status_card(
            &mut cols[1],
            "OPENCODE ENGINE",
            if engine_ready { "Ready" } else { "Missing" },
            if app
                .server
                .as_ref()
                .map(|s| s.warm_daemon_active)
                .unwrap_or(false)
            {
                "Warm Daemon Active"
            } else {
                "Auto-Managed Binary"
            },
            if engine_ready {
                Tone::Primary
            } else {
                Tone::Warning
            },
        );
        status_card(
            &mut cols[2],
            "ACTIVE MODALITY",
            if supports_vision {
                "Vision + Text"
            } else {
                "Text Only"
            },
            if supports_vision {
                "Multi-file / Image Ready"
            } else {
                "Select VISION model for images"
            },
            if supports_vision {
                Tone::Vision
            } else {
                Tone::Neutral
            },
        );
        status_card(
            &mut cols[3],
            "SESSION TRAFFIC",
            &format!("{total_req} reqs"),
            &format!("{ok_req} OK · Avg {avg_ms} ms"),
            Tone::Primary,
        );
    });

    ui.add_space(SPACE_MD);

    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new("Active AI Model").size(15.0).strong().color(p.ink_primary));
                ui.label(
                    RichText::new("Hot-switch models without restarting the server. cURL and Swagger update automatically.")
                        .size(12.0)
                        .color(p.ink_muted),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let loading = *app.models_loading.lock().unwrap();
                if ui
                    .add_enabled(
                        !loading,
                        egui::Button::new(
                            RichText::new(if loading { "Refreshing..." } else { "Refresh Models" })
                                .size(12.5)
                                .color(p.ink_primary),
                        )
                        .fill(p.surface_bg)
                        .stroke(Stroke::new(1.0_f32, p.border_strong))
                        .corner_radius(CornerRadius::same(RADIUS_SM))
                        .min_size(Vec2::new(118.0, 30.0)),
                    )
                    .clicked()
                {
                    app.refresh_models(ctx.clone());
                }
            });
        });

        ui.add_space(SPACE_MD);

        ui.horizontal(|ui| {
            ui.label(RichText::new("Model ID").size(12.5).color(p.ink_secondary));
            let resp = ui.add(
                egui::TextEdit::singleline(&mut app.default_model)
                    .desired_width(340.0)
                    .font(FontId::monospace(12.5)),
            );
            if resp.changed() {
                *app.active_model_shared.write().unwrap() = app.default_model.clone();
                app.persist_current_config();
            }
            if supports_vision {
                status_indicator(ui, "VISION", Tone::Vision, false);
            } else {
                status_indicator(ui, "TEXT ONLY", Tone::Neutral, false);
            }
            if copy_button(ui, ctx, "Copy ID", &app.default_model) {
                app.set_toast("Copied Model ID to clipboard", Tone::Success);
            }
        });

        ui.add_space(SPACE_MD);

        let all_models = app.available_models.lock().unwrap().clone();
        if let Some(chosen) = model_selector(
            ui,
            &all_models,
            &app.default_model,
            &mut app.model_search,
            &mut app.only_vision,
        ) {
            app.select_model(chosen);
            app.set_toast("Active model updated", Tone::Success);
        }
    });

    ui.add_space(SPACE_MD);

    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("API Quickstart & cURL")
                    .size(15.0)
                    .strong()
                    .color(p.ink_primary),
            );
            if !is_running {
                ui.add_space(SPACE_SM);
                status_indicator(ui, "SERVER STOPPED", Tone::Warning, false);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let curl = app.build_curl_snippet();
                if primary_button(ui, "Copy cURL", p.primary, 102.0).clicked() {
                    ctx.copy_text(curl);
                    app.set_toast("Copied cURL command to clipboard", Tone::Success);
                }
                if copy_button(
                    ui,
                    ctx,
                    "Copy /v1 URL",
                    &format!("{}/v1", app.current_base_url()),
                ) {
                    app.set_toast("Copied OpenAI Base URL (/v1)", Tone::Success);
                }
            });
        });

        ui.add_space(SPACE_SM);

        if !supports_vision
            && matches!(
                app.curl_kind,
                CurlKind::FormDataMulti | CurlKind::VisionOpenAI
            )
        {
            app.curl_kind = CurlKind::OpenAI;
        }

        let curl_tabs: Vec<(CurlKind, &str)> = if supports_vision {
            vec![
                (CurlKind::FormDataMulti, "Form-Data (Multi-File)"),
                (CurlKind::OpenAI, "OpenAI Chat"),
                (CurlKind::ToolCalling, "Tool Calling"),
                (CurlKind::VisionOpenAI, "OpenAI Vision"),
                (CurlKind::SimpleChat, "Simple JSON"),
                (CurlKind::StreamSSE, "SSE Stream"),
                (CurlKind::Health, "Health & Models"),
            ]
        } else {
            vec![
                (CurlKind::OpenAI, "OpenAI Chat"),
                (CurlKind::ToolCalling, "Tool Calling"),
                (CurlKind::SimpleChat, "Simple JSON"),
                (CurlKind::StreamSSE, "SSE Stream"),
                (CurlKind::Health, "Health & Models"),
            ]
        };

        ui.horizontal_wrapped(|ui| {
            for (kind, label) in curl_tabs {
                let selected = app.curl_kind == kind;
                let btn = egui::Button::new(RichText::new(label).size(12.0).color(if selected {
                    p.primary
                } else {
                    p.ink_secondary
                }))
                .fill(if selected {
                    p.primary_soft
                } else {
                    p.surface_muted
                })
                .stroke(if selected {
                    Stroke::new(1.0_f32, p.primary)
                } else {
                    Stroke::new(1.0_f32, p.border_default)
                })
                .corner_radius(CornerRadius::same(RADIUS_SM));

                if ui.add(btn).clicked() {
                    app.curl_kind = kind;
                }
            }
        });

        if app.curl_kind == CurlKind::FormDataMulti {
            ui.add_space(SPACE_XS);
            ui.label(
                RichText::new("Postman: Body -> form-data -> prompt (Text), model (Text), files (File — supports multiple images/PDFs up to 50 MB).")
                    .size(11.8)
                    .color(p.primary),
            );
        }

        ui.add_space(SPACE_SM);
        let snippet = app.build_curl_snippet();
        code_block(ui, &snippet, 7);
    });
}

// ============================================================================
// 2. Cline & Swagger Screen
// ============================================================================
pub fn render_vibecode_screen(
    app: &mut OpenCodeDesktopApp,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
) {
    let p = Palette::of(ui);
    let base_url = app.current_base_url();
    let base_v1 = format!("{base_url}/v1");
    let swagger_url = format!("{base_url}/docs");
    let spec_url = format!("{base_url}/openapi.json");
    let api_key_display = if app.api_key.trim().is_empty() {
        "opencode-local".to_string()
    } else {
        app.api_key.trim().to_string()
    };

    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("OpenAI-Compatible Configuration (Cline / Roo Code / Continue)")
                        .size(15.0)
                        .strong()
                        .color(p.ink_primary),
                );
                ui.label(
                    RichText::new(
                        "Copy these values directly into your IDE coding agent settings.",
                    )
                    .size(12.0)
                    .color(p.ink_muted),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                status_indicator(ui, "OPENAI V1 + STREAMING", Tone::Success, false);
            });
        });

        ui.add_space(SPACE_MD);

        if configuration_field(ui, ctx, "API Provider", "OpenAI Compatible", "Copy") {
            app.set_toast("Copied API Provider", Tone::Success);
        }
        ui.add_space(6.0);
        if configuration_field(ui, ctx, "Base URL", &base_v1, "Copy") {
            app.set_toast("Copied Base URL (/v1)", Tone::Success);
        }
        ui.add_space(6.0);
        if configuration_field(ui, ctx, "API Key", &api_key_display, "Copy") {
            app.set_toast("Copied API Key", Tone::Success);
        }
        ui.add_space(6.0);
        let model = app.default_model.clone();
        if configuration_field(ui, ctx, "Model ID", &model, "Copy") {
            app.set_toast("Copied Model ID", Tone::Success);
        }
        ui.add_space(6.0);
        if configuration_field(ui, ctx, "LM Studio Addr", &base_url, "Copy") {
            app.set_toast("Copied LM Studio-compatible address", Tone::Success);
        }
    });

    ui.add_space(SPACE_MD);

    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("Interactive Swagger UI & OpenAPI 3.0.3")
                        .size(15.0)
                        .strong()
                        .color(p.ink_primary),
                );
                ui.label(
                    RichText::new("Explore endpoints, test multi-file form-data uploads, and inspect live schemas.")
                        .size(12.0)
                        .color(p.ink_muted),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primary_button(ui, "Open Swagger UI", p.primary, 136.0).clicked() {
                    if app.server.is_none() {
                        app.toggle_server();
                    }
                    let _ = webbrowser::open(&swagger_url);
                    app.set_toast("Opened Swagger UI in browser", Tone::Primary);
                }
            });
        });

        ui.add_space(SPACE_MD);

        if configuration_field(ui, ctx, "Swagger UI", &swagger_url, "Copy") {
            app.set_toast("Copied Swagger UI URL", Tone::Success);
        }
        ui.add_space(6.0);
        if configuration_field(ui, ctx, "OpenAPI JSON", &spec_url, "Copy") {
            app.set_toast("Copied OpenAPI JSON URL", Tone::Success);
        }
    });
}

// ============================================================================
// 3. MCP & Tools Screen
// ============================================================================
pub fn render_mcp_screen(app: &mut OpenCodeDesktopApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    let p = Palette::of(ui);
    let is_running = app.server.is_some();
    let mcp_url = format!("{}/mcp", app.current_base_url());
    let mcp_json = format!(
        "{{\n  \"mcpServers\": {{\n    \"opencode-local-bridge\": {{\n      \"url\": \"{mcp_url}\"\n    }}\n  }}\n}}"
    );

    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("Built-in MCP Server (Streamable HTTP JSON-RPC 2.0)")
                        .size(15.0)
                        .strong()
                        .color(p.ink_primary),
                );
                ui.label(
                    RichText::new("Connect Antigravity, Cursor, Claude Desktop, or any MCP client directly to this gateway.")
                        .size(12.0)
                        .color(p.ink_muted),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                status_indicator(
                    ui,
                    if is_running { "ONLINE" } else { "OFFLINE" },
                    if is_running { Tone::Success } else { Tone::Danger },
                    true,
                );
                if primary_button(ui, "Copy MCP JSON", p.primary, 120.0).clicked() {
                    ctx.copy_text(mcp_json.clone());
                    app.set_toast("Copied MCP JSON config", Tone::Success);
                }
            });
        });

        ui.add_space(SPACE_MD);

        if configuration_field(ui, ctx, "MCP Endpoint", &mcp_url, "Copy") {
            app.set_toast("Copied MCP Endpoint URL", Tone::Success);
        }

        ui.add_space(SPACE_MD);
        ui.label(
            RichText::new("Exposed MCP Tools")
                .size(12.5)
                .strong()
                .color(p.ink_secondary),
        );
        ui.add_space(SPACE_XS);

        let supports_vision = is_vision_model(&app.default_model);
        tool_card(
            ui,
            "opencode_chat",
            "Send prompts or coding tasks to the active OpenCode model and receive structured text output.",
            "ACTIVE",
            Tone::Success,
        );
        ui.add_space(6.0);
        tool_card(
            ui,
            "opencode_list_models",
            "Query all currently available models from the managed OpenCode engine.",
            "ACTIVE",
            Tone::Primary,
        );
        ui.add_space(6.0);
        tool_card(
            ui,
            "opencode_analyze_files",
            "Analyze one or more local images (.png, .jpg, .webp) or PDFs using Vision models.",
            if supports_vision {
                "VISION ACTIVE"
            } else {
                "REQUIRES VISION MODEL"
            },
            if supports_vision {
                Tone::Vision
            } else {
                Tone::Neutral
            },
        );

        ui.add_space(SPACE_MD);
        code_block(ui, &mcp_json, 6);
    });

    ui.add_space(SPACE_MD);

    card(ui, |ui| {
        ui.label(
            RichText::new("External MCP Servers for OpenCode (opencode.json)")
                .size(15.0)
                .strong()
                .color(p.ink_primary),
        );
        ui.label(
            RichText::new(format!(
                "Configured servers are saved automatically to {}/opencode.json.",
                app.workdir
            ))
            .size(12.0)
            .color(p.ink_muted),
        );

        ui.add_space(SPACE_MD);

        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut app.new_mcp_name)
                    .hint_text("Server name (e.g. github)")
                    .desired_width(140.0),
            );
            egui::ComboBox::from_id_salt("mcp_kind_combo")
                .width(85.0)
                .selected_text(&app.new_mcp_kind)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut app.new_mcp_kind, "local".to_string(), "local");
                    ui.selectable_value(&mut app.new_mcp_kind, "remote".to_string(), "remote");
                });
            ui.add(
                egui::TextEdit::singleline(&mut app.new_mcp_target)
                    .hint_text(if app.new_mcp_kind == "remote" {
                        "https://example.com/mcp"
                    } else {
                        "npx -y @modelcontextprotocol/server-filesystem ."
                    })
                    .desired_width((ui.available_width() - 95.0).max(200.0)),
            );
            if primary_button(ui, "Add", p.primary, 72.0).clicked() {
                let name = app.new_mcp_name.trim().to_string();
                let target = app.new_mcp_target.trim().to_string();
                if !name.is_empty() && !target.is_empty() {
                    app.mcp_servers.push(McpServerEntry {
                        name,
                        kind: app.new_mcp_kind.clone(),
                        target,
                        enabled: true,
                    });
                    app.new_mcp_name.clear();
                    app.new_mcp_target.clear();
                    let wd = PathBuf::from(app.workdir.trim());
                    match save_opencode_mcp_config(&wd, &app.mcp_servers) {
                        Ok(()) => app.set_toast("Saved MCP server to opencode.json", Tone::Success),
                        Err(e) => app.set_toast(e, Tone::Danger),
                    }
                }
            }
        });

        ui.add_space(SPACE_MD);

        if app.mcp_servers.is_empty() {
            empty_state(
                ui,
                "No external MCP servers configured",
                "Add a local stdio command or remote MCP URL above to extend OpenCode capabilities.",
            );
        } else {
            let mut changed = false;
            let mut remove_idx: Option<usize> = None;
            for (i, entry) in app.mcp_servers.iter_mut().enumerate() {
                egui::Frame::new()
                    .fill(p.surface_muted)
                    .stroke(Stroke::new(1.0_f32, p.border_default))
                    .corner_radius(CornerRadius::same(RADIUS_MD))
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if ui.checkbox(&mut entry.enabled, "").changed() {
                                changed = true;
                            }
                            status_indicator(
                                ui,
                                if entry.kind == "remote" {
                                    "REMOTE"
                                } else {
                                    "LOCAL"
                                },
                                Tone::Primary,
                                false,
                            );
                            ui.label(RichText::new(&entry.name).strong().color(p.ink_primary));
                            ui.label(
                                RichText::new(&entry.target)
                                    .font(FontId::monospace(11.8))
                                    .color(p.ink_secondary),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if secondary_button(ui, "Remove", 70.0).clicked() {
                                        remove_idx = Some(i);
                                    }
                                },
                            );
                        });
                    });
                ui.add_space(4.0);
            }
            if let Some(idx) = remove_idx {
                app.mcp_servers.remove(idx);
                changed = true;
            }
            if changed {
                let wd = PathBuf::from(app.workdir.trim());
                match save_opencode_mcp_config(&wd, &app.mcp_servers) {
                    Ok(()) => app.set_toast("Updated opencode.json", Tone::Success),
                    Err(e) => app.set_toast(e, Tone::Danger),
                }
            }
        }
    });
}

// ============================================================================
// 4. Request Inspector Screen
// ============================================================================
pub fn render_inspector_screen(
    app: &mut OpenCodeDesktopApp,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
) {
    let p = Palette::of(ui);
    let (total, ok, err, avg_ms) = app.history.stats();
    let records = app.history.snapshot();

    ui.columns(4, |cols| {
        status_card(
            &mut cols[0],
            "TOTAL REQUESTS",
            &total.to_string(),
            "Last 100 tracked",
            Tone::Primary,
        );
        status_card(
            &mut cols[1],
            "SUCCEEDED",
            &ok.to_string(),
            "HTTP 200 OK",
            Tone::Success,
        );
        status_card(
            &mut cols[2],
            "FAILED",
            &err.to_string(),
            "Errors & Timeouts",
            Tone::Danger,
        );
        status_card(
            &mut cols[3],
            "AVG LATENCY",
            &format!("{avg_ms} ms"),
            "End-to-end response",
            Tone::Vision,
        );
    });

    ui.add_space(SPACE_MD);

    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("Request History ({}/100)", records.len()))
                    .size(15.0)
                    .strong()
                    .color(p.ink_primary),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if secondary_button(ui, "Clear History", 104.0).clicked() {
                    app.history.clear();
                    app.selected_req_id = None;
                }
            });
        });
        ui.add_space(SPACE_SM);

        if records.is_empty() {
            empty_state(
                ui,
                "No traffic recorded yet",
                "Send a request from cURL, Postman, Swagger UI, or Cline to inspect live payloads and latencies.",
            );
        } else {
            egui::Frame::new()
                .fill(p.surface_muted)
                .stroke(Stroke::new(1.0_f32, p.border_default))
                .corner_radius(CornerRadius::same(RADIUS_MD))
                .inner_margin(Margin::same(6))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("enterprise_inspector_list")
                        .max_height(190.0)
                        .show(ui, |ui| {
                            for rec in &records {
                                let selected = app.selected_req_id.as_deref() == Some(&rec.id);
                                let tag = if rec.ok { "200 OK" } else { "ERROR " };
                                let files_note = if rec.files_count > 0 {
                                    format!(" · {} file(s)", rec.files_count)
                                } else {
                                    String::new()
                                };
                                let label = format!(
                                    "[{}]  {}  |  {}  |  {}{}  ({} ms)",
                                    rec.time,
                                    tag,
                                    rec.endpoint,
                                    rec.model,
                                    files_note,
                                    rec.duration_ms
                                );
                                let btn = egui::Button::new(
                                    RichText::new(label)
                                        .font(FontId::monospace(12.0))
                                        .color(if rec.ok { p.ink_primary } else { p.danger }),
                                )
                                .fill(if selected {
                                    p.primary_soft
                                } else {
                                    Color32::TRANSPARENT
                                })
                                .stroke(if selected {
                                    Stroke::new(1.0_f32, p.primary)
                                } else {
                                    Stroke::NONE
                                })
                                .corner_radius(CornerRadius::same(RADIUS_SM))
                                .min_size(Vec2::new(ui.available_width(), 28.0));

                                if ui.add(btn).clicked() {
                                    app.selected_req_id = Some(rec.id.clone());
                                }
                            }
                        });
                });

            let selected_rec = app
                .selected_req_id
                .as_deref()
                .and_then(|id| records.iter().find(|r| r.id == id))
                .or_else(|| records.first());

            if let Some(rec) = selected_rec {
                ui.add_space(SPACE_MD);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "Request #{} — {} ({} ms)",
                            rec.id, rec.endpoint, rec.duration_ms
                        ))
                        .size(13.5)
                        .strong()
                        .color(p.ink_primary),
                    );
                    if rec.files_count > 0 {
                        status_indicator(
                            ui,
                            &format!("{} FILE(S)", rec.files_count),
                            Tone::Vision,
                            false,
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if copy_button(ui, ctx, "Copy Reply", &rec.reply_preview) {
                            app.set_toast("Copied response body", Tone::Success);
                        }
                    });
                });
                ui.add_space(SPACE_XS);
                ui.label(
                    RichText::new(format!("Prompt: {}", rec.prompt_preview))
                        .size(12.0)
                        .color(p.ink_secondary),
                );
                ui.add_space(SPACE_SM);
                code_block(ui, &rec.reply_preview, 7);
            }
        }
    });
}

// ============================================================================
// 5. Playground Screen
// ============================================================================
pub fn render_playground_screen(
    app: &mut OpenCodeDesktopApp,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
) {
    let p = Palette::of(ui);
    let supports_vision = is_vision_model(&app.default_model);
    let busy = *app.test_busy.lock().unwrap();

    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Interactive AI Playground")
                    .size(15.0)
                    .strong()
                    .color(p.ink_primary),
            );
            ui.add_space(SPACE_SM);
            status_indicator(ui, &app.default_model, Tone::Primary, false);
            if supports_vision {
                status_indicator(ui, "VISION", Tone::Vision, false);
            } else {
                status_indicator(ui, "TEXT ONLY", Tone::Neutral, false);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if secondary_button(ui, "Clear Chat", 88.0).clicked() {
                    app.chat_messages.lock().unwrap().clear();
                    app.test_files.clear();
                }
            });
        });

        ui.add_space(SPACE_MD);

        let messages = app.chat_messages.lock().unwrap().clone();
        egui::Frame::new()
            .fill(p.canvas_bg)
            .stroke(Stroke::new(1.0_f32, p.border_default))
            .corner_radius(CornerRadius::same(RADIUS_MD))
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("playground_chat_scroll")
                    .max_height(280.0)
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if messages.is_empty() {
                            empty_state(
                                ui,
                                "Start a conversation",
                                if supports_vision {
                                    "Ask a question or attach images/PDFs below. Press Cmd+Enter (macOS) or Ctrl+Enter (Windows) to send."
                                } else {
                                    "Ask a question below. Press Cmd+Enter (macOS) or Ctrl+Enter (Windows) to send."
                                },
                            );
                        } else {
                            for msg in &messages {
                                let is_user = msg.role == "user";
                                let fill = if is_user { p.primary } else { p.surface_bg };
                                let fg = if is_user { Color32::WHITE } else { p.ink_primary };
                                let stroke = if is_user {
                                    Stroke::NONE
                                } else {
                                    Stroke::new(1.0_f32, p.border_default)
                                };

                                egui::Frame::new()
                                    .fill(fill)
                                    .stroke(stroke)
                                    .corner_radius(CornerRadius::same(RADIUS_MD))
                                    .inner_margin(Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(if is_user { "You" } else { &msg.meta })
                                                    .size(11.0)
                                                    .strong()
                                                    .color(if is_user {
                                                        Color32::from_rgb(219, 234, 254)
                                                    } else {
                                                        p.ink_muted
                                                    }),
                                            );
                                            if !is_user {
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |ui| {
                                                        if ui
                                                            .add(
                                                                egui::Button::new(
                                                                    RichText::new("Copy")
                                                                        .size(11.0)
                                                                        .color(p.ink_secondary),
                                                                )
                                                                .frame(false),
                                                            )
                                                            .clicked()
                                                        {
                                                            ctx.copy_text(msg.content.clone());
                                                            app.set_toast(
                                                                "Copied message",
                                                                Tone::Success,
                                                            );
                                                        }
                                                    },
                                                );
                                            }
                                        });
                                        ui.add_space(4.0);
                                        ui.label(RichText::new(&msg.content).size(13.0).color(fg));
                                    });
                                ui.add_space(SPACE_SM);
                            }
                        }
                    });
            });

        ui.add_space(SPACE_MD);

        if supports_vision {
            ui.horizontal(|ui| {
                if primary_button(ui, "Attach Images / PDF...", p.vision, 165.0).clicked() {
                    if let Some(paths) = rfd::FileDialog::new()
                        .set_title("Select Images or PDF files")
                        .add_filter(
                            "Images & PDF",
                            &["png", "jpg", "jpeg", "webp", "gif", "pdf"],
                        )
                        .add_filter("All files", &["*"])
                        .pick_files()
                    {
                        let mut added = 0;
                        for p_item in paths {
                            let s = p_item.to_string_lossy().to_string();
                            if !app.test_files.contains(&s) {
                                app.test_files.push(s);
                                added += 1;
                            }
                        }
                        if added > 0 {
                            app.set_toast(format!("Attached {added} file(s)"), Tone::Success);
                        }
                    }
                }
                ui.add(
                    egui::TextEdit::singleline(&mut app.test_file_input)
                        .hint_text("Or drag & drop files onto the window / paste path...")
                        .desired_width((ui.available_width() - 150.0).max(160.0)),
                );
                if secondary_button(ui, "+ Add", 64.0).clicked() {
                    let path_str = app.test_file_input.trim().to_string();
                    if !path_str.is_empty() && !app.test_files.contains(&path_str) {
                        app.test_files.push(path_str);
                        app.test_file_input.clear();
                    }
                }
                if !app.test_files.is_empty() && secondary_button(ui, "Clear", 58.0).clicked() {
                    app.test_files.clear();
                }
            });

            if !app.test_files.is_empty() {
                ui.add_space(SPACE_SM);
                let mut remove_idx: Option<usize> = None;
                let files_clone = app.test_files.clone();
                ui.horizontal_wrapped(|ui| {
                    for (idx, path) in files_clone.iter().enumerate() {
                        let short = PathBuf::from(path)
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| path.clone());
                        let thumb = app.get_or_load_thumbnail(ctx, path);
                        egui::Frame::new()
                            .fill(p.surface_muted)
                            .stroke(Stroke::new(1.0_f32, p.border_strong))
                            .corner_radius(CornerRadius::same(RADIUS_MD))
                            .inner_margin(Margin::same(6))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    if let Some(tex) = thumb {
                                        ui.add(
                                            egui::Image::new(&tex)
                                                .fit_to_exact_size(Vec2::new(34.0, 34.0))
                                                .corner_radius(CornerRadius::same(4)),
                                        );
                                    }
                                    ui.label(RichText::new(short).size(11.5).color(p.ink_primary));
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("✕").size(11.0).color(p.danger),
                                            )
                                            .frame(false),
                                        )
                                        .clicked()
                                    {
                                        remove_idx = Some(idx);
                                    }
                                });
                            });
                    }
                });
                if let Some(i) = remove_idx {
                    app.test_files.remove(i);
                }
            }
            ui.add_space(SPACE_SM);
        }

        let input_resp = ui.add(
            egui::TextEdit::multiline(&mut app.test_prompt)
                .desired_rows(3)
                .desired_width(f32::INFINITY)
                .hint_text("Type your message... (Cmd+Enter / Ctrl+Enter to send)"),
        );

        let shortcut_send = input_resp.has_focus()
            && ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter));

        ui.add_space(SPACE_SM);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Shortcut: Cmd/Ctrl + Enter to send")
                    .size(11.5)
                    .color(p.ink_muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let send_clicked = ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(
                            RichText::new(if busy {
                                "Generating..."
                            } else {
                                "Send Message"
                            })
                            .size(12.5)
                            .strong()
                            .color(Color32::WHITE),
                        )
                        .fill(p.primary)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(RADIUS_SM))
                        .min_size(Vec2::new(130.0, 32.0)),
                    )
                    .clicked();

                if (send_clicked || shortcut_send) && !busy {
                    app.send_test_prompt(ctx.clone());
                }
            });
        });
    });
}

// ============================================================================
// 6. Settings Screen
// ============================================================================
pub fn render_settings_screen(
    app: &mut OpenCodeDesktopApp,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
) {
    let p = Palette::of(ui);
    let is_running = app.server.is_some();
    let dl = app.download_status.lock().unwrap().clone();

    // Section 1: OpenCode Engine
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("OpenCode Engine Management")
                        .size(15.0)
                        .strong()
                        .color(p.ink_primary),
                );
                ui.label(
                    RichText::new(
                        "Automatically managed per platform (macOS Universal & Windows x64).",
                    )
                    .size(12.0)
                    .color(p.ink_muted),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(
                        !dl.active,
                        egui::Button::new(
                            RichText::new(if dl.active {
                                "Downloading..."
                            } else {
                                "Update OpenCode Engine"
                            })
                            .size(12.5)
                            .strong()
                            .color(Color32::WHITE),
                        )
                        .fill(p.primary)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(RADIUS_SM))
                        .min_size(Vec2::new(172.0, 30.0)),
                    )
                    .clicked()
                {
                    app.trigger_engine_download(ctx.clone());
                }
            });
        });
        ui.add_space(SPACE_SM);
        let resolved = resolve_opencode_bin(&app.opencode_bin);
        if configuration_field(ui, ctx, "Resolved Binary", &resolved, "Copy") {
            app.set_toast("Copied OpenCode binary path", Tone::Success);
        }
    });

    ui.add_space(SPACE_MD);

    // Section 2: Appearance (Light / Dark Mode)
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new("Appearance").size(15.0).strong().color(p.ink_primary));
                ui.label(
                    RichText::new("Switch between Light Mode (clean workspace) and Dark Mode (obsidian slate).")
                        .size(12.0)
                        .color(p.ink_muted),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let dark_btn = egui::Button::new(
                    RichText::new("Dark Mode")
                        .size(12.5)
                        .color(if app.dark_mode { Color32::WHITE } else { p.ink_primary }),
                )
                .fill(if app.dark_mode { p.primary } else { p.surface_muted })
                .stroke(Stroke::new(1.0_f32, if app.dark_mode { p.primary } else { p.border_strong }))
                .corner_radius(CornerRadius::same(RADIUS_SM))
                .min_size(Vec2::new(96.0, 30.0));

                if ui.add(dark_btn).clicked() && !app.dark_mode {
                    app.set_dark_mode(ctx, true);
                }

                let light_btn = egui::Button::new(
                    RichText::new("Light Mode")
                        .size(12.5)
                        .color(if !app.dark_mode { Color32::WHITE } else { p.ink_primary }),
                )
                .fill(if !app.dark_mode { p.primary } else { p.surface_muted })
                .stroke(Stroke::new(1.0_f32, if !app.dark_mode { p.primary } else { p.border_strong }))
                .corner_radius(CornerRadius::same(RADIUS_SM))
                .min_size(Vec2::new(96.0, 30.0));

                if ui.add(light_btn).clicked() && app.dark_mode {
                    app.set_dark_mode(ctx, false);
                }
            });
        });
    });

    ui.add_space(SPACE_MD);

    // Section 3: Gateway & Application Preferences
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Gateway & Security Configuration")
                    .size(15.0)
                    .strong()
                    .color(p.ink_primary),
            );
            if is_running {
                ui.add_space(SPACE_SM);
                status_indicator(
                    ui,
                    "STOP SERVER TO EDIT NETWORK FIELDS",
                    Tone::Warning,
                    false,
                );
            }
        });
        ui.add_space(SPACE_MD);

        egui::Grid::new("enterprise_settings_grid")
            .num_columns(2)
            .spacing([18.0, 10.0])
            .show(ui, |ui| {
                ui.label(RichText::new("Host & Port").color(p.ink_secondary));
                ui.horizontal(|ui| {
                    ui.add_enabled(
                        !is_running,
                        egui::TextEdit::singleline(&mut app.host).desired_width(140.0),
                    );
                    ui.label(":");
                    ui.add_enabled(
                        !is_running,
                        egui::TextEdit::singleline(&mut app.port_text).desired_width(80.0),
                    );
                });
                ui.end_row();

                ui.label(RichText::new("OpenCode Binary").color(p.ink_secondary));
                ui.add_enabled(
                    !is_running,
                    egui::TextEdit::singleline(&mut app.opencode_bin).desired_width(340.0),
                );
                ui.end_row();

                ui.label(RichText::new("Attach URL (optional)").color(p.ink_secondary));
                ui.add_enabled(
                    !is_running,
                    egui::TextEdit::singleline(&mut app.attach_url)
                        .hint_text("http://127.0.0.1:4096 (overrides Warm Daemon)")
                        .desired_width(340.0),
                );
                ui.end_row();

                ui.label(RichText::new("Sandbox Directory").color(p.ink_secondary));
                ui.add_enabled(
                    !is_running,
                    egui::TextEdit::singleline(&mut app.workdir).desired_width(340.0),
                );
                ui.end_row();

                ui.label(RichText::new("Request Timeout (s)").color(p.ink_secondary));
                ui.add_enabled(
                    !is_running,
                    egui::TextEdit::singleline(&mut app.timeout_text).desired_width(90.0),
                );
                ui.end_row();

                ui.label(RichText::new("Bearer API Key").color(p.ink_secondary));
                ui.add_enabled(
                    !is_running,
                    egui::TextEdit::singleline(&mut app.api_key)
                        .password(true)
                        .hint_text("Optional — leave blank for local no-auth access")
                        .desired_width(340.0),
                );
                ui.end_row();

                ui.label(RichText::new("Startup Preference").color(p.ink_secondary));
                ui.checkbox(
                    &mut app.auto_start_server,
                    "Auto-start Gateway Server on app launch",
                );
                ui.end_row();

                ui.label(RichText::new("Performance").color(p.ink_secondary));
                ui.add_enabled(
                    !is_running,
                    egui::Checkbox::new(
                        &mut app.warm_daemon,
                        "Warm Daemon (run background `opencode serve` for lower latency)",
                    ),
                );
                ui.end_row();
            });

        ui.add_space(SPACE_MD);
        ui.horizontal(|ui| {
            if primary_button(ui, "Save Configuration", p.success, 150.0).clicked() {
                app.persist_current_config();
                app.set_toast(
                    "Configuration saved to ~/.opencode-local-bridge/config.json",
                    Tone::Success,
                );
            }
        });
    });
}

// ============================================================================
// 7. Live Logs Screen
// ============================================================================
pub fn render_logs_screen(app: &mut OpenCodeDesktopApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    let p = Palette::of(ui);
    let lines = app.logs.snapshot();
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("Live Gateway Logs ({} entries)", lines.len()))
                    .size(15.0)
                    .strong()
                    .color(p.ink_primary),
            );
        });
        ui.add_space(SPACE_SM);

        let (cleared, copied) = log_viewer(
            ui,
            ctx,
            &lines,
            &mut app.log_filter,
            &mut app.log_search,
            &mut app.log_auto_scroll,
        );
        if cleared {
            app.logs.clear();
            app.set_toast("Logs cleared", Tone::Neutral);
        }
        if copied {
            app.set_toast("Copied logs to clipboard", Tone::Success);
        }
    });
}
