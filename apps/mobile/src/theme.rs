//! ZeroLog Swiss Console (Council Concept A) — Mobile Typography & WCAG AA/AAA Theme Tokens.
//!
//! Embeds multi-weight Figtree (400/500/600/700) + JetBrains Mono (400/500) directly in the binary
//! and provides original Dark, Light, and High-Contrast palettes across all three neutral ZeroLog
//! layouts (`Library`, `Discovery`, `Classic`) with zero third-party brand color cloning.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle,
};
use nmp_core::LayoutMode;

const FIGTREE_400: &[u8] = include_bytes!("../assets/fonts/Figtree-400.ttf");
const FIGTREE_500: &[u8] = include_bytes!("../assets/fonts/Figtree-500.ttf");
const FIGTREE_600: &[u8] = include_bytes!("../assets/fonts/Figtree-600.ttf");
const FIGTREE_700: &[u8] = include_bytes!("../assets/fonts/Figtree-700.ttf");
const JB_MONO_400: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-400.ttf");
const JB_MONO_500: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-500.ttf");

/// Minimum readable base font size in dp before multiplying by `font_scale`.
pub const MIN_READABLE_FONT_DP: f32 = 11.5;

/// User-selectable mobile theme mode (Dark, Light, High-Contrast).
#[derive(
    Copy, Clone, Debug, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum MobileThemeMode {
    #[default]
    Dark,
    Light,
    HighContrast,
}

impl MobileThemeMode {
    pub fn all() -> [Self; 3] {
        [Self::Dark, Self::Light, Self::HighContrast]
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Dark => "Dunkel",
            Self::Light => "Hell",
            Self::HighContrast => "Hoher Kontrast",
        }
    }
}

/// Clamps font scale cleanly into an accessible, layout-safe range.
#[inline]
pub fn clamp_font_scale(font_scale: f32) -> f32 {
    if font_scale.is_finite() {
        font_scale.clamp(0.85, 1.8)
    } else {
        1.0
    }
}

/// Scales a base font size in dp while strictly enforcing `>= 11.5 dp * font_scale`.
#[inline]
pub fn scaled_font_size(base_dp: f32, font_scale: f32) -> f32 {
    base_dp.max(MIN_READABLE_FONT_DP) * clamp_font_scale(font_scale)
}

/// Named font families for true mobile typographic hierarchy (enforces `>= 11.5 dp` minimum).
pub fn font_regular(size: f32) -> FontId {
    FontId::new(size.max(MIN_READABLE_FONT_DP), FontFamily::Proportional)
}

pub fn font_medium(size: f32) -> FontId {
    FontId::new(
        size.max(MIN_READABLE_FONT_DP),
        FontFamily::Name("medium".into()),
    )
}

pub fn font_semibold(size: f32) -> FontId {
    FontId::new(
        size.max(MIN_READABLE_FONT_DP),
        FontFamily::Name("semibold".into()),
    )
}

pub fn font_bold(size: f32) -> FontId {
    FontId::new(
        size.max(MIN_READABLE_FONT_DP),
        FontFamily::Name("bold".into()),
    )
}

pub fn font_mono(size: f32) -> FontId {
    FontId::new(size.max(MIN_READABLE_FONT_DP), FontFamily::Monospace)
}

pub fn font_mono_medium(size: f32) -> FontId {
    FontId::new(
        size.max(MIN_READABLE_FONT_DP),
        FontFamily::Name("mono_medium".into()),
    )
}

/// Font helpers scaled by `font_scale` with guaranteed `>= 11.5 dp * font_scale`.
pub fn sfont_regular(base_dp: f32, font_scale: f32) -> FontId {
    FontId::new(
        scaled_font_size(base_dp, font_scale),
        FontFamily::Proportional,
    )
}

pub fn sfont_medium(base_dp: f32, font_scale: f32) -> FontId {
    FontId::new(
        scaled_font_size(base_dp, font_scale),
        FontFamily::Name("medium".into()),
    )
}

pub fn sfont_semibold(base_dp: f32, font_scale: f32) -> FontId {
    FontId::new(
        scaled_font_size(base_dp, font_scale),
        FontFamily::Name("semibold".into()),
    )
}

pub fn sfont_bold(base_dp: f32, font_scale: f32) -> FontId {
    FontId::new(
        scaled_font_size(base_dp, font_scale),
        FontFamily::Name("bold".into()),
    )
}

pub fn sfont_mono(base_dp: f32, font_scale: f32) -> FontId {
    FontId::new(scaled_font_size(base_dp, font_scale), FontFamily::Monospace)
}

pub fn sfont_mono_medium(base_dp: f32, font_scale: f32) -> FontId {
    FontId::new(
        scaled_font_size(base_dp, font_scale),
        FontFamily::Name("mono_medium".into()),
    )
}

/// Registers Figtree (400/500/600/700) and JetBrains Mono (400/500) once per `egui::Context`.
pub fn install_mobile_fonts(ctx: &egui::Context) {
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

/// Complete ZeroLog Swiss Console (Concept A) palette with WCAG AA/AAA contrast tokens.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct LookPalette {
    pub is_dark: bool,
    pub is_high_contrast: bool,
    pub bg: Color32,
    pub surface_1: Color32,
    pub surface_2: Color32,
    pub surface_3: Color32,
    pub sheet_bg: Color32,
    pub border: Color32,
    pub focus_ring: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub nav_bg: Color32,
    pub mini_bg_default: Color32,
    pub divider: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub scrim: Color32,
}

impl LookPalette {
    #[inline]
    pub fn border_stroke(&self) -> Stroke {
        Stroke::new(
            if self.is_high_contrast {
                1.5_f32
            } else {
                1.0_f32
            },
            self.border,
        )
    }

    #[inline]
    pub fn accent_stroke(&self) -> Stroke {
        Stroke::new(
            if self.is_high_contrast {
                2.5_f32
            } else {
                2.0_f32
            },
            self.accent,
        )
    }
}

/// Returns the Concept A mode accent `(accent, on_accent)` for a given layout & theme mode.
pub fn mode_accent(look: LayoutMode, theme_mode: MobileThemeMode) -> (Color32, Color32) {
    match theme_mode {
        MobileThemeMode::Dark => match look {
            LayoutMode::Library => (
                Color32::from_rgb(0x36, 0xD6, 0xB7),
                Color32::from_rgb(0x07, 0x1A, 0x16),
            ),
            LayoutMode::Discovery => (
                Color32::from_rgb(0x6E, 0x9B, 0xFF),
                Color32::from_rgb(0x0A, 0x13, 0x26),
            ),
            LayoutMode::Classic => (
                Color32::from_rgb(0xE8, 0xA8, 0x49),
                Color32::from_rgb(0x1B, 0x12, 0x05),
            ),
        },
        MobileThemeMode::Light => match look {
            LayoutMode::Library => (Color32::from_rgb(0x0D, 0x7A, 0x66), Color32::WHITE),
            LayoutMode::Discovery => (Color32::from_rgb(0x26, 0x56, 0xC9), Color32::WHITE),
            LayoutMode::Classic => (Color32::from_rgb(0x9C, 0x5D, 0x00), Color32::WHITE),
        },
        MobileThemeMode::HighContrast => match look {
            LayoutMode::Library => (Color32::from_rgb(0x5E, 0xF0, 0xD4), Color32::BLACK),
            LayoutMode::Discovery => (Color32::from_rgb(0x8F, 0xB4, 0xFF), Color32::BLACK),
            LayoutMode::Classic => (Color32::from_rgb(0xFF, 0xBE, 0x5C), Color32::BLACK),
        },
    }
}

/// Builds the full Concept A ("ZeroLog Swiss Console") palette for `look` and `theme_mode`.
pub fn palette_for(look: LayoutMode, theme_mode: MobileThemeMode) -> LookPalette {
    let (accent, on_accent) = mode_accent(look, theme_mode);
    match theme_mode {
        MobileThemeMode::Dark => LookPalette {
            is_dark: true,
            is_high_contrast: false,
            bg: Color32::from_rgb(0x0E, 0x10, 0x14),
            surface_1: Color32::from_rgb(0x15, 0x18, 0x1F),
            surface_2: Color32::from_rgb(0x1C, 0x20, 0x29),
            surface_3: Color32::from_rgb(0x25, 0x2B, 0x37),
            sheet_bg: Color32::from_rgb(0x15, 0x18, 0x1F),
            border: Color32::from_rgb(0x2E, 0x35, 0x45),
            focus_ring: Color32::from_rgb(0x7A, 0xD9, 0xF5),
            accent,
            on_accent,
            text_primary: Color32::from_rgb(0xF3, 0xF5, 0xF8),
            text_secondary: Color32::from_rgb(0xB8, 0xC0, 0xCC),
            text_muted: Color32::from_rgb(0x8E, 0x97, 0xA8),
            nav_bg: Color32::from_rgba_unmultiplied(0x15, 0x18, 0x1F, 248),
            mini_bg_default: Color32::from_rgb(0x1C, 0x20, 0x29),
            divider: Color32::from_rgb(0x2E, 0x35, 0x45),
            success: Color32::from_rgb(0x36, 0xD6, 0xB7),
            warning: Color32::from_rgb(0xE8, 0xA8, 0x49),
            danger: Color32::from_rgb(0xF2, 0x74, 0x74),
            scrim: Color32::from_rgba_unmultiplied(0x06, 0x08, 0x0C, 185),
        },
        MobileThemeMode::Light => LookPalette {
            is_dark: false,
            is_high_contrast: false,
            bg: Color32::from_rgb(0xF5, 0xF7, 0xFA),
            surface_1: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            surface_2: Color32::from_rgb(0xEA, 0xEE, 0xF5),
            surface_3: Color32::from_rgb(0xDC, 0xE3, 0xEE),
            sheet_bg: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            border: Color32::from_rgb(0xB8, 0xC2, 0xD1),
            focus_ring: Color32::from_rgb(0x00, 0x5F, 0xA3),
            accent,
            on_accent,
            text_primary: Color32::from_rgb(0x0E, 0x11, 0x17),
            text_secondary: Color32::from_rgb(0x3E, 0x46, 0x56),
            text_muted: Color32::from_rgb(0x56, 0x60, 0x73),
            nav_bg: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 248),
            mini_bg_default: Color32::from_rgb(0xEA, 0xEE, 0xF5),
            divider: Color32::from_rgb(0xD6, 0xDD, 0xE8),
            success: Color32::from_rgb(0x0D, 0x7A, 0x66),
            warning: Color32::from_rgb(0x9C, 0x5D, 0x00),
            danger: Color32::from_rgb(0xB4, 0x23, 0x23),
            scrim: Color32::from_rgba_unmultiplied(0x0E, 0x10, 0x14, 130),
        },
        MobileThemeMode::HighContrast => LookPalette {
            is_dark: true,
            is_high_contrast: true,
            bg: Color32::from_rgb(0x00, 0x00, 0x00),
            surface_1: Color32::from_rgb(0x0C, 0x0E, 0x12),
            surface_2: Color32::from_rgb(0x16, 0x1A, 0x22),
            surface_3: Color32::from_rgb(0x22, 0x28, 0x34),
            sheet_bg: Color32::from_rgb(0x08, 0x0A, 0x0D),
            border: Color32::from_rgb(0x8F, 0xA3, 0xBF),
            focus_ring: Color32::from_rgb(0x9C, 0xE8, 0xFF),
            accent,
            on_accent,
            text_primary: Color32::WHITE,
            text_secondary: Color32::from_rgb(0xE2, 0xE8, 0xF0),
            text_muted: Color32::from_rgb(0xC4, 0xD0, 0xE0),
            nav_bg: Color32::BLACK,
            mini_bg_default: Color32::from_rgb(0x10, 0x14, 0x1C),
            divider: Color32::from_rgb(0x6F, 0x82, 0x9C),
            success: Color32::from_rgb(0x5E, 0xF0, 0xD4),
            warning: Color32::from_rgb(0xFF, 0xBE, 0x5C),
            danger: Color32::from_rgb(0xFF, 0x8A, 0x8A),
            scrim: Color32::from_rgba_unmultiplied(0x00, 0x00, 0x00, 210),
        },
    }
}

/// Convenience wrapper returning the default Dark Concept A palette for a layout mode.
pub fn palette_for_look(look: LayoutMode) -> LookPalette {
    palette_for(look, MobileThemeMode::Dark)
}

/// Applies ZeroLog Swiss Console mobile visuals to `egui::Context`.
/// Call ONLY when `(look, theme_mode, font_scale)` changes — never per frame!
pub fn apply_mobile_visuals(
    ctx: &egui::Context,
    look: LayoutMode,
    theme_mode: MobileThemeMode,
    font_scale: f32,
) {
    let p = palette_for(look, theme_mode);
    let scale = clamp_font_scale(font_scale);
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(0.0, 0.0);
    style.spacing.button_padding = egui::vec2(0.0, 0.0);
    style.spacing.window_margin = egui::Margin::ZERO;
    style.spacing.scroll = egui::style::ScrollStyle::floating();
    style.spacing.scroll.bar_width = 0.0;
    style.spacing.scroll.floating_width = 0.0;
    style.interaction.selectable_labels = false;
    style.interaction.tooltip_delay = 999.0;

    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(scaled_font_size(12.0, scale), FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Body,
        FontId::new(scaled_font_size(14.5, scale), FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(
            scaled_font_size(14.0, scale),
            FontFamily::Name("semibold".into()),
        ),
    );
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(
            scaled_font_size(20.0, scale),
            FontFamily::Name("bold".into()),
        ),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(scaled_font_size(12.0, scale), FontFamily::Monospace),
    );

    let mut v = if p.is_dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.panel_fill = p.bg;
    v.window_fill = p.sheet_bg;
    v.window_stroke = p.border_stroke();
    v.window_corner_radius = CornerRadius::same(16);
    v.extreme_bg_color = p.surface_2;
    v.faint_bg_color = p.surface_1;
    v.override_text_color = Some(p.text_primary);
    v.selection.bg_fill =
        Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 72);
    v.selection.stroke = Stroke::new(2.0_f32, p.focus_ring);
    v.hyperlink_color = p.accent;
    v.warn_fg_color = p.warning;
    v.error_fg_color = p.danger;

    let border_stroke = if p.is_high_contrast {
        Stroke::new(1.5_f32, p.border)
    } else {
        Stroke::NONE
    };

    v.widgets.noninteractive.bg_fill = Color32::TRANSPARENT;
    v.widgets.noninteractive.weak_bg_fill = Color32::TRANSPARENT;
    v.widgets.noninteractive.bg_stroke = Stroke::NONE;
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);

    v.widgets.inactive.bg_fill = p.surface_2;
    v.widgets.inactive.weak_bg_fill = p.surface_2;
    v.widgets.inactive.bg_stroke = border_stroke;
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    v.widgets.inactive.corner_radius = CornerRadius::same(8);

    // Touch-first: hovered == inactive (eliminates stuck desktop hover boxes on Android)
    v.widgets.hovered = v.widgets.inactive;
    v.widgets.active = v.widgets.inactive;
    v.widgets.active.bg_fill = p.surface_3;
    v.widgets.active.weak_bg_fill = p.surface_3;
    v.widgets.open = v.widgets.inactive;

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

/// Deterministic tasteful Swiss Console gradient pair for items without album art yet.
pub fn fallback_art_colors(seed: &str) -> (Color32, Color32) {
    let mut h: u32 = 2166136261;
    for b in seed.as_bytes() {
        h ^= u32::from(*b);
        h = h.wrapping_mul(16777619);
    }
    const PALETTES: &[(Color32, Color32)] = &[
        (
            Color32::from_rgb(0x1E, 0x3A, 0x4C),
            Color32::from_rgb(0x11, 0x1E, 0x28),
        ),
        (
            Color32::from_rgb(0x1B, 0x45, 0x40),
            Color32::from_rgb(0x0F, 0x22, 0x21),
        ),
        (
            Color32::from_rgb(0x2B, 0x35, 0x56),
            Color32::from_rgb(0x15, 0x1A, 0x2E),
        ),
        (
            Color32::from_rgb(0x4E, 0x36, 0x20),
            Color32::from_rgb(0x23, 0x18, 0x0F),
        ),
        (
            Color32::from_rgb(0x3D, 0x2C, 0x4E),
            Color32::from_rgb(0x1B, 0x14, 0x26),
        ),
        (
            Color32::from_rgb(0x25, 0x43, 0x4E),
            Color32::from_rgb(0x12, 0x20, 0x27),
        ),
        (
            Color32::from_rgb(0x4C, 0x2B, 0x34),
            Color32::from_rgb(0x22, 0x14, 0x18),
        ),
        (
            Color32::from_rgb(0x2F, 0x44, 0x2E),
            Color32::from_rgb(0x16, 0x20, 0x16),
        ),
    ];
    PALETTES[(h as usize) % PALETTES.len()]
}
