use crate::server::is_vision_model;
use crate::ui::theme::*;
use eframe::egui::{self, Color32, CornerRadius, FontId, Margin, RichText, Stroke, Vec2};

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Primary,
    Success,
    Danger,
    Warning,
    Vision,
    Neutral,
}

impl Tone {
    pub fn colors(self) -> (Color32, Color32) {
        match self {
            Tone::Primary => (PRIMARY_BLUE, PRIMARY_BLUE_SOFT),
            Tone::Success => (SUCCESS_GREEN, SUCCESS_SOFT),
            Tone::Danger => (DANGER_RED, DANGER_SOFT),
            Tone::Warning => (WARNING_AMBER, WARNING_SOFT),
            Tone::Vision => (VISION_VIOLET, VISION_SOFT),
            Tone::Neutral => (INK_SECONDARY, SURFACE_MUTED),
        }
    }
}

/// Reusable elevated Enterprise card container.
pub fn card(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(SURFACE_BG)
        .stroke(Stroke::new(1.0_f32, BORDER_DEFAULT))
        .corner_radius(CornerRadius::same(RADIUS_LG))
        .shadow(card_shadow())
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui);
        });
}

/// Component: StatusIndicator — semantic status pill with optional dot.
pub fn status_indicator(ui: &mut egui::Ui, label: &str, tone: Tone, show_dot: bool) {
    let (fg, bg) = tone.colors();
    let border = Color32::from_rgba_unmultiplied(fg.r(), fg.g(), fg.b(), 65);
    egui::Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(RADIUS_PILL))
        .inner_margin(Margin::symmetric(9, 3))
        .show(ui, |ui| {
            let text = if show_dot {
                format!("●  {label}")
            } else {
                label.to_string()
            };
            ui.label(RichText::new(text).size(11.0).strong().color(fg));
        });
}

/// Component: StatusCard — clean metric/KPI card.
pub fn status_card(ui: &mut egui::Ui, title: &str, value: &str, subtitle: &str, tone: Tone) {
    let (fg, _) = tone.colors();
    egui::Frame::new()
        .fill(SURFACE_BG)
        .stroke(Stroke::new(1.0_f32, BORDER_DEFAULT))
        .corner_radius(CornerRadius::same(RADIUS_LG))
        .shadow(card_shadow())
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).size(11.0).strong().color(INK_MUTED));
            ui.add_space(6.0);
            ui.label(RichText::new(value).size(18.0).strong().color(fg));
            ui.add_space(3.0);
            ui.label(RichText::new(subtitle).size(11.5).color(INK_SECONDARY));
        });
}

/// Primary filled Enterprise button.
pub fn primary_button(ui: &mut egui::Ui, label: &str, fill: Color32, min_w: f32) -> egui::Response {
    ui.add(
        egui::Button::new(
            RichText::new(label)
                .size(12.5)
                .strong()
                .color(Color32::WHITE),
        )
        .fill(fill)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(RADIUS_SM))
        .min_size(Vec2::new(min_w, 30.0)),
    )
}

/// Secondary outlined Enterprise button.
pub fn secondary_button(ui: &mut egui::Ui, label: &str, min_w: f32) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(12.5).color(INK_PRIMARY))
            .fill(SURFACE_BG)
            .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
            .corner_radius(CornerRadius::same(RADIUS_SM))
            .min_size(Vec2::new(min_w, 30.0)),
    )
}

/// Component: CopyButton — copies text to clipboard and returns true if clicked.
pub fn copy_button(ui: &mut egui::Ui, ctx: &egui::Context, label: &str, value: &str) -> bool {
    if secondary_button(ui, label, 78.0).clicked() {
        ctx.copy_text(value.to_string());
        true
    } else {
        false
    }
}

/// Component: ConfigurationField — labeled monospace config row with inline CopyButton.
pub fn configuration_field(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    label: &str,
    value: &str,
    copy_label: &str,
) -> bool {
    let mut copied = false;
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(130.0, 28.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.label(RichText::new(label).size(12.5).color(INK_SECONDARY));
            },
        );
        egui::Frame::new()
            .fill(SURFACE_MUTED)
            .stroke(Stroke::new(1.0_f32, BORDER_DEFAULT))
            .corner_radius(CornerRadius::same(RADIUS_SM))
            .inner_margin(Margin::symmetric(10, 5))
            .show(ui, |ui| {
                ui.set_min_width((ui.available_width() - 96.0).max(180.0));
                ui.label(
                    RichText::new(value)
                        .font(FontId::monospace(12.5))
                        .color(INK_PRIMARY),
                );
            });
        if copy_button(ui, ctx, copy_label, value) {
            copied = true;
        }
    });
    copied
}

/// Component: CodeBlock — dark high-contrast terminal block inside light workspace.
pub fn code_block(ui: &mut egui::Ui, code: &str, rows: usize) {
    egui::Frame::new()
        .fill(CODE_BG)
        .stroke(Stroke::new(1.0_f32, SIDEBAR_BORDER))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::multiline(&mut code.to_string().as_str())
                    .font(FontId::monospace(12.5))
                    .text_color(CODE_ACCENT)
                    .desired_width(f32::INFINITY)
                    .desired_rows(rows)
                    .frame(false),
            );
        });
}

/// Component: ToolCard — enterprise card describing an MCP tool or integration capability.
pub fn tool_card(
    ui: &mut egui::Ui,
    name: &str,
    description: &str,
    badge_text: &str,
    badge_tone: Tone,
) {
    egui::Frame::new()
        .fill(SURFACE_MUTED)
        .stroke(Stroke::new(1.0_f32, BORDER_DEFAULT))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(name)
                        .font(FontId::monospace(12.5))
                        .strong()
                        .color(INK_PRIMARY),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    status_indicator(ui, badge_text, badge_tone, false);
                });
            });
            ui.add_space(4.0);
            ui.label(RichText::new(description).size(12.0).color(INK_SECONDARY));
        });
}

/// Component: EmptyState — clean centered placeholder when a list has no items.
pub fn empty_state(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    egui::Frame::new()
        .fill(SURFACE_MUTED)
        .stroke(Stroke::new(1.0_f32, BORDER_DEFAULT))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .inner_margin(Margin::symmetric(20, 24))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(title).size(13.5).strong().color(INK_PRIMARY));
                ui.add_space(4.0);
                ui.label(RichText::new(subtitle).size(12.0).color(INK_MUTED));
            });
        });
}

/// Component: ModelSelector — searchable, filterable hot-switch model picker.
/// Returns `Some(selected_model)` if the user clicked a model.
pub fn model_selector(
    ui: &mut egui::Ui,
    models: &[String],
    active_model: &str,
    search: &mut String,
    only_vision: &mut bool,
) -> Option<String> {
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(search)
                .hint_text("Search models (deepseek, free, mimo, nemotron...)")
                .desired_width(280.0),
        );
        for chip in ["", "deepseek", "free", "mimo"] {
            let label = if chip.is_empty() { "All" } else { chip };
            let active = !*only_vision && search.eq_ignore_ascii_case(chip);
            if ui
                .selectable_label(active, RichText::new(label).size(12.0))
                .clicked()
            {
                *only_vision = false;
                *search = chip.to_string();
            }
        }
        if ui
            .selectable_label(
                *only_vision,
                RichText::new("Vision Only").size(12.0).color(VISION_VIOLET),
            )
            .clicked()
        {
            *only_vision = !*only_vision;
        }
    });

    ui.add_space(SPACE_SM);

    let q = search.trim().to_lowercase();
    let filtered: Vec<&String> = models
        .iter()
        .filter(|m| {
            let match_q = q.is_empty() || m.to_lowercase().contains(&q);
            let match_v = !*only_vision || is_vision_model(m);
            match_q && match_v
        })
        .collect();

    let mut chosen: Option<String> = None;

    if filtered.is_empty() {
        empty_state(
            ui,
            "No matching models",
            "Adjust your search filter or click Refresh Models to reload from OpenCode.",
        );
        return None;
    }

    egui::Frame::new()
        .fill(SURFACE_MUTED)
        .stroke(Stroke::new(1.0_f32, BORDER_DEFAULT))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .inner_margin(Margin::same(6))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("enterprise_model_list")
                .max_height(155.0)
                .show(ui, |ui| {
                    for m in filtered {
                        let selected = active_model == m.as_str();
                        let is_free = m.to_lowercase().contains("free");
                        let has_vision = is_vision_model(m);
                        let reserve = (if is_free { 58.0 } else { 0.0 })
                            + (if has_vision { 68.0 } else { 0.0 });

                        ui.horizontal(|ui| {
                            let row_fill = if selected {
                                PRIMARY_BLUE_SOFT
                            } else {
                                Color32::TRANSPARENT
                            };
                            let row_stroke = if selected {
                                Stroke::new(1.0_f32, PRIMARY_BLUE)
                            } else {
                                Stroke::NONE
                            };
                            let text_color = if selected { PRIMARY_BLUE } else { INK_PRIMARY };
                            let prefix = if selected { "●  " } else { "○  " };

                            let btn = egui::Button::new(
                                RichText::new(format!("{prefix}{m}"))
                                    .font(FontId::monospace(12.2))
                                    .color(text_color),
                            )
                            .fill(row_fill)
                            .stroke(row_stroke)
                            .corner_radius(CornerRadius::same(RADIUS_SM))
                            .min_size(Vec2::new((ui.available_width() - reserve).max(200.0), 28.0));

                            if ui.add(btn).clicked() {
                                chosen = Some(m.clone());
                            }
                            if has_vision {
                                status_indicator(ui, "VISION", Tone::Vision, false);
                            }
                            if is_free {
                                status_indicator(ui, "FREE", Tone::Primary, false);
                            }
                        });
                    }
                });
        });

    chosen
}

#[derive(Clone, Copy, PartialEq)]
pub enum LogFilter {
    All,
    Ok,
    Error,
    Info,
}

/// Component: LogViewer — level filtering, keyword search, auto-scroll, copy & clear.
pub fn log_viewer(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    lines: &[String],
    filter: &mut LogFilter,
    search: &mut String,
    auto_scroll: &mut bool,
) -> (bool, bool) {
    let mut cleared = false;
    let mut copied = false;

    ui.horizontal(|ui| {
        for (f, label) in [
            (LogFilter::All, "All"),
            (LogFilter::Ok, "Success"),
            (LogFilter::Error, "Errors"),
            (LogFilter::Info, "Info"),
        ] {
            if ui
                .selectable_label(*filter == f, RichText::new(label).size(12.0))
                .clicked()
            {
                *filter = f;
            }
        }
        ui.add(
            egui::TextEdit::singleline(search)
                .hint_text("Search logs...")
                .desired_width(210.0),
        );
        ui.checkbox(auto_scroll, "Auto-scroll");

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if secondary_button(ui, "Clear", 64.0).clicked() {
                cleared = true;
            }
            if secondary_button(ui, "Copy Logs", 86.0).clicked() {
                ctx.copy_text(lines.join("\n"));
                copied = true;
            }
        });
    });

    ui.add_space(SPACE_SM);

    let q = search.trim().to_lowercase();
    let visible: Vec<&String> = lines
        .iter()
        .filter(|line| {
            let is_err = line.contains("ERR") || line.contains("Lỗi") || line.contains("lỗi");
            let is_ok = line.contains("OK") || line.contains("đã mở") || line.contains("✓");
            let level_ok = match *filter {
                LogFilter::All => true,
                LogFilter::Ok => is_ok && !is_err,
                LogFilter::Error => is_err,
                LogFilter::Info => !is_ok && !is_err,
            };
            let search_ok = q.is_empty() || line.to_lowercase().contains(&q);
            level_ok && search_ok
        })
        .collect();

    egui::Frame::new()
        .fill(CODE_BG)
        .stroke(Stroke::new(1.0_f32, SIDEBAR_BORDER))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("enterprise_log_viewer")
                .max_height(430.0)
                .stick_to_bottom(*auto_scroll)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if visible.is_empty() {
                        ui.label(
                            RichText::new("No log entries match the current filter.")
                                .monospace()
                                .size(12.0)
                                .color(SIDEBAR_MUTED),
                        );
                    } else {
                        for line in visible {
                            let color = if line.contains("ERR") || line.contains("Lỗi") {
                                Color32::from_rgb(248, 113, 113)
                            } else if line.contains("OK")
                                || line.contains("đã mở")
                                || line.contains("✓")
                            {
                                Color32::from_rgb(52, 211, 153)
                            } else {
                                CODE_TEXT
                            };
                            ui.label(RichText::new(line).monospace().size(12.0).color(color));
                        }
                    }
                });
        });

    (cleared, copied)
}

/// Component: ConfirmationDialog — modal confirmation before destructive actions.
/// Returns `Some(true)` if confirmed, `Some(false)` if cancelled, `None` if still open.
pub fn confirmation_dialog(
    ctx: &egui::Context,
    title: &str,
    message: &str,
    confirm_label: &str,
) -> Option<bool> {
    let mut decision = None;
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .fixed_size(Vec2::new(380.0, 120.0))
        .show(ctx, |ui| {
            ui.add_space(4.0);
            ui.label(RichText::new(message).size(13.0).color(INK_SECONDARY));
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if primary_button(ui, confirm_label, DANGER_RED, 110.0).clicked() {
                        decision = Some(true);
                    }
                    if secondary_button(ui, "Cancel", 80.0).clicked() {
                        decision = Some(false);
                    }
                });
            });
        });
    decision
}

/// Component: ToastNotification — subtle enterprise status toast banner.
pub fn toast_notification(ui: &mut egui::Ui, msg: &str, tone: Tone) {
    let (fg, bg) = tone.colors();
    egui::Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, fg))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(msg).size(12.5).strong().color(fg));
        });
}
