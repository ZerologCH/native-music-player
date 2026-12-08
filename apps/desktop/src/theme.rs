//! Authentic Mobile Typography & Provider Visual Tokens (Zero default-egui chrome).
//!
//! Embeds multi-weight Figtree (400/500/600/700) + JetBrains Mono (400/500) directly in the binary
//! and strips all stock egui 1px borders, hover glows, and scrollbars so every screen feels native
//! at 144 Hz on Android 16 (RedMagic 11 Pro).

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke};
use nmp_core::LayoutMode;

const FIGTREE_400: &[u8] = include_bytes!("../../mobile/assets/fonts/Figtree-400.ttf");
const FIGTREE_500: &[u8] = include_bytes!("../../mobile/assets/fonts/Figtree-500.ttf");
const FIGTREE_600: &[u8] = include_bytes!("../../mobile/assets/fonts/Figtree-600.ttf");
const FIGTREE_700: &[u8] = include_bytes!("../../mobile/assets/fonts/Figtree-700.ttf");
const JB_MONO_400: &[u8] = include_bytes!("../../mobile/assets/fonts/JetBrainsMono-400.ttf");
const JB_MONO_500: &[u8] = include_bytes!("../../mobile/assets/fonts/JetBrainsMono-500.ttf");

/// Named font families for true mobile typographic hierarchy.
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

/// Complete authentic mobile palette for each of the 3 Looks.
#[derive(Copy, Clone, Debug)]
pub struct LookPalette {
    pub bg: Color32,
    pub surface_1: Color32,
    pub surface_2: Color32,
    pub surface_3: Color32,
    pub sheet_bg: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub nav_bg: Color32,
    pub mini_bg_default: Color32,
    pub divider: Color32,
}

pub fn palette_for_look(look: LayoutMode) -> LookPalette {
    match look {
        // Spotify Android Reference (#121212 Charcoal, #282828 tiles, #1ED760 accent, zero borders)
        LayoutMode::Library => LookPalette {
            bg: Color32::from_rgb(0x12, 0x12, 0x12),
            surface_1: Color32::from_rgb(0x1E, 0x1E, 0x1E),
            surface_2: Color32::from_rgb(0x28, 0x28, 0x28),
            surface_3: Color32::from_rgb(0x33, 0x33, 0x33),
            sheet_bg: Color32::from_rgb(0x1E, 0x1E, 0x1E),
            accent: Color32::from_rgb(0x1E, 0xD7, 0x60),
            on_accent: Color32::from_rgb(0x00, 0x00, 0x00),
            text_primary: Color32::WHITE,
            text_secondary: Color32::from_rgb(0xB3, 0xB3, 0xB3),
            text_muted: Color32::from_rgb(0x7A, 0x7A, 0x7A),
            nav_bg: Color32::from_rgba_unmultiplied(0x0E, 0x0E, 0x0E, 238),
            mini_bg_default: Color32::from_rgb(0x2B, 0x22, 0x26),
            divider: Color32::from_rgba_unmultiplied(255, 255, 255, 16),
        },
        // YouTube Music Android Reference (#030303 true AMOLED + ambient wash, #212121 sheets, crisp white accent)
        LayoutMode::Discovery => LookPalette {
            bg: Color32::from_rgb(0x03, 0x03, 0x03),
            surface_1: Color32::from_rgb(0x18, 0x18, 0x18),
            surface_2: Color32::from_rgb(0x21, 0x21, 0x21),
            surface_3: Color32::from_rgb(0x2D, 0x2D, 0x2D),
            sheet_bg: Color32::from_rgb(0x1A, 0x1A, 0x1A),
            accent: Color32::from_rgb(0xFF, 0x00, 0x33),
            on_accent: Color32::WHITE,
            text_primary: Color32::WHITE,
            text_secondary: Color32::from_rgb(0xAA, 0xAA, 0xAA),
            text_muted: Color32::from_rgb(0x71, 0x71, 0x71),
            nav_bg: Color32::from_rgb(0x1D, 0x1D, 0x1D),
            mini_bg_default: Color32::from_rgb(0x21, 0x21, 0x21),
            divider: Color32::from_rgba_unmultiplied(255, 255, 255, 18),
        },
        // VLC Android Reference (#121212 dark utilitarian + #1E1E1E bars + #FF8800 orange)
        LayoutMode::Classic => LookPalette {
            bg: Color32::from_rgb(0x12, 0x12, 0x12),
            surface_1: Color32::from_rgb(0x1E, 0x1E, 0x1E),
            surface_2: Color32::from_rgb(0x26, 0x26, 0x26),
            surface_3: Color32::from_rgb(0x30, 0x30, 0x30),
            sheet_bg: Color32::from_rgb(0x1E, 0x1E, 0x1E),
            accent: Color32::from_rgb(0xFF, 0x88, 0x00),
            on_accent: Color32::from_rgb(0x12, 0x12, 0x12),
            text_primary: Color32::from_rgb(0xF5, 0xF5, 0xF5),
            text_secondary: Color32::from_rgb(0x9E, 0x9E, 0x9E),
            text_muted: Color32::from_rgb(0x6E, 0x6E, 0x6E),
            nav_bg: Color32::from_rgb(0x1E, 0x1E, 0x1E),
            mini_bg_default: Color32::from_rgb(0x22, 0x22, 0x22),
            divider: Color32::from_rgb(0x26, 0x26, 0x26),
        },
    }
}

/// Applies strict mobile-native egui visuals: zero 1px wireframe strokes, zero hover jitter,
/// zero scrollbars, and clean text input styling.
pub fn apply_mobile_visuals(ctx: &egui::Context, look: LayoutMode) {
    let p = palette_for_look(look);
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(0.0, 0.0);
    style.spacing.button_padding = egui::vec2(0.0, 0.0);
    style.spacing.window_margin = egui::Margin::ZERO;
    style.spacing.scroll = egui::style::ScrollStyle::floating();
    style.spacing.scroll.bar_width = 0.0;
    style.spacing.scroll.floating_width = 0.0;
    style.interaction.selectable_labels = false;
    style.interaction.tooltip_delay = 999.0;

    let mut v = egui::Visuals::dark();
    v.panel_fill = p.bg;
    v.window_fill = p.sheet_bg;
    v.window_stroke = Stroke::NONE;
    v.window_corner_radius = CornerRadius::same(16);
    v.extreme_bg_color = p.surface_2;
    v.faint_bg_color = p.surface_1;
    v.override_text_color = Some(p.text_primary);
    v.selection.bg_fill = Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 80);
    v.selection.stroke = Stroke::NONE;

    // Strip all stock borders & desktop hover states
    v.widgets.noninteractive.bg_fill = Color32::TRANSPARENT;
    v.widgets.noninteractive.weak_bg_fill = Color32::TRANSPARENT;
    v.widgets.noninteractive.bg_stroke = Stroke::NONE;
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);

    v.widgets.inactive.bg_fill = p.surface_2;
    v.widgets.inactive.weak_bg_fill = p.surface_2;
    v.widgets.inactive.bg_stroke = Stroke::NONE;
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

/// Deterministic tasteful dark-mode gradient pair for items without album art yet.
pub fn fallback_art_colors(seed: &str) -> (Color32, Color32) {
    let mut h: u32 = 2166136261;
    for b in seed.as_bytes() {
        h ^= u32::from(*b);
        h = h.wrapping_mul(16777619);
    }
    const PALETTES: &[(Color32, Color32)] = &[
        (Color32::from_rgb(0x2D, 0x46, 0xB9), Color32::from_rgb(0x16, 0x1E, 0x42)),
        (Color32::from_rgb(0x7A, 0x26, 0x42), Color32::from_rgb(0x28, 0x10, 0x1C)),
        (Color32::from_rgb(0x1D, 0x6B, 0x52), Color32::from_rgb(0x0E, 0x2A, 0x22)),
        (Color32::from_rgb(0x8B, 0x4A, 0x1E), Color32::from_rgb(0x2D, 0x19, 0x0C)),
        (Color32::from_rgb(0x4F, 0x2D, 0x7F), Color32::from_rgb(0x1C, 0x11, 0x33)),
        (Color32::from_rgb(0x1E, 0x5C, 0x73), Color32::from_rgb(0x0E, 0x24, 0x2E)),
        (Color32::from_rgb(0x7D, 0x2A, 0x2A), Color32::from_rgb(0x2B, 0x10, 0x10)),
        (Color32::from_rgb(0x3B, 0x57, 0x2B), Color32::from_rgb(0x16, 0x22, 0x12)),
    ];
    PALETTES[(h as usize) % PALETTES.len()]
}
