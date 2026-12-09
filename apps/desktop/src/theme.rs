//! ZeroLog Swiss Console (Concept A) Design System & Accessibility Tokens.
//!
//! - Original WCAG AA/AAA dark, light, and high-contrast palettes with zero third-party
//!   brand color overlap.
//! - Multi-weight Figtree (400/500/600/700) + JetBrains Mono (400/500) typography.
//! - Desktop-native hover states, visible scrollbars, tooltips, 2 dp focus rings,
//!   and configurable `font_scale` (0.85x–2.00x WCAG 2.2 AA).

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke,
};
use nmp_core::LayoutMode;

const FIGTREE_400: &[u8] = include_bytes!("../../mobile/assets/fonts/Figtree-400.ttf");
const FIGTREE_500: &[u8] = include_bytes!("../../mobile/assets/fonts/Figtree-500.ttf");
const FIGTREE_600: &[u8] = include_bytes!("../../mobile/assets/fonts/Figtree-600.ttf");
const FIGTREE_700: &[u8] = include_bytes!("../../mobile/assets/fonts/Figtree-700.ttf");
const JB_MONO_400: &[u8] = include_bytes!("../../mobile/assets/fonts/JetBrainsMono-400.ttf");
const JB_MONO_500: &[u8] = include_bytes!("../../mobile/assets/fonts/JetBrainsMono-500.ttf");

/// Concept A Mode Accents (Zero third-party brand overlap).
pub const ACCENT_LIBRARY: Color32 = Color32::from_rgb(0x36, 0xD6, 0xB7); // Alpine Mint-Teal
pub const ACCENT_DISCOVERY: Color32 = Color32::from_rgb(0x6E, 0x9B, 0xFF); // Alpine Cobalt
pub const ACCENT_CLASSIC: Color32 = Color32::from_rgb(0xE8, 0xA8, 0x49); // Warm Copper-Gold

/// Dark-mode Concept A surface & typography tokens.
pub const DARK_BG: Color32 = Color32::from_rgb(0x0E, 0x10, 0x14);
pub const DARK_SURFACE_1: Color32 = Color32::from_rgb(0x15, 0x18, 0x1F);
pub const DARK_SURFACE_2: Color32 = Color32::from_rgb(0x1C, 0x20, 0x29);
pub const DARK_SURFACE_3: Color32 = Color32::from_rgb(0x25, 0x2B, 0x37);
/// Interactive border strengthened to `#6E788C` (`4.00:1` on `surface_1`, `3.67:1` on `surface_2`; WCAG 2.2 SC 1.4.11).
pub const DARK_BORDER: Color32 = Color32::from_rgb(0x6E, 0x78, 0x8C);
pub const DARK_TEXT_PRIMARY: Color32 = Color32::from_rgb(0xF3, 0xF5, 0xF8);
pub const DARK_TEXT_SECONDARY: Color32 = Color32::from_rgb(0xB8, 0xC0, 0xCC);
pub const DARK_TEXT_MUTED: Color32 = Color32::from_rgb(0x8E, 0x97, 0xA8);
pub const DARK_FOCUS_RING: Color32 = Color32::from_rgb(0x7A, 0xD9, 0xF5);

/// Light-mode Concept A surface & typography tokens.
pub const LIGHT_BG: Color32 = Color32::from_rgb(0xF5, 0xF6, 0xF8);
pub const LIGHT_SURFACE_1: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
pub const LIGHT_SURFACE_2: Color32 = Color32::from_rgb(0xEB, 0xEE, 0xF3);
pub const LIGHT_SURFACE_3: Color32 = Color32::from_rgb(0xDC, 0xE2, 0xEC);
/// Interactive border strengthened to `#768092` (`3.98:1` on `surface_1`, `3.42:1` on `surface_2`; WCAG 2.2 SC 1.4.11).
pub const LIGHT_BORDER: Color32 = Color32::from_rgb(0x76, 0x80, 0x92);
pub const LIGHT_TEXT_PRIMARY: Color32 = Color32::from_rgb(0x12, 0x15, 0x1C);
pub const LIGHT_TEXT_SECONDARY: Color32 = Color32::from_rgb(0x4B, 0x55, 0x65);
pub const LIGHT_TEXT_MUTED: Color32 = Color32::from_rgb(0x5A, 0x64, 0x75);
pub const LIGHT_FOCUS_RING: Color32 = Color32::from_rgb(0x00, 0x66, 0x99);

pub const MIN_FONT_SCALE: f32 = 0.85;
pub const MAX_FONT_SCALE: f32 = 2.00;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

/// Named font families for Swiss Console typographic hierarchy.
pub fn font_regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn font_medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}

pub fn font_semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

pub fn font_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn font_mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn font_mono_medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("mono_medium".into()))
}

/// Registers Figtree (400/500/600/700) and JetBrains Mono (400/500) once per `egui::Context`.
pub fn install_desktop_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "figtree_400".to_owned(),
        FontData::from_static(FIGTREE_400).into(),
    );
    fonts.font_data.insert(
        "figtree_500".to_owned(),
        FontData::from_static(FIGTREE_500).into(),
    );
    fonts.font_data.insert(
        "figtree_600".to_owned(),
        FontData::from_static(FIGTREE_600).into(),
    );
    fonts.font_data.insert(
        "figtree_700".to_owned(),
        FontData::from_static(FIGTREE_700).into(),
    );
    fonts.font_data.insert(
        "jb_mono_400".to_owned(),
        FontData::from_static(JB_MONO_400).into(),
    );
    fonts.font_data.insert(
        "jb_mono_500".to_owned(),
        FontData::from_static(JB_MONO_500).into(),
    );

    if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
        prop.insert(0, "figtree_400".to_owned());
    }
    if let Some(mono) = fonts.families.get_mut(&FontFamily::Monospace) {
        mono.insert(0, "jb_mono_400".to_owned());
    }

    fonts.families.insert(
        FontFamily::Name("medium".into()),
        vec!["figtree_500".to_owned(), "figtree_400".to_owned()],
    );
    fonts.families.insert(
        FontFamily::Name("semibold".into()),
        vec!["figtree_600".to_owned(), "figtree_500".to_owned()],
    );
    fonts.families.insert(
        FontFamily::Name("bold".into()),
        vec!["figtree_700".to_owned(), "figtree_600".to_owned()],
    );
    fonts.families.insert(
        FontFamily::Name("mono_medium".into()),
        vec!["jb_mono_500".to_owned(), "jb_mono_400".to_owned()],
    );

    ctx.set_fonts(fonts);
}

/// Complete WCAG AA/AAA Concept A palette for the active layout, theme mode, and contrast setting.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct LookPalette {
    pub is_light: bool,
    pub high_contrast: bool,
    pub bg: Color32,
    pub surface_1: Color32,
    pub surface_2: Color32,
    pub surface_3: Color32,
    pub sheet_bg: Color32,
    pub border: Color32,
    pub accent: Color32,
    pub accent_text: Color32,
    pub on_accent: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub focus_ring: Color32,
    pub nav_bg: Color32,
    pub bar_bg: Color32,
    pub divider: Color32,
    pub danger: Color32,
    pub danger_bg: Color32,
    pub warning: Color32,
    pub warning_bg: Color32,
    pub success: Color32,
}

/// Returns the canonical Concept A accent color for a layout mode.
pub const fn accent_for_layout(look: LayoutMode) -> Color32 {
    match look {
        LayoutMode::Library => ACCENT_LIBRARY,
        LayoutMode::Discovery => ACCENT_DISCOVERY,
        LayoutMode::Classic => ACCENT_CLASSIC,
    }
}

/// Computes the complete Concept A palette for `(layout, theme_mode, high_contrast)`.
pub fn palette_for(look: LayoutMode, mode: ThemeMode, high_contrast: bool) -> LookPalette {
    match mode {
        ThemeMode::Dark => {
            if high_contrast {
                let hc_accent = match look {
                    LayoutMode::Library => ACCENT_LIBRARY,
                    // Brightened Alpine Cobalt so Dark HC accent meets >= 7.0:1 AAA on both surface_1 (8.39:1) & surface_2 (7.42:1).
                    LayoutMode::Discovery => Color32::from_rgb(0x84, 0xAC, 0xFF),
                    LayoutMode::Classic => ACCENT_CLASSIC,
                };
                LookPalette {
                    is_light: false,
                    high_contrast: true,
                    bg: Color32::from_rgb(0x05, 0x06, 0x08),
                    surface_1: Color32::from_rgb(0x0E, 0x11, 0x17),
                    surface_2: Color32::from_rgb(0x18, 0x1E, 0x29),
                    surface_3: Color32::from_rgb(0x26, 0x2F, 0x40),
                    sheet_bg: Color32::from_rgb(0x0E, 0x11, 0x17),
                    // #9EB0CF -> 8.61:1 on surface_1 (#0E1117), 7.61:1 on surface_2 (#181E29) (>= 7.0:1 AAA)
                    border: Color32::from_rgb(0x9E, 0xB0, 0xCF),
                    accent: hc_accent,
                    accent_text: hc_accent,
                    on_accent: Color32::from_rgb(0x05, 0x06, 0x08),
                    text_primary: Color32::WHITE,
                    text_secondary: Color32::from_rgb(0xE2, 0xE8, 0xF0),
                    text_muted: Color32::from_rgb(0xC6, 0xD0, 0xDF),
                    focus_ring: Color32::from_rgb(0x9E, 0xEB, 0xFF),
                    nav_bg: Color32::from_rgb(0x0B, 0x0D, 0x12),
                    bar_bg: Color32::from_rgb(0x0B, 0x0D, 0x12),
                    divider: Color32::from_rgb(0x98, 0xAA, 0xCA),
                    danger: Color32::from_rgb(0xFF, 0x8A, 0x8A),
                    danger_bg: Color32::from_rgb(0x3B, 0x12, 0x18),
                    warning: Color32::from_rgb(0xFF, 0xCF, 0x70),
                    warning_bg: Color32::from_rgb(0x33, 0x24, 0x0C),
                    success: Color32::from_rgb(0x52, 0xE5, 0xC6),
                }
            } else {
                let accent = accent_for_layout(look);
                LookPalette {
                    is_light: false,
                    high_contrast: false,
                    bg: DARK_BG,
                    surface_1: DARK_SURFACE_1,
                    surface_2: DARK_SURFACE_2,
                    surface_3: DARK_SURFACE_3,
                    sheet_bg: DARK_SURFACE_1,
                    border: DARK_BORDER,
                    accent,
                    accent_text: accent,
                    on_accent: DARK_BG,
                    text_primary: DARK_TEXT_PRIMARY,
                    text_secondary: DARK_TEXT_SECONDARY,
                    text_muted: DARK_TEXT_MUTED,
                    focus_ring: DARK_FOCUS_RING,
                    nav_bg: DARK_SURFACE_1,
                    bar_bg: DARK_SURFACE_1,
                    divider: DARK_BORDER,
                    danger: Color32::from_rgb(0xF8, 0x71, 0x71),
                    danger_bg: Color32::from_rgb(0x2D, 0x15, 0x1A),
                    warning: Color32::from_rgb(0xF2, 0xBC, 0x63),
                    warning_bg: Color32::from_rgb(0x29, 0x21, 0x13),
                    success: ACCENT_LIBRARY,
                }
            }
        }
        ThemeMode::Light => {
            if high_contrast {
                // Darkened WCAG AAA (>= 7.0:1) inks on BOTH surface_1 (#FFFFFF) & surface_2 (#E2E7F0).
                let (hc_accent, hc_accent_text, on_accent) = match look {
                    LayoutMode::Library => (
                        Color32::from_rgb(0x05, 0x4E, 0x40), // 9.68:1 on #FFFFFF, 7.80:1 on #E2E7F0
                        Color32::from_rgb(0x05, 0x4E, 0x40),
                        Color32::WHITE,
                    ),
                    LayoutMode::Discovery => (
                        Color32::from_rgb(0x15, 0x3D, 0x9E), // 9.58:1 on #FFFFFF, 7.72:1 on #E2E7F0
                        Color32::from_rgb(0x15, 0x3D, 0x9E),
                        Color32::WHITE,
                    ),
                    LayoutMode::Classic => (
                        Color32::from_rgb(0x63, 0x34, 0x00), // 10.39:1 on #FFFFFF, 8.37:1 on #E2E7F0
                        Color32::from_rgb(0x63, 0x34, 0x00),
                        Color32::WHITE,
                    ),
                };
                LookPalette {
                    is_light: true,
                    high_contrast: true,
                    bg: Color32::WHITE,
                    surface_1: Color32::WHITE,
                    surface_2: Color32::from_rgb(0xE2, 0xE7, 0xF0),
                    surface_3: Color32::from_rgb(0xCD, 0xD5, 0xE3),
                    sheet_bg: Color32::WHITE,
                    border: Color32::from_rgb(0x25, 0x2E, 0x3F),
                    accent: hc_accent,
                    accent_text: hc_accent_text,
                    on_accent,
                    text_primary: Color32::BLACK,
                    text_secondary: Color32::from_rgb(0x1E, 0x25, 0x33),
                    text_muted: Color32::from_rgb(0x33, 0x3D, 0x4F),
                    focus_ring: Color32::from_rgb(0x00, 0x45, 0x78),
                    nav_bg: Color32::from_rgb(0xF0, 0xF3, 0xF8),
                    bar_bg: Color32::from_rgb(0xF0, 0xF3, 0xF8),
                    divider: Color32::from_rgb(0x3B, 0x45, 0x59),
                    // #8C0D0D -> 8.21:1 on danger_bg (#FDE8E8), 9.64:1 on #FFFFFF, 7.77:1 on #E2E7F0
                    danger: Color32::from_rgb(0x8C, 0x0D, 0x0D),
                    danger_bg: Color32::from_rgb(0xFD, 0xE8, 0xE8),
                    // #6B3900 -> 8.61:1 on warning_bg (#FEF3D8), 9.50:1 on #FFFFFF, 7.66:1 on #E2E7F0
                    warning: Color32::from_rgb(0x6B, 0x39, 0x00),
                    warning_bg: Color32::from_rgb(0xFE, 0xF3, 0xD8),
                    // #054E40 -> 9.68:1 on #FFFFFF, 7.80:1 on #E2E7F0
                    success: Color32::from_rgb(0x05, 0x4E, 0x40),
                }
            } else {
                // Darker WCAG AA-compliant ink variants on light surfaces while preserving
                // Concept A hue identity (Alpine Mint-Teal / Alpine Cobalt / Warm Copper-Gold).
                let (accent, accent_text, on_accent) = match look {
                    LayoutMode::Library => (
                        Color32::from_rgb(0x0E, 0x7C, 0x68),
                        Color32::from_rgb(0x0B, 0x6B, 0x59),
                        Color32::WHITE,
                    ),
                    LayoutMode::Discovery => (
                        Color32::from_rgb(0x25, 0x58, 0xD4),
                        Color32::from_rgb(0x1D, 0x4B, 0xBA),
                        Color32::WHITE,
                    ),
                    LayoutMode::Classic => (
                        Color32::from_rgb(0x9C, 0x5C, 0x06),
                        Color32::from_rgb(0x8A, 0x4F, 0x00),
                        Color32::WHITE,
                    ),
                };
                LookPalette {
                    is_light: true,
                    high_contrast: false,
                    bg: LIGHT_BG,
                    surface_1: LIGHT_SURFACE_1,
                    surface_2: LIGHT_SURFACE_2,
                    surface_3: LIGHT_SURFACE_3,
                    sheet_bg: LIGHT_SURFACE_1,
                    border: LIGHT_BORDER,
                    accent,
                    accent_text,
                    on_accent,
                    text_primary: LIGHT_TEXT_PRIMARY,
                    text_secondary: LIGHT_TEXT_SECONDARY,
                    text_muted: LIGHT_TEXT_MUTED,
                    focus_ring: LIGHT_FOCUS_RING,
                    nav_bg: LIGHT_SURFACE_1,
                    bar_bg: LIGHT_SURFACE_1,
                    divider: LIGHT_BORDER,
                    danger: Color32::from_rgb(0xB9, 0x1C, 0x1C),
                    danger_bg: Color32::from_rgb(0xFE, 0xE2, 0xE2),
                    warning: Color32::from_rgb(0x92, 0x4E, 0x00),
                    warning_bg: Color32::from_rgb(0xFE, 0xF3, 0xC7),
                    success: Color32::from_rgb(0x0B, 0x6B, 0x59),
                }
            }
        }
    }
}

/// Applies desktop-native Swiss Console visuals: hover feedback, visible scrollbars,
/// tooltips, keyboard focus strokes, and `font_scale`.
///
/// Call ONLY when `(layout, mode, high_contrast, font_scale)` changes — never every frame.
pub fn apply_desktop_visuals(
    ctx: &egui::Context,
    look: LayoutMode,
    mode: ThemeMode,
    high_contrast: bool,
    font_scale: f32,
) {
    let p = palette_for(look, mode, high_contrast);
    let clamped_scale = font_scale.clamp(MIN_FONT_SCALE, MAX_FONT_SCALE);
    ctx.set_zoom_factor(clamped_scale);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(0.0, 0.0);
    style.spacing.button_padding = egui::vec2(6.0, 4.0);
    style.spacing.window_margin = egui::Margin::ZERO;

    // Desktop-native visible scrollbars
    style.spacing.scroll = egui::style::ScrollStyle::solid();
    style.spacing.scroll.bar_width = 8.0;
    style.spacing.scroll.bar_inner_margin = 4.0;
    style.spacing.scroll.bar_outer_margin = 2.0;

    // Restore desktop tooltips
    style.interaction.selectable_labels = false;
    style.interaction.tooltip_delay = 0.35;

    let mut v = if p.is_light {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    v.panel_fill = p.bg;
    v.window_fill = p.sheet_bg;
    v.window_stroke = Stroke::new(1.0_f32, p.border);
    v.window_corner_radius = CornerRadius::same(12);
    v.extreme_bg_color = p.surface_2;
    v.faint_bg_color = p.surface_1;
    v.override_text_color = Some(p.text_primary);
    v.selection.bg_fill = Color32::from_rgba_unmultiplied(
        p.accent.r(),
        p.accent.g(),
        p.accent.b(),
        if p.is_light { 55 } else { 85 },
    );
    v.selection.stroke = Stroke::new(2.0_f32, p.focus_ring);

    let border_w: f32 = if p.high_contrast { 1.5_f32 } else { 1.0_f32 };

    v.widgets.noninteractive.bg_fill = Color32::TRANSPARENT;
    v.widgets.noninteractive.weak_bg_fill = Color32::TRANSPARENT;
    v.widgets.noninteractive.bg_stroke = Stroke::new(border_w, p.border);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);

    v.widgets.inactive.bg_fill = p.surface_2;
    v.widgets.inactive.weak_bg_fill = p.surface_2;
    v.widgets.inactive.bg_stroke = Stroke::new(border_w, p.border);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    v.widgets.inactive.corner_radius = CornerRadius::same(8);

    // Desktop-native hover & active feedback
    v.widgets.hovered = v.widgets.inactive;
    v.widgets.hovered.bg_fill = p.surface_3;
    v.widgets.hovered.weak_bg_fill = p.surface_3;
    v.widgets.hovered.bg_stroke = Stroke::new(border_w, p.focus_ring);

    v.widgets.active = v.widgets.hovered;
    v.widgets.active.bg_fill = blend_color(p.surface_3, p.accent, 0.22);
    v.widgets.active.weak_bg_fill = blend_color(p.surface_3, p.accent, 0.22);
    v.widgets.active.bg_stroke = Stroke::new(2.0_f32, p.focus_ring);

    v.widgets.open = v.widgets.hovered;

    style.visuals = v;
    ctx.set_style(style);
}

/// Blends `fg` over `bg` with factor `t` in `[0.0, 1.0]`.
pub fn blend_color(bg: Color32, fg: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    Color32::from_rgb(
        (bg.r() as f32 * inv + fg.r() as f32 * t).round() as u8,
        (bg.g() as f32 * inv + fg.g() as f32 * t).round() as u8,
        (bg.b() as f32 * inv + fg.b() as f32 * t).round() as u8,
    )
}

/// Deterministic tasteful gradient pair for items without album art yet.
pub fn fallback_art_colors(seed: &str) -> (Color32, Color32) {
    let mut h: u32 = 2166136261;
    for b in seed.as_bytes() {
        h ^= u32::from(*b);
        h = h.wrapping_mul(16777619);
    }
    const PALETTES: &[(Color32, Color32)] = &[
        (Color32::from_rgb(0x1E, 0x4E, 0x52), Color32::from_rgb(0x0E, 0x1E, 0x24)),
        (Color32::from_rgb(0x24, 0x3D, 0x6E), Color32::from_rgb(0x11, 0x1A, 0x2E)),
        (Color32::from_rgb(0x5B, 0x3E, 0x1D), Color32::from_rgb(0x21, 0x16, 0x0B)),
        (Color32::from_rgb(0x37, 0x30, 0x61), Color32::from_rgb(0x16, 0x13, 0x29)),
        (Color32::from_rgb(0x1F, 0x52, 0x43), Color32::from_rgb(0x0D, 0x21, 0x1B)),
        (Color32::from_rgb(0x52, 0x2A, 0x3E), Color32::from_rgb(0x21, 0x11, 0x19)),
        (Color32::from_rgb(0x2B, 0x4B, 0x61), Color32::from_rgb(0x12, 0x1E, 0x29)),
        (Color32::from_rgb(0x4A, 0x42, 0x23), Color32::from_rgb(0x1C, 0x19, 0x0E)),
    ];
    PALETTES[(h as usize) % PALETTES.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn relative_luminance(c: Color32) -> f64 {
        fn lin(ch: u8) -> f64 {
            let s = f64::from(ch) / 255.0;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
    }

    fn contrast_ratio(a: Color32, b: Color32) -> f64 {
        let la = relative_luminance(a);
        let lb = relative_luminance(b);
        let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn standard_dark_and_light_text_tokens_meet_wcag_aa_4_5() {
        for layout in [LayoutMode::Library, LayoutMode::Discovery, LayoutMode::Classic] {
            for mode in [ThemeMode::Dark, ThemeMode::Light] {
                let p = palette_for(layout, mode, false);
                for (bg_name, bg) in [
                    ("bg", p.bg),
                    ("surface_1", p.surface_1),
                    ("surface_2", p.surface_2),
                ] {
                    for (fg_name, fg) in [
                        ("text_primary", p.text_primary),
                        ("text_secondary", p.text_secondary),
                        ("text_muted", p.text_muted),
                        ("accent_text", p.accent_text),
                        ("success", p.success),
                    ] {
                        let ratio = contrast_ratio(fg, bg);
                        assert!(
                            ratio >= 4.5,
                            "Standard {layout:?}/{mode:?} `{fg_name}` on `{bg_name}` must be >= 4.5:1 (got {ratio:.2}:1)"
                        );
                    }
                }
                assert!(
                    contrast_ratio(p.on_accent, p.accent) >= 4.5,
                    "Standard {layout:?}/{mode:?} on_accent/accent must be >= 4.5:1"
                );
                assert!(
                    contrast_ratio(p.danger, p.danger_bg) >= 4.5,
                    "Standard {layout:?}/{mode:?} danger/danger_bg must be >= 4.5:1"
                );
                assert!(
                    contrast_ratio(p.warning, p.warning_bg) >= 4.5,
                    "Standard {layout:?}/{mode:?} warning/warning_bg must be >= 4.5:1"
                );
            }
        }
    }

    #[test]
    fn standard_dark_and_light_interactive_borders_meet_wcag_sc_1_4_11_3_0() {
        for layout in [LayoutMode::Library, LayoutMode::Discovery, LayoutMode::Classic] {
            for mode in [ThemeMode::Dark, ThemeMode::Light] {
                let p = palette_for(layout, mode, false);
                for (bg_name, bg) in [
                    ("bg", p.bg),
                    ("surface_1", p.surface_1),
                    ("surface_2", p.surface_2),
                ] {
                    let r_border = contrast_ratio(p.border, bg);
                    assert!(
                        r_border >= 3.0,
                        "Standard {layout:?}/{mode:?} border on `{bg_name}` must be >= 3.0:1 (got {r_border:.2}:1)"
                    );
                    let r_focus = contrast_ratio(p.focus_ring, bg);
                    assert!(
                        r_focus >= 3.0,
                        "Standard {layout:?}/{mode:?} focus_ring on `{bg_name}` must be >= 3.0:1 (got {r_focus:.2}:1)"
                    );
                }
            }
        }
    }

    #[test]
    fn high_contrast_dark_and_light_tokens_meet_wcag_aaa_7_0() {
        for layout in [LayoutMode::Library, LayoutMode::Discovery, LayoutMode::Classic] {
            for mode in [ThemeMode::Dark, ThemeMode::Light] {
                let p = palette_for(layout, mode, true);
                for (bg_name, bg) in [
                    ("bg", p.bg),
                    ("surface_1", p.surface_1),
                    ("surface_2", p.surface_2),
                ] {
                    for (fg_name, fg) in [
                        ("text_primary", p.text_primary),
                        ("text_secondary", p.text_secondary),
                        ("text_muted", p.text_muted),
                        ("accent_text", p.accent_text),
                        ("border", p.border),
                        ("divider", p.divider),
                        ("focus_ring", p.focus_ring),
                        ("danger", p.danger),
                        ("warning", p.warning),
                        ("success", p.success),
                    ] {
                        let ratio = contrast_ratio(fg, bg);
                        assert!(
                            ratio >= 7.0,
                            "High-Contrast {layout:?}/{mode:?} `{fg_name}` on `{bg_name}` must be >= 7.0:1 AAA (got {ratio:.2}:1)"
                        );
                    }
                }
                let r_on_acc = contrast_ratio(p.on_accent, p.accent);
                assert!(
                    r_on_acc >= 7.0,
                    "High-Contrast {layout:?}/{mode:?} on_accent/accent must be >= 7.0:1 (got {r_on_acc:.2}:1)"
                );
                let r_danger = contrast_ratio(p.danger, p.danger_bg);
                assert!(
                    r_danger >= 7.0,
                    "High-Contrast {layout:?}/{mode:?} danger/danger_bg must be >= 7.0:1 (got {r_danger:.2}:1)"
                );
                let r_warning = contrast_ratio(p.warning, p.warning_bg);
                assert!(
                    r_warning >= 7.0,
                    "High-Contrast {layout:?}/{mode:?} warning/warning_bg must be >= 7.0:1 (got {r_warning:.2}:1)"
                );
            }
        }
    }
}
