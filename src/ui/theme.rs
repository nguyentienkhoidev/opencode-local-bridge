use eframe::egui::{self, Color32, CornerRadius, Shadow, Stroke, Style};
use std::fs;

// ============================================================================
// Enterprise Design System Tokens (Light & Dark Modes)
// ============================================================================

// Spacing Scale
pub const SPACE_XS: f32 = 4.0;
pub const SPACE_SM: f32 = 8.0;
pub const SPACE_MD: f32 = 12.0;

// Radii
pub const RADIUS_SM: u8 = 6;
pub const RADIUS_MD: u8 = 8;
pub const RADIUS_LG: u8 = 10;
pub const RADIUS_PILL: u8 = 14;

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    // Sidebar
    pub sidebar_bg: Color32,
    pub sidebar_surface: Color32,
    pub sidebar_border: Color32,
    pub sidebar_text: Color32,
    pub sidebar_muted: Color32,
    // Workspace
    pub canvas_bg: Color32,
    pub surface_bg: Color32,
    pub surface_muted: Color32,
    pub border_default: Color32,
    pub border_strong: Color32,
    // Code block
    pub code_bg: Color32,
    pub code_text: Color32,
    pub code_accent: Color32,
    // Typography
    pub ink_primary: Color32,
    pub ink_secondary: Color32,
    pub ink_muted: Color32,
    // Semantic accents
    pub primary: Color32,
    pub primary_soft: Color32,
    pub success: Color32,
    pub success_soft: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub warning: Color32,
    pub warning_soft: Color32,
    pub vision: Color32,
    pub vision_soft: Color32,
}

impl Palette {
    pub fn light() -> Self {
        Self {
            dark: false,
            sidebar_bg: Color32::from_rgb(15, 23, 42), // #0F172A
            sidebar_surface: Color32::from_rgb(30, 41, 59), // #1E293B
            sidebar_border: Color32::from_rgb(51, 65, 85), // #334155
            sidebar_text: Color32::from_rgb(241, 245, 249), // #F1F5F9
            sidebar_muted: Color32::from_rgb(148, 163, 184), // #94A3B8
            canvas_bg: Color32::from_rgb(248, 250, 252), // #F8FAFC
            surface_bg: Color32::from_rgb(255, 255, 255), // #FFFFFF
            surface_muted: Color32::from_rgb(241, 245, 249), // #F1F5F9
            border_default: Color32::from_rgb(226, 232, 240), // #E2E8F0
            border_strong: Color32::from_rgb(203, 213, 225), // #CBD5E1
            code_bg: Color32::from_rgb(15, 23, 42),    // #0F172A
            code_text: Color32::from_rgb(226, 232, 240), // #E2E8F0
            code_accent: Color32::from_rgb(125, 211, 252), // #7DD3FC
            ink_primary: Color32::from_rgb(15, 23, 42), // #0F172A
            ink_secondary: Color32::from_rgb(71, 85, 105), // #475569
            ink_muted: Color32::from_rgb(100, 116, 139), // #64748B
            primary: Color32::from_rgb(37, 99, 235),   // #2563EB
            primary_soft: Color32::from_rgb(239, 246, 255), // #EFF6FF
            success: Color32::from_rgb(5, 150, 105),   // #059669
            success_soft: Color32::from_rgb(236, 253, 245), // #ECFDF5
            danger: Color32::from_rgb(220, 38, 38),    // #DC2626
            danger_soft: Color32::from_rgb(254, 242, 242), // #FEF2F2
            warning: Color32::from_rgb(217, 119, 6),   // #D97706
            warning_soft: Color32::from_rgb(255, 251, 235), // #FFFBEB
            vision: Color32::from_rgb(124, 58, 237),   // #7C3AED
            vision_soft: Color32::from_rgb(245, 243, 255), // #F5F3FF
        }
    }

    pub fn dark() -> Self {
        Self {
            dark: true,
            sidebar_bg: Color32::from_rgb(11, 17, 32), // #0B1120
            sidebar_surface: Color32::from_rgb(23, 33, 54), // #172136
            sidebar_border: Color32::from_rgb(45, 58, 82), // #2D3A52
            sidebar_text: Color32::from_rgb(241, 245, 249), // #F1F5F9
            sidebar_muted: Color32::from_rgb(148, 163, 184), // #94A3B8
            canvas_bg: Color32::from_rgb(15, 23, 42),  // #0F172A
            surface_bg: Color32::from_rgb(22, 31, 48), // #161F30
            surface_muted: Color32::from_rgb(30, 41, 59), // #1E293B
            border_default: Color32::from_rgb(51, 65, 85), // #334155
            border_strong: Color32::from_rgb(71, 85, 105), // #475569
            code_bg: Color32::from_rgb(9, 13, 22),     // #090D16
            code_text: Color32::from_rgb(226, 232, 240), // #E2E8F0
            code_accent: Color32::from_rgb(125, 211, 252), // #7DD3FC
            ink_primary: Color32::from_rgb(241, 245, 249), // #F1F5F9
            ink_secondary: Color32::from_rgb(203, 213, 225), // #CBD5E1
            ink_muted: Color32::from_rgb(148, 163, 184), // #94A3B8
            primary: Color32::from_rgb(59, 130, 246),  // #3B82F6
            primary_soft: Color32::from_rgb(23, 37, 84), // #172554
            success: Color32::from_rgb(16, 185, 129),  // #10B981
            success_soft: Color32::from_rgb(6, 55, 42), // #06372A
            danger: Color32::from_rgb(248, 113, 113),  // #F87171
            danger_soft: Color32::from_rgb(69, 16, 22), // #451016
            warning: Color32::from_rgb(251, 191, 36),  // #FBBF24
            warning_soft: Color32::from_rgb(66, 40, 8), // #422808
            vision: Color32::from_rgb(167, 139, 250),  // #A78BFA
            vision_soft: Color32::from_rgb(46, 22, 84), // #2E1654
        }
    }

    pub fn from_dark(dark_mode: bool) -> Self {
        if dark_mode {
            Self::dark()
        } else {
            Self::light()
        }
    }

    pub fn of(ui: &egui::Ui) -> Self {
        Self::from_dark(ui.visuals().dark_mode)
    }

    pub fn card_shadow(self) -> Shadow {
        Shadow {
            offset: [0, 1],
            blur: if self.dark { 6 } else { 4 },
            spread: 0,
            color: Color32::from_rgba_unmultiplied(0, 0, 0, if self.dark { 55 } else { 12 }),
        }
    }
}

pub fn apply_enterprise_theme(ctx: &egui::Context, dark_mode: bool) {
    let p = Palette::from_dark(dark_mode);
    let mut visuals = if dark_mode {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    visuals.panel_fill = p.canvas_bg;
    visuals.window_fill = p.surface_bg;
    visuals.faint_bg_color = p.surface_muted;
    visuals.extreme_bg_color = if dark_mode { p.code_bg } else { p.surface_bg };
    visuals.override_text_color = Some(p.ink_primary);

    visuals.widgets.noninteractive.bg_fill = p.surface_bg;
    visuals.widgets.noninteractive.weak_bg_fill = p.surface_muted;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border_default);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.ink_primary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(RADIUS_SM);

    visuals.widgets.inactive.bg_fill = p.surface_bg;
    visuals.widgets.inactive.weak_bg_fill = p.surface_muted;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border_strong);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.ink_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(RADIUS_SM);

    visuals.widgets.hovered.bg_fill = p.surface_muted;
    visuals.widgets.hovered.weak_bg_fill = p.surface_muted;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.primary);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.ink_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(RADIUS_SM);

    visuals.widgets.active.bg_fill = p.primary_soft;
    visuals.widgets.active.weak_bg_fill = p.primary_soft;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.primary);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.primary);
    visuals.widgets.active.corner_radius = CornerRadius::same(RADIUS_SM);

    visuals.selection.bg_fill =
        Color32::from_rgba_unmultiplied(59, 130, 246, if dark_mode { 70 } else { 34 });
    visuals.selection.stroke = Stroke::new(1.0_f32, p.primary);

    visuals.window_corner_radius = CornerRadius::same(RADIUS_LG);
    visuals.window_shadow = Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_rgba_unmultiplied(0, 0, 0, if dark_mode { 110 } else { 36 }),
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
