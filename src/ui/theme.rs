use eframe::egui::{self, Color32, CornerRadius, Shadow, Stroke, Style};
use std::fs;

// ============================================================================
// Enterprise Design System Tokens (Linear / Vercel / Railway / Raycast inspired)
// ============================================================================

// Sidebar (Deep Navy)
pub const SIDEBAR_BG: Color32 = Color32::from_rgb(15, 23, 42); // #0F172A (Slate-900)
pub const SIDEBAR_SURFACE: Color32 = Color32::from_rgb(30, 41, 59); // #1E293B (Slate-800)
pub const SIDEBAR_BORDER: Color32 = Color32::from_rgb(51, 65, 85); // #334155 (Slate-700)
pub const SIDEBAR_TEXT: Color32 = Color32::from_rgb(241, 245, 249); // #F1F5F9
pub const SIDEBAR_MUTED: Color32 = Color32::from_rgb(148, 163, 184); // #94A3B8

// Light Workspace
pub const CANVAS_BG: Color32 = Color32::from_rgb(248, 250, 252); // #F8FAFC (Slate-50)
pub const SURFACE_BG: Color32 = Color32::from_rgb(255, 255, 255); // #FFFFFF
pub const SURFACE_MUTED: Color32 = Color32::from_rgb(241, 245, 249); // #F1F5F9 (Slate-100)
pub const BORDER_DEFAULT: Color32 = Color32::from_rgb(226, 232, 240); // #E2E8F0 (Slate-200)
pub const BORDER_STRONG: Color32 = Color32::from_rgb(203, 213, 225); // #CBD5E1 (Slate-300)

// Code / Terminal surface (high-contrast dark block inside light workspace)
pub const CODE_BG: Color32 = Color32::from_rgb(15, 23, 42); // #0F172A
pub const CODE_TEXT: Color32 = Color32::from_rgb(226, 232, 240); // #E2E8F0
pub const CODE_ACCENT: Color32 = Color32::from_rgb(125, 211, 252); // #7DD3FC

// Typography Ink
pub const INK_PRIMARY: Color32 = Color32::from_rgb(15, 23, 42); // #0F172A
pub const INK_SECONDARY: Color32 = Color32::from_rgb(71, 85, 105); // #475569
pub const INK_MUTED: Color32 = Color32::from_rgb(100, 116, 139); // #64748B

// Semantic Accents
pub const PRIMARY_BLUE: Color32 = Color32::from_rgb(37, 99, 235); // #2563EB
pub const PRIMARY_BLUE_SOFT: Color32 = Color32::from_rgb(239, 246, 255); // #EFF6FF
pub const SUCCESS_GREEN: Color32 = Color32::from_rgb(5, 150, 105); // #059669
pub const SUCCESS_SOFT: Color32 = Color32::from_rgb(236, 253, 245); // #ECFDF5
pub const DANGER_RED: Color32 = Color32::from_rgb(220, 38, 38); // #DC2626
pub const DANGER_SOFT: Color32 = Color32::from_rgb(254, 242, 242); // #FEF2F2
pub const WARNING_AMBER: Color32 = Color32::from_rgb(217, 119, 6); // #D97706
pub const WARNING_SOFT: Color32 = Color32::from_rgb(255, 251, 235); // #FFFBEB
pub const VISION_VIOLET: Color32 = Color32::from_rgb(124, 58, 237); // #7C3AED
pub const VISION_SOFT: Color32 = Color32::from_rgb(245, 243, 255); // #F5F3FF

// Spacing Scale
pub const SPACE_XS: f32 = 4.0;
pub const SPACE_SM: f32 = 8.0;
pub const SPACE_MD: f32 = 12.0;

// Radii
pub const RADIUS_SM: u8 = 6;
pub const RADIUS_MD: u8 = 8;
pub const RADIUS_LG: u8 = 10;
pub const RADIUS_PILL: u8 = 14;

pub fn card_shadow() -> Shadow {
    Shadow {
        offset: [0, 1],
        blur: 4,
        spread: 0,
        color: Color32::from_rgba_unmultiplied(15, 23, 42, 12),
    }
}

pub fn apply_enterprise_light_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::light();
    visuals.panel_fill = CANVAS_BG;
    visuals.window_fill = SURFACE_BG;
    visuals.faint_bg_color = SURFACE_MUTED;
    visuals.extreme_bg_color = SURFACE_BG;
    visuals.override_text_color = Some(INK_PRIMARY);

    // Non-interactive
    visuals.widgets.noninteractive.bg_fill = SURFACE_BG;
    visuals.widgets.noninteractive.weak_bg_fill = SURFACE_MUTED;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_DEFAULT);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, INK_PRIMARY);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(RADIUS_SM);

    // Inactive buttons / inputs
    visuals.widgets.inactive.bg_fill = SURFACE_BG;
    visuals.widgets.inactive.weak_bg_fill = SURFACE_BG;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, INK_PRIMARY);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(RADIUS_SM);

    // Hovered
    visuals.widgets.hovered.bg_fill = SURFACE_MUTED;
    visuals.widgets.hovered.weak_bg_fill = SURFACE_MUTED;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, PRIMARY_BLUE);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, INK_PRIMARY);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(RADIUS_SM);

    // Active / pressed
    visuals.widgets.active.bg_fill = PRIMARY_BLUE_SOFT;
    visuals.widgets.active.weak_bg_fill = PRIMARY_BLUE_SOFT;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, PRIMARY_BLUE);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, PRIMARY_BLUE);
    visuals.widgets.active.corner_radius = CornerRadius::same(RADIUS_SM);

    // Selection
    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(37, 99, 235, 34);
    visuals.selection.stroke = Stroke::new(1.0_f32, PRIMARY_BLUE);

    visuals.window_corner_radius = CornerRadius::same(RADIUS_LG);
    visuals.window_shadow = Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_rgba_unmultiplied(15, 23, 42, 36),
    };

    let mut style = Style::default();
    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(10.0, 6.0);
    ctx.set_style(style);
}

pub fn install_enterprise_fonts(ctx: &egui::Context) {
    let candidates: &[&str] = if cfg!(target_os = "windows") {
        &[
            "C:\\Windows\\Fonts\\segoeui.ttf",
            "C:\\Windows\\Fonts\\arial.ttf",
        ]
    } else {
        &[
            "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
            "/System/Library/Fonts/SFNS.ttf",
            "/System/Library/Fonts/Supplemental/Arial.ttf",
        ]
    };

    for path in candidates {
        if let Ok(bytes) = fs::read(path) {
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert(
                "enterprise_sans".to_owned(),
                egui::FontData::from_owned(bytes).into(),
            );
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "enterprise_sans".to_owned());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push("enterprise_sans".to_owned());
            ctx.set_fonts(fonts);
            return;
        }
    }
}
