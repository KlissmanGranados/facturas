use egui::{Color32, CornerRadius, FontFamily, FontId, Shadow, Stroke, TextStyle, Visuals};

use crate::domain::ThemeMode;

pub const SPACE_XS: f32 = 4.0;
pub const SPACE_SM: f32 = 8.0;
pub const SPACE_MD: f32 = 16.0;
pub const SPACE_LG: f32 = 24.0;

pub const RADIUS_SM: u8 = 6;
pub const RADIUS_MD: u8 = 8;
pub const RADIUS_LG: u8 = 10;

pub const NAV_HEIGHT: f32 = 56.0;
pub const ACCOUNT_BAR_HEIGHT: f32 = 40.0;

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub nav: Color32,
    pub surface: Color32,
    pub surface_alt: Color32,
    pub border: Color32,
    pub text: Color32,
    pub text_muted: Color32,
    pub text_faint: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_soft: Color32,
    pub on_accent: Color32,
    pub success: Color32,
    pub success_soft: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub warning: Color32,
    pub warning_soft: Color32,
    pub canvas: Color32,
    pub paper: Color32,
    pub paper_border: Color32,
    pub paper_text: Color32,
    pub paper_muted: Color32,
    pub paper_accent: Color32,
    pub paper_soft: Color32,
}

const PAPER: Color32 = Color32::WHITE;
const PAPER_BORDER: Color32 = Color32::from_rgb(226, 230, 236);
const PAPER_TEXT: Color32 = Color32::from_rgb(28, 32, 44);
const PAPER_MUTED: Color32 = Color32::from_rgb(105, 113, 128);
const PAPER_ACCENT: Color32 = Color32::from_rgb(0, 48, 135);
const PAPER_SOFT: Color32 = Color32::from_rgb(246, 248, 251);

impl Palette {
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self {
                bg: Color32::from_rgb(17, 19, 23),
                nav: Color32::from_rgb(23, 26, 31),
                surface: Color32::from_rgb(27, 30, 36),
                surface_alt: Color32::from_rgb(35, 39, 46),
                border: Color32::from_rgb(50, 55, 64),
                text: Color32::from_rgb(232, 234, 238),
                text_muted: Color32::from_rgb(160, 167, 179),
                text_faint: Color32::from_rgb(115, 123, 136),
                accent: Color32::from_rgb(28, 116, 214),
                accent_hover: Color32::from_rgb(96, 165, 245),
                accent_soft: Color32::from_rgba_unmultiplied(64, 145, 240, 38),
                on_accent: Color32::WHITE,
                success: Color32::from_rgb(74, 201, 134),
                success_soft: Color32::from_rgba_unmultiplied(74, 201, 134, 34),
                danger: Color32::from_rgb(244, 112, 112),
                danger_soft: Color32::from_rgba_unmultiplied(244, 112, 112, 34),
                warning: Color32::from_rgb(240, 180, 70),
                warning_soft: Color32::from_rgba_unmultiplied(240, 180, 70, 32),
                canvas: Color32::from_rgb(12, 14, 17),
                paper: PAPER,
                paper_border: PAPER_BORDER,
                paper_text: PAPER_TEXT,
                paper_muted: PAPER_MUTED,
                paper_accent: PAPER_ACCENT,
                paper_soft: PAPER_SOFT,
            },
            ThemeMode::Light => Self {
                bg: Color32::from_rgb(245, 247, 250),
                nav: Color32::WHITE,
                surface: Color32::WHITE,
                surface_alt: Color32::from_rgb(246, 248, 251),
                border: Color32::from_rgb(222, 226, 233),
                text: Color32::from_rgb(26, 31, 46),
                text_muted: Color32::from_rgb(92, 100, 118),
                text_faint: Color32::from_rgb(136, 145, 162),
                accent: Color32::from_rgb(0, 112, 224),
                accent_hover: Color32::from_rgb(0, 94, 190),
                accent_soft: Color32::from_rgba_unmultiplied(0, 112, 224, 22),
                on_accent: Color32::WHITE,
                success: Color32::from_rgb(14, 128, 72),
                success_soft: Color32::from_rgba_unmultiplied(14, 128, 72, 24),
                danger: Color32::from_rgb(200, 36, 36),
                danger_soft: Color32::from_rgba_unmultiplied(200, 36, 36, 22),
                warning: Color32::from_rgb(166, 92, 0),
                warning_soft: Color32::from_rgba_unmultiplied(214, 130, 0, 30),
                canvas: Color32::from_rgb(234, 237, 242),
                paper: PAPER,
                paper_border: PAPER_BORDER,
                paper_text: PAPER_TEXT,
                paper_muted: PAPER_MUTED,
                paper_accent: PAPER_ACCENT,
                paper_soft: PAPER_SOFT,
            },
        }
    }

    pub fn soft_shadow(&self) -> Shadow {
        Shadow {
            offset: [0, 2],
            blur: 10,
            spread: 0,
            color: Color32::from_black_alpha(22),
        }
    }
}

pub fn apply(ctx: &egui::Context, mode: ThemeMode) -> Palette {
    let p = Palette::for_mode(mode);
    let mut visuals = match mode {
        ThemeMode::Dark => Visuals::dark(),
        ThemeMode::Light => Visuals::light(),
    };

    visuals.override_text_color = Some(p.text);
    visuals.panel_fill = p.bg;
    visuals.window_fill = p.surface;
    visuals.window_stroke = Stroke::new(1.0_f32, p.border);
    visuals.window_corner_radius = CornerRadius::same(RADIUS_LG);
    visuals.window_shadow = Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(40),
    };
    visuals.popup_shadow = Shadow {
        offset: [0, 4],
        blur: 14,
        spread: 0,
        color: Color32::from_black_alpha(30),
    };
    visuals.menu_corner_radius = CornerRadius::same(RADIUS_MD);
    visuals.extreme_bg_color = p.surface;
    visuals.text_edit_bg_color = Some(p.surface);
    visuals.faint_bg_color = p.surface_alt;
    visuals.code_bg_color = p.surface_alt;
    visuals.hyperlink_color = p.accent_hover;
    visuals.selection.bg_fill = p.accent_soft;
    visuals.selection.stroke = Stroke::new(1.0_f32, p.accent);
    visuals.striped = false;

    let radius = CornerRadius::same(RADIUS_SM);
    let w = &mut visuals.widgets;
    w.noninteractive.bg_fill = p.surface;
    w.noninteractive.weak_bg_fill = p.surface;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);
    w.noninteractive.corner_radius = radius;

    w.inactive.bg_fill = p.surface;
    w.inactive.weak_bg_fill = p.surface;
    w.inactive.bg_stroke = Stroke::new(1.0_f32, p.border);
    w.inactive.fg_stroke = Stroke::new(1.0_f32, p.text);
    w.inactive.corner_radius = radius;

    w.hovered.bg_fill = p.surface_alt;
    w.hovered.weak_bg_fill = p.surface_alt;
    w.hovered.bg_stroke = Stroke::new(1.0_f32, p.text_faint);
    w.hovered.fg_stroke = Stroke::new(1.0_f32, p.text);
    w.hovered.corner_radius = radius;
    w.hovered.expansion = 0.0;

    w.active.bg_fill = p.accent_soft;
    w.active.weak_bg_fill = p.accent_soft;
    w.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    w.active.fg_stroke = Stroke::new(1.0_f32, p.text);
    w.active.corner_radius = radius;
    w.active.expansion = 0.0;

    w.open = w.active;

    ctx.set_visuals_of(
        match mode {
            ThemeMode::Dark => egui::Theme::Dark,
            ThemeMode::Light => egui::Theme::Light,
        },
        visuals,
    );
    ctx.set_theme(match mode {
        ThemeMode::Dark => egui::Theme::Dark,
        ThemeMode::Light => egui::Theme::Light,
    });

    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (
                TextStyle::Heading,
                FontId::new(22.0, FontFamily::Proportional),
            ),
            (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
            (
                TextStyle::Button,
                FontId::new(14.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Monospace,
                FontId::new(13.0, FontFamily::Monospace),
            ),
            (
                TextStyle::Small,
                FontId::new(12.0, FontFamily::Proportional),
            ),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(14.0, 6.0);
        style.spacing.interact_size = egui::vec2(32.0, 30.0);
        style.spacing.combo_height = 320.0;
        style.spacing.text_edit_width = 260.0;
        style.spacing.scroll.bar_width = 8.0;
        style.spacing.scroll.floating = true;
        style.spacing.scroll.foreground_color = true;
        style.spacing.scroll.dormant_background_opacity = 0.0;
        style.spacing.scroll.active_background_opacity = 0.0;
        style.spacing.scroll.dormant_handle_opacity = 0.25;
        style.spacing.scroll.active_handle_opacity = 0.4;
        style.spacing.scroll.interact_handle_opacity = 0.6;
    });
    p
}
