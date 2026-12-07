//! Adaptive Dark/Light/System theming with per-layout subtle accents,
//! WCAG-conscious contrast, configurable density, and scalable typography.

use egui::{Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Visuals};
use nmp_core::{LayoutMode, PlaybackBackend, ThemePreference, UiDensity};

/// Library layout subtle emerald accent (`#1ED760`).
pub const ACCENT_LIBRARY: Color32 = Color32::from_rgb(0x1E, 0xD7, 0x60);
/// Discovery layout subtle crimson accent (`#FF3B30`).
pub const ACCENT_DISCOVERY: Color32 = Color32::from_rgb(0xFF, 0x3B, 0x30);
/// Classic layout VLC-inspired subtle amber accent (`#FF9C40`).
pub const ACCENT_CLASSIC: Color32 = Color32::from_rgb(0xFF, 0x9C, 0x40);

/// Higher-contrast light-mode foreground accents preserving each layout's hue
/// while maintaining crisp readability on light surfaces.
const ACCENT_LIBRARY_LIGHT_FG: Color32 = Color32::from_rgb(0x0E, 0x7A, 0x34);
const ACCENT_DISCOVERY_LIGHT_FG: Color32 = Color32::from_rgb(0xC6, 0x20, 0x18);
const ACCENT_CLASSIC_LIGHT_FG: Color32 = Color32::from_rgb(0xB3, 0x5A, 0x00);

/// Returns the canonical accent color for the given [`LayoutMode`].
pub fn layout_accent(layout: LayoutMode) -> Color32 {
    match layout {
        LayoutMode::Library => ACCENT_LIBRARY,
        LayoutMode::Discovery => ACCENT_DISCOVERY,
        LayoutMode::Classic => ACCENT_CLASSIC,
    }
}

/// Returns a WCAG-conscious foreground accent color suited for either dark or light mode.
pub fn layout_accent_for_theme(layout: LayoutMode, dark_mode: bool) -> Color32 {
    if dark_mode {
        layout_accent(layout)
    } else {
        match layout {
            LayoutMode::Library => ACCENT_LIBRARY_LIGHT_FG,
            LayoutMode::Discovery => ACCENT_DISCOVERY_LIGHT_FG,
            LayoutMode::Classic => ACCENT_CLASSIC_LIGHT_FG,
        }
    }
}

/// Returns a subtle badge background and crisp foreground color for an honest
/// [`PlaybackBackend`] indicator.
pub fn backend_badge_colors(backend: PlaybackBackend, dark_mode: bool) -> (Color32, Color32) {
    if dark_mode {
        match backend {
            PlaybackBackend::NativeAuthorized => (
                Color32::from_rgb(20, 56, 35),
                Color32::from_rgb(134, 240, 174),
            ),
            PlaybackBackend::OfficialSdk => (
                Color32::from_rgb(22, 48, 72),
                Color32::from_rgb(142, 206, 255),
            ),
            PlaybackBackend::RemoteControl => (
                Color32::from_rgb(48, 38, 74),
                Color32::from_rgb(198, 178, 255),
            ),
            PlaybackBackend::Preview => (
                Color32::from_rgb(66, 48, 18),
                Color32::from_rgb(255, 206, 120),
            ),
            PlaybackBackend::ExternalLink => (
                Color32::from_rgb(66, 44, 22),
                Color32::from_rgb(255, 194, 132),
            ),
            PlaybackBackend::Unavailable => (
                Color32::from_rgb(76, 24, 24),
                Color32::from_rgb(255, 162, 162),
            ),
        }
    } else {
        match backend {
            PlaybackBackend::NativeAuthorized => (
                Color32::from_rgb(218, 245, 228),
                Color32::from_rgb(14, 92, 42),
            ),
            PlaybackBackend::OfficialSdk => (
                Color32::from_rgb(218, 236, 252),
                Color32::from_rgb(16, 74, 128),
            ),
            PlaybackBackend::RemoteControl => (
                Color32::from_rgb(234, 226, 252),
                Color32::from_rgb(72, 42, 138),
            ),
            PlaybackBackend::Preview => (
                Color32::from_rgb(254, 240, 210),
                Color32::from_rgb(122, 74, 8),
            ),
            PlaybackBackend::ExternalLink => (
                Color32::from_rgb(254, 234, 214),
                Color32::from_rgb(138, 66, 10),
            ),
            PlaybackBackend::Unavailable => (
                Color32::from_rgb(252, 222, 222),
                Color32::from_rgb(154, 22, 22),
            ),
        }
    }
}

/// Resolves whether dark mode should be active for a given [`ThemePreference`].
pub fn resolve_dark_mode(ctx: &egui::Context, theme: ThemePreference) -> bool {
    match theme {
        ThemePreference::Dark => true,
        ThemePreference::Light => false,
        ThemePreference::System => ctx
            .system_theme()
            .map(|system| system == egui::Theme::Dark)
            .unwrap_or(true),
    }
}

/// Applies visuals, subtle layout accent, density spacing, and font scaling to `ctx`.
pub fn apply_theme(
    ctx: &egui::Context,
    theme: ThemePreference,
    layout: LayoutMode,
    density: UiDensity,
    font_scale: f32,
) {
    let egui_pref = match theme {
        ThemePreference::System => egui::ThemePreference::System,
        ThemePreference::Dark => egui::ThemePreference::Dark,
        ThemePreference::Light => egui::ThemePreference::Light,
    };
    ctx.set_theme(egui_pref);

    let dark_mode = resolve_dark_mode(ctx, theme);
    let accent = layout_accent(layout);
    let fg_accent = layout_accent_for_theme(layout, dark_mode);
    let scale = font_scale.clamp(0.75, 2.0);

    let corner_radius = match layout {
        LayoutMode::Library => CornerRadius::same(6),
        LayoutMode::Discovery => CornerRadius::same(8),
        LayoutMode::Classic => CornerRadius::same(2),
    };

    let mut visuals = if dark_mode {
        let mut v = Visuals::dark();
        v.panel_fill = Color32::from_rgb(18, 19, 22);
        v.window_fill = Color32::from_rgb(24, 26, 30);
        v.faint_bg_color = Color32::from_rgb(28, 31, 37);
        v.extreme_bg_color = Color32::from_rgb(12, 13, 16);
        v.code_bg_color = Color32::from_rgb(30, 33, 40);
        v.override_text_color = Some(Color32::from_rgb(238, 240, 245));
        v.warn_fg_color = Color32::from_rgb(255, 196, 86);
        v.error_fg_color = Color32::from_rgb(255, 118, 118);

        v.widgets.noninteractive.bg_fill = Color32::from_rgb(24, 26, 30);
        v.widgets.noninteractive.weak_bg_fill = Color32::from_rgb(24, 26, 30);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(48, 52, 60));
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(220, 224, 232));

        v.widgets.inactive.bg_fill = Color32::from_rgb(34, 37, 44);
        v.widgets.inactive.weak_bg_fill = Color32::from_rgb(30, 33, 39);
        v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(56, 61, 70));
        v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(232, 236, 242));

        v.widgets.hovered.bg_fill = Color32::from_rgb(44, 48, 58);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(40, 44, 52);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, accent);
        v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);

        v.widgets.active.bg_fill = Color32::from_rgb(52, 56, 68);
        v.widgets.active.weak_bg_fill = Color32::from_rgb(48, 52, 62);
        v.widgets.active.bg_stroke = Stroke::new(1.5_f32, accent);
        v.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);

        v.widgets.open.bg_fill = Color32::from_rgb(40, 44, 52);
        v.widgets.open.weak_bg_fill = Color32::from_rgb(36, 40, 48);
        v.widgets.open.bg_stroke = Stroke::new(1.0_f32, accent);
        v.widgets.open.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);

        v.selection.bg_fill =
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 54);
        v.selection.stroke = Stroke::new(1.0_f32, accent);
        v.hyperlink_color = accent;
        v
    } else {
        let mut v = Visuals::light();
        v.panel_fill = Color32::from_rgb(246, 248, 250);
        v.window_fill = Color32::from_rgb(255, 255, 255);
        v.faint_bg_color = Color32::from_rgb(235, 239, 245);
        v.extreme_bg_color = Color32::from_rgb(255, 255, 255);
        v.code_bg_color = Color32::from_rgb(236, 240, 246);
        v.override_text_color = Some(Color32::from_rgb(20, 24, 30));
        v.warn_fg_color = Color32::from_rgb(156, 86, 0);
        v.error_fg_color = Color32::from_rgb(176, 24, 24);

        v.widgets.noninteractive.bg_fill = Color32::from_rgb(255, 255, 255);
        v.widgets.noninteractive.weak_bg_fill = Color32::from_rgb(246, 248, 250);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(208, 214, 224));
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(30, 35, 44));

        v.widgets.inactive.bg_fill = Color32::from_rgb(236, 240, 246);
        v.widgets.inactive.weak_bg_fill = Color32::from_rgb(242, 245, 249);
        v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(194, 202, 214));
        v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(22, 26, 33));

        v.widgets.hovered.bg_fill = Color32::from_rgb(226, 232, 240);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(230, 236, 244);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, fg_accent);
        v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(12, 15, 20));

        v.widgets.active.bg_fill = Color32::from_rgb(214, 222, 234);
        v.widgets.active.weak_bg_fill = Color32::from_rgb(220, 228, 238);
        v.widgets.active.bg_stroke = Stroke::new(1.5_f32, fg_accent);
        v.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(10, 12, 16));

        v.widgets.open.bg_fill = Color32::from_rgb(230, 236, 244);
        v.widgets.open.weak_bg_fill = Color32::from_rgb(236, 241, 247);
        v.widgets.open.bg_stroke = Stroke::new(1.0_f32, fg_accent);
        v.widgets.open.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(12, 15, 20));

        v.selection.bg_fill =
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 44);
        v.selection.stroke = Stroke::new(1.0_f32, fg_accent);
        v.hyperlink_color = fg_accent;
        v
    };

    visuals.window_corner_radius = corner_radius;
    visuals.menu_corner_radius = corner_radius;
    visuals.widgets.noninteractive.corner_radius = corner_radius;
    visuals.widgets.inactive.corner_radius = corner_radius;
    visuals.widgets.hovered.corner_radius = corner_radius;
    visuals.widgets.active.corner_radius = corner_radius;
    visuals.widgets.open.corner_radius = corner_radius;
    visuals.slider_trailing_fill = true;
    visuals.striped = true;

    ctx.style_mut(|style| {
        style.visuals = visuals;

        match density {
            UiDensity::Comfortable => {
                style.spacing.item_spacing = egui::vec2(8.0, 6.0);
                style.spacing.button_padding = egui::vec2(10.0, 5.0);
                style.spacing.interact_size.y = (26.0 * scale).max(20.0);
            }
            UiDensity::Compact => {
                style.spacing.item_spacing = egui::vec2(6.0, 3.0);
                style.spacing.button_padding = egui::vec2(6.0, 2.0);
                style.spacing.interact_size.y = (20.0 * scale).max(16.0);
            }
        }

        style.text_styles.insert(
            TextStyle::Small,
            FontId::new(11.0 * scale, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Body,
            FontId::new(14.0 * scale, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Button,
            FontId::new(13.5 * scale, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Heading,
            FontId::new(20.0 * scale, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Monospace,
            FontId::new(13.0 * scale, FontFamily::Monospace),
        );
    });
}
