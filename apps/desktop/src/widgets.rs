//! ZeroLog Swiss Console (Concept A) Custom `egui::Painter` Widget Kit.
//!
//! - Single-draw-call rounded cover art with zero placeholder overdraw once opaque.
//! - Original ZeroLog acoustic-wave Favorites emblem (`#193A39 -> #0E1C22`).
//! - Single-pass `egui::text::LayoutJob` ellipsis truncation (`max_rows = 1`).
//! - Desktop-native hover feedback, tooltips, 2 dp keyboard focus rings, and
//!   AccessKit `WidgetInfo` semantics on every custom control.

use eframe::egui::{
    self, epaint::Vertex, pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, FontId, Mesh,
    Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, WidgetType,
};

use crate::artwork::ResolvedArt;
use crate::theme::{
    blend_color, fallback_art_colors, font_medium, font_semibold, LookPalette, ACCENT_LIBRARY,
};

#[allow(dead_code)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Icon {
    Home,
    HomeFilled,
    Search,
    Explore,
    Library,
    LibraryFilled,
    Play,
    Pause,
    Prev,
    Next,
    Shuffle,
    Repeat,
    Heart,
    HeartFilled,
    ThumbUp,
    MoreVert,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    Check,
    Close,
    Equalizer,
    MusicNote,
    Radio,
    User,
    Video,
    Plus,
    Refresh,
    Queue,
    Settings,
    VolumeHigh,
    VolumeMute,
    Folder,
    Trash,
    Alert,
    ExternalLink,
}

/// Paints a crisp 2 dp high-contrast keyboard focus ring around `rect`.
pub fn paint_focus_ring(painter: &egui::Painter, rect: Rect, radius: u8, focus_color: Color32) {
    painter.rect_stroke(
        rect.expand(1.5),
        CornerRadius::same(radius.saturating_add(2)),
        Stroke::new(2.0_f32, focus_color),
        StrokeKind::Outside,
    );
}

/// Paints a smooth 2-stop vertical gradient rectangle using an `egui::Mesh`.
pub fn paint_vertical_gradient_2(
    painter: &egui::Painter,
    rect: Rect,
    top: Color32,
    bottom: Color32,
) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let mut mesh = Mesh::default();
    let uv = egui::epaint::WHITE_UV;
    mesh.vertices.push(Vertex {
        pos: rect.left_top(),
        uv,
        color: top,
    });
    mesh.vertices.push(Vertex {
        pos: rect.right_top(),
        uv,
        color: top,
    });
    mesh.vertices.push(Vertex {
        pos: rect.right_bottom(),
        uv,
        color: bottom,
    });
    mesh.vertices.push(Vertex {
        pos: rect.left_bottom(),
        uv,
        color: bottom,
    });
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(Shape::mesh(mesh));
}

/// Paints a smooth 3-stop vertical gradient (ambient top washes and Now Playing backdrops).
pub fn paint_vertical_gradient_3(
    painter: &egui::Painter,
    rect: Rect,
    top: Color32,
    mid: Color32,
    mid_ratio: f32,
    bottom: Color32,
) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let mid_y = rect.top() + rect.height() * mid_ratio.clamp(0.05, 0.95);
    let mut mesh = Mesh::default();
    let uv = egui::epaint::WHITE_UV;
    mesh.vertices.push(Vertex {
        pos: rect.left_top(),
        uv,
        color: top,
    });
    mesh.vertices.push(Vertex {
        pos: rect.right_top(),
        uv,
        color: top,
    });
    mesh.vertices.push(Vertex {
        pos: pos2(rect.right(), mid_y),
        uv,
        color: mid,
    });
    mesh.vertices.push(Vertex {
        pos: pos2(rect.left(), mid_y),
        uv,
        color: mid,
    });
    mesh.vertices.push(Vertex {
        pos: rect.right_bottom(),
        uv,
        color: bottom,
    });
    mesh.vertices.push(Vertex {
        pos: rect.left_bottom(),
        uv,
        color: bottom,
    });
    mesh.indices
        .extend_from_slice(&[0, 1, 2, 0, 2, 3, 3, 2, 4, 3, 4, 5]);
    painter.add(Shape::mesh(mesh));
}

/// Paints album cover art in a single draw call once opaque (zero placeholder overdraw).
/// Falls back to a single-fill deterministic surface + `fallback_icon` when loading or missing.
pub fn paint_cover_art_with_icon(
    painter: &egui::Painter,
    rect: Rect,
    radius: u8,
    art: Option<&ResolvedArt>,
    seed: &str,
    fallback_icon: Icon,
) {
    let cr = CornerRadius::same(radius);
    if let Some(a) = art {
        if a.alpha < 255 {
            let (_, c_bot) = fallback_art_colors(seed);
            painter.rect_filled(rect, cr, c_bot);
        }
        let shape =
            egui::epaint::RectShape::filled(rect, cr, Color32::from_white_alpha(a.alpha))
                .with_texture(
                    a.tex_id,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                );
        painter.add(shape);
    } else {
        let (c_top, c_bot) = fallback_art_colors(seed);
        let fill = blend_color(c_bot, c_top, 0.45);
        painter.rect_filled(rect, cr, fill);
        let icon_size = (rect.width().min(rect.height()) * 0.38).clamp(14.0, 44.0);
        paint_icon(
            painter,
            rect.center(),
            icon_size,
            fallback_icon,
            Color32::from_rgba_unmultiplied(243, 245, 248, 170),
        );
    }
}

/// Convenience wrapper for cover art with `Icon::MusicNote` fallback.
pub fn paint_cover_art(
    painter: &egui::Painter,
    rect: Rect,
    radius: u8,
    art: Option<&ResolvedArt>,
    seed: &str,
) {
    paint_cover_art_with_icon(painter, rect, radius, art, seed, Icon::MusicNote);
}

/// Original ZeroLog acoustic-wave Favorites emblem (`#193A39 -> #0E1C22`).
pub fn paint_favorites_emblem(painter: &egui::Painter, rect: Rect, radius: u8) {
    let cr = CornerRadius::same(radius);
    let top = Color32::from_rgb(0x19, 0x3A, 0x39);
    let bottom = Color32::from_rgb(0x0E, 0x1C, 0x22);
    painter.rect_filled(rect, cr, bottom);
    paint_vertical_gradient_2(painter, rect.shrink(1.0), top, bottom);
    painter.rect_stroke(
        rect,
        cr,
        Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(ACCENT_LIBRARY.r(), ACCENT_LIBRARY.g(), ACCENT_LIBRARY.b(), 90),
        ),
        StrokeKind::Inside,
    );

    // 5-bar symmetric Swiss acoustic waveform in Alpine Mint-Teal
    let c = rect.center();
    let unit = rect.width().min(rect.height());
    let bar_w = (unit * 0.085).clamp(2.2, 6.0);
    let gap = (unit * 0.065).clamp(2.0, 5.0);
    let heights = [0.22_f32, 0.44, 0.62, 0.44, 0.22];
    let total_w = bar_w * 5.0 + gap * 4.0;
    let start_x = c.x - total_w * 0.5;

    for (i, h_frac) in heights.iter().enumerate() {
        let x0 = start_x + i as f32 * (bar_w + gap);
        let half_h = unit * h_frac * 0.5;
        let bar = Rect::from_min_max(pos2(x0, c.y - half_h), pos2(x0 + bar_w, c.y + half_h));
        let col = if i == 2 {
            Color32::from_rgb(0xF3, 0xF5, 0xF8)
        } else {
            ACCENT_LIBRARY
        };
        painter.rect_filled(bar, CornerRadius::same((bar_w * 0.5).max(1.0) as u8), col);
    }
}

/// Paints crisp geometric vector icons at any display density.
pub fn paint_icon(painter: &egui::Painter, c: Pos2, size: f32, icon: Icon, color: Color32) {
    let r = size * 0.5;
    let sw = (size * 0.095).clamp(1.4, 2.8);
    let stroke = Stroke::new(sw, color);

    match icon {
        Icon::Home | Icon::HomeFilled => {
            let filled = matches!(icon, Icon::HomeFilled);
            let roof = vec![
                pos2(c.x - r * 0.82, c.y - r * 0.08),
                pos2(c.x, c.y - r * 0.82),
                pos2(c.x + r * 0.82, c.y - r * 0.08),
            ];
            let house = vec![
                pos2(c.x - r * 0.68, c.y - r * 0.14),
                pos2(c.x, c.y - r * 0.78),
                pos2(c.x + r * 0.68, c.y - r * 0.14),
                pos2(c.x + r * 0.68, c.y + r * 0.76),
                pos2(c.x - r * 0.68, c.y + r * 0.76),
            ];
            if filled {
                painter.add(Shape::convex_polygon(house, color, Stroke::NONE));
            } else {
                painter.add(Shape::line(roof, stroke));
                painter.add(Shape::line(
                    vec![
                        pos2(c.x - r * 0.62, c.y - r * 0.16),
                        pos2(c.x - r * 0.62, c.y + r * 0.74),
                        pos2(c.x + r * 0.62, c.y + r * 0.74),
                        pos2(c.x + r * 0.62, c.y - r * 0.16),
                    ],
                    stroke,
                ));
            }
        }
        Icon::Search => {
            let lens_c = pos2(c.x - r * 0.14, c.y - r * 0.14);
            let lens_r = r * 0.56;
            painter.circle_stroke(lens_c, lens_r, stroke);
            painter.line_segment(
                [
                    pos2(lens_c.x + lens_r * 0.72, lens_c.y + lens_r * 0.72),
                    pos2(c.x + r * 0.78, c.y + r * 0.78),
                ],
                Stroke::new(sw * 1.15, color),
            );
        }
        Icon::Explore => {
            painter.circle_stroke(c, r * 0.78, stroke);
            let diamond = vec![
                pos2(c.x + r * 0.36, c.y - r * 0.36),
                pos2(c.x + r * 0.12, c.y + r * 0.12),
                pos2(c.x - r * 0.36, c.y + r * 0.36),
                pos2(c.x - r * 0.12, c.y - r * 0.12),
            ];
            painter.add(Shape::convex_polygon(diamond, color, Stroke::NONE));
        }
        Icon::Library | Icon::LibraryFilled => {
            let w = r * 0.24;
            let bar1 = Rect::from_min_max(
                pos2(c.x - r * 0.72, c.y - r * 0.74),
                pos2(c.x - r * 0.72 + w, c.y + r * 0.76),
            );
            let bar2 = Rect::from_min_max(
                pos2(c.x - r * 0.22, c.y - r * 0.74),
                pos2(c.x - r * 0.22 + w, c.y + r * 0.76),
            );
            if matches!(icon, Icon::LibraryFilled) {
                painter.rect_filled(bar1, CornerRadius::same(1), color);
                painter.rect_filled(bar2, CornerRadius::same(1), color);
                painter.line_segment(
                    [
                        pos2(c.x + r * 0.26, c.y - r * 0.68),
                        pos2(c.x + r * 0.68, c.y + r * 0.72),
                    ],
                    Stroke::new(w * 1.15, color),
                );
            } else {
                painter.line_segment(
                    [
                        pos2(c.x - r * 0.64, c.y - r * 0.74),
                        pos2(c.x - r * 0.64, c.y + r * 0.74),
                    ],
                    stroke,
                );
                painter.line_segment(
                    [
                        pos2(c.x - r * 0.16, c.y - r * 0.74),
                        pos2(c.x - r * 0.16, c.y + r * 0.74),
                    ],
                    stroke,
                );
                painter.line_segment(
                    [
                        pos2(c.x + r * 0.26, c.y - r * 0.68),
                        pos2(c.x + r * 0.68, c.y + r * 0.72),
                    ],
                    stroke,
                );
            }
        }
        Icon::Play => {
            let tri = vec![
                pos2(c.x - r * 0.42, c.y - r * 0.68),
                pos2(c.x + r * 0.72, c.y),
                pos2(c.x - r * 0.42, c.y + r * 0.68),
            ];
            painter.add(Shape::convex_polygon(tri, color, Stroke::NONE));
        }
        Icon::Pause => {
            let bw = r * 0.34;
            let gap = r * 0.22;
            let left = Rect::from_min_max(
                pos2(c.x - gap - bw, c.y - r * 0.66),
                pos2(c.x - gap, c.y + r * 0.66),
            );
            let right = Rect::from_min_max(
                pos2(c.x + gap, c.y - r * 0.66),
                pos2(c.x + gap + bw, c.y + r * 0.66),
            );
            painter.rect_filled(left, CornerRadius::same(2), color);
            painter.rect_filled(right, CornerRadius::same(2), color);
        }
        Icon::Prev => {
            let bar = Rect::from_min_max(
                pos2(c.x - r * 0.68, c.y - r * 0.60),
                pos2(c.x - r * 0.46, c.y + r * 0.60),
            );
            painter.rect_filled(bar, CornerRadius::same(1), color);
            let tri = vec![
                pos2(c.x + r * 0.62, c.y - r * 0.60),
                pos2(c.x - r * 0.40, c.y),
                pos2(c.x + r * 0.62, c.y + r * 0.60),
            ];
            painter.add(Shape::convex_polygon(tri, color, Stroke::NONE));
        }
        Icon::Next => {
            let bar = Rect::from_min_max(
                pos2(c.x + r * 0.46, c.y - r * 0.60),
                pos2(c.x + r * 0.68, c.y + r * 0.60),
            );
            painter.rect_filled(bar, CornerRadius::same(1), color);
            let tri = vec![
                pos2(c.x - r * 0.62, c.y - r * 0.60),
                pos2(c.x + r * 0.40, c.y),
                pos2(c.x - r * 0.62, c.y + r * 0.60),
            ];
            painter.add(Shape::convex_polygon(tri, color, Stroke::NONE));
        }
        Icon::Shuffle => {
            painter.line_segment(
                [
                    pos2(c.x - r * 0.72, c.y - r * 0.44),
                    pos2(c.x + r * 0.56, c.y + r * 0.44),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x - r * 0.72, c.y + r * 0.44),
                    pos2(c.x + r * 0.56, c.y - r * 0.44),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x + r * 0.28, c.y - r * 0.62),
                    pos2(c.x + r * 0.66, c.y - r * 0.44),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x + r * 0.28, c.y + r * 0.62),
                    pos2(c.x + r * 0.66, c.y + r * 0.44),
                ],
                stroke,
            );
        }
        Icon::Repeat => {
            let box_rect = Rect::from_center_size(c, vec2(size * 0.74, size * 0.52));
            painter.rect_stroke(box_rect, CornerRadius::same(4), stroke, StrokeKind::Middle);
            let arrow = vec![
                pos2(c.x + r * 0.24, c.y - r * 0.72),
                pos2(c.x + r * 0.64, c.y - r * 0.48),
                pos2(c.x + r * 0.24, c.y - r * 0.26),
            ];
            painter.add(Shape::convex_polygon(arrow, color, Stroke::NONE));
        }
        Icon::Heart | Icon::HeartFilled => {
            let filled = matches!(icon, Icon::HeartFilled);
            let lobe_r = r * 0.38;
            let l_c = pos2(c.x - r * 0.34, c.y - r * 0.22);
            let r_c = pos2(c.x + r * 0.34, c.y - r * 0.22);
            if filled {
                painter.circle_filled(l_c, lobe_r, color);
                painter.circle_filled(r_c, lobe_r, color);
                let tri = vec![
                    pos2(c.x - r * 0.68, c.y - r * 0.08),
                    pos2(c.x + r * 0.68, c.y - r * 0.08),
                    pos2(c.x, c.y + r * 0.74),
                ];
                painter.add(Shape::convex_polygon(tri, color, Stroke::NONE));
            } else {
                let pts = vec![
                    pos2(c.x, c.y - r * 0.26),
                    pos2(c.x - r * 0.38, c.y - r * 0.58),
                    pos2(c.x - r * 0.74, c.y - r * 0.22),
                    pos2(c.x - r * 0.62, c.y + r * 0.22),
                    pos2(c.x, c.y + r * 0.74),
                    pos2(c.x + r * 0.62, c.y + r * 0.22),
                    pos2(c.x + r * 0.74, c.y - r * 0.22),
                    pos2(c.x + r * 0.38, c.y - r * 0.58),
                    pos2(c.x, c.y - r * 0.26),
                ];
                painter.add(Shape::line(pts, stroke));
            }
        }
        Icon::ThumbUp => {
            let palm = Rect::from_min_max(
                pos2(c.x - r * 0.24, c.y - r * 0.14),
                pos2(c.x + r * 0.68, c.y + r * 0.66),
            );
            painter.rect_stroke(palm, CornerRadius::same(3), stroke, StrokeKind::Middle);
            let cuff = Rect::from_min_max(
                pos2(c.x - r * 0.70, c.y - r * 0.06),
                pos2(c.x - r * 0.38, c.y + r * 0.66),
            );
            painter.rect_filled(cuff, CornerRadius::same(1), color);
            painter.line_segment(
                [
                    pos2(c.x - r * 0.16, c.y - r * 0.14),
                    pos2(c.x + r * 0.08, c.y - r * 0.72),
                ],
                stroke,
            );
        }
        Icon::MoreVert => {
            let dr = (size * 0.10).clamp(1.5, 2.6);
            painter.circle_filled(pos2(c.x, c.y - r * 0.52), dr, color);
            painter.circle_filled(c, dr, color);
            painter.circle_filled(pos2(c.x, c.y + r * 0.52), dr, color);
        }
        Icon::ChevronDown => {
            painter.add(Shape::line(
                vec![
                    pos2(c.x - r * 0.58, c.y - r * 0.24),
                    pos2(c.x, c.y + r * 0.36),
                    pos2(c.x + r * 0.58, c.y - r * 0.24),
                ],
                stroke,
            ));
        }
        Icon::ChevronLeft => {
            painter.add(Shape::line(
                vec![
                    pos2(c.x + r * 0.24, c.y - r * 0.58),
                    pos2(c.x - r * 0.36, c.y),
                    pos2(c.x + r * 0.24, c.y + r * 0.58),
                ],
                stroke,
            ));
        }
        Icon::ChevronRight => {
            painter.add(Shape::line(
                vec![
                    pos2(c.x - r * 0.24, c.y - r * 0.58),
                    pos2(c.x + r * 0.36, c.y),
                    pos2(c.x - r * 0.24, c.y + r * 0.58),
                ],
                stroke,
            ));
        }
        Icon::Check => {
            painter.add(Shape::line(
                vec![
                    pos2(c.x - r * 0.62, c.y + r * 0.04),
                    pos2(c.x - r * 0.16, c.y + r * 0.52),
                    pos2(c.x + r * 0.68, c.y - r * 0.48),
                ],
                Stroke::new(sw * 1.25, color),
            ));
        }
        Icon::Close => {
            painter.line_segment(
                [
                    pos2(c.x - r * 0.52, c.y - r * 0.52),
                    pos2(c.x + r * 0.52, c.y + r * 0.52),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x + r * 0.52, c.y - r * 0.52),
                    pos2(c.x - r * 0.52, c.y + r * 0.52),
                ],
                stroke,
            );
        }
        Icon::Equalizer => {
            let bw = r * 0.28;
            let b1 = Rect::from_min_max(
                pos2(c.x - r * 0.72, c.y + r * 0.04),
                pos2(c.x - r * 0.72 + bw, c.y + r * 0.72),
            );
            let b2 = Rect::from_min_max(
                pos2(c.x - bw * 0.5, c.y - r * 0.72),
                pos2(c.x + bw * 0.5, c.y + r * 0.72),
            );
            let b3 = Rect::from_min_max(
                pos2(c.x + r * 0.72 - bw, c.y - r * 0.26),
                pos2(c.x + r * 0.72, c.y + r * 0.72),
            );
            painter.rect_filled(b1, CornerRadius::same(1), color);
            painter.rect_filled(b2, CornerRadius::same(1), color);
            painter.rect_filled(b3, CornerRadius::same(1), color);
        }
        Icon::MusicNote => {
            painter.line_segment(
                [
                    pos2(c.x + r * 0.16, c.y - r * 0.66),
                    pos2(c.x + r * 0.16, c.y + r * 0.36),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x + r * 0.16, c.y - r * 0.66),
                    pos2(c.x + r * 0.68, c.y - r * 0.44),
                ],
                Stroke::new(sw * 1.4, color),
            );
            painter.circle_filled(pos2(c.x - r * 0.14, c.y + r * 0.42), r * 0.30, color);
        }
        Icon::Radio => {
            painter.circle_filled(c, r * 0.20, color);
            painter.circle_stroke(c, r * 0.48, stroke);
            painter.circle_stroke(
                c,
                r * 0.78,
                Stroke::new(
                    sw * 0.85,
                    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 155),
                ),
            );
        }
        Icon::User => {
            painter.circle_filled(pos2(c.x, c.y - r * 0.26), r * 0.32, color);
            let body = Rect::from_min_max(
                pos2(c.x - r * 0.56, c.y + r * 0.18),
                pos2(c.x + r * 0.56, c.y + r * 0.72),
            );
            painter.rect_filled(body, CornerRadius::same(8), color);
        }
        Icon::Video => {
            let box_r = Rect::from_center_size(c, vec2(size * 0.86, size * 0.60));
            painter.rect_stroke(box_r, CornerRadius::same(3), stroke, StrokeKind::Middle);
            paint_icon(painter, c, size * 0.36, Icon::Play, color);
        }
        Icon::Plus => {
            painter.line_segment([pos2(c.x - r * 0.56, c.y), pos2(c.x + r * 0.56, c.y)], stroke);
            painter.line_segment([pos2(c.x, c.y - r * 0.56), pos2(c.x, c.y + r * 0.56)], stroke);
        }
        Icon::Refresh => {
            painter.circle_stroke(c, r * 0.64, stroke);
            let arrow = vec![
                pos2(c.x + r * 0.32, c.y - r * 0.76),
                pos2(c.x + r * 0.74, c.y - r * 0.36),
                pos2(c.x + r * 0.28, c.y - r * 0.24),
            ];
            painter.add(Shape::convex_polygon(arrow, color, Stroke::NONE));
        }
        Icon::Queue => {
            for dy in [-0.46_f32, 0.0, 0.46] {
                painter.line_segment(
                    [
                        pos2(c.x - r * 0.68, c.y + r * dy),
                        pos2(c.x + r * 0.68, c.y + r * dy),
                    ],
                    stroke,
                );
            }
        }
        Icon::Settings => {
            painter.circle_stroke(c, r * 0.36, stroke);
            for i in 0..6 {
                let angle = (i as f32) * std::f32::consts::FRAC_PI_3;
                let (sa, ca) = angle.sin_cos();
                painter.line_segment(
                    [
                        pos2(c.x + ca * r * 0.48, c.y + sa * r * 0.48),
                        pos2(c.x + ca * r * 0.80, c.y + sa * r * 0.80),
                    ],
                    stroke,
                );
            }
        }
        Icon::VolumeHigh => {
            let speaker = vec![
                pos2(c.x - r * 0.70, c.y - r * 0.26),
                pos2(c.x - r * 0.28, c.y - r * 0.26),
                pos2(c.x + r * 0.14, c.y - r * 0.62),
                pos2(c.x + r * 0.14, c.y + r * 0.62),
                pos2(c.x - r * 0.28, c.y + r * 0.26),
                pos2(c.x - r * 0.70, c.y + r * 0.26),
            ];
            painter.add(Shape::convex_polygon(speaker, color, Stroke::NONE));
            painter.line_segment(
                [
                    pos2(c.x + r * 0.42, c.y - r * 0.34),
                    pos2(c.x + r * 0.42, c.y + r * 0.34),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x + r * 0.68, c.y - r * 0.56),
                    pos2(c.x + r * 0.68, c.y + r * 0.56),
                ],
                stroke,
            );
        }
        Icon::VolumeMute => {
            let speaker = vec![
                pos2(c.x - r * 0.72, c.y - r * 0.24),
                pos2(c.x - r * 0.32, c.y - r * 0.24),
                pos2(c.x + r * 0.08, c.y - r * 0.58),
                pos2(c.x + r * 0.08, c.y + r * 0.58),
                pos2(c.x - r * 0.32, c.y + r * 0.24),
                pos2(c.x - r * 0.72, c.y + r * 0.24),
            ];
            painter.add(Shape::convex_polygon(speaker, color, Stroke::NONE));
            painter.line_segment(
                [
                    pos2(c.x + r * 0.28, c.y - r * 0.32),
                    pos2(c.x + r * 0.76, c.y + r * 0.32),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x + r * 0.76, c.y - r * 0.32),
                    pos2(c.x + r * 0.28, c.y + r * 0.32),
                ],
                stroke,
            );
        }
        Icon::Folder => {
            let body = Rect::from_min_max(
                pos2(c.x - r * 0.76, c.y - r * 0.36),
                pos2(c.x + r * 0.76, c.y + r * 0.62),
            );
            let tab = Rect::from_min_max(
                pos2(c.x - r * 0.76, c.y - r * 0.62),
                pos2(c.x - r * 0.10, c.y - r * 0.32),
            );
            painter.rect_stroke(body, CornerRadius::same(2), stroke, StrokeKind::Middle);
            painter.rect_filled(tab, CornerRadius::same(1), color);
        }
        Icon::Trash => {
            painter.line_segment(
                [
                    pos2(c.x - r * 0.66, c.y - r * 0.44),
                    pos2(c.x + r * 0.66, c.y - r * 0.44),
                ],
                stroke,
            );
            let bin = Rect::from_min_max(
                pos2(c.x - r * 0.50, c.y - r * 0.40),
                pos2(c.x + r * 0.50, c.y + r * 0.68),
            );
            painter.rect_stroke(bin, CornerRadius::same(2), stroke, StrokeKind::Middle);
            painter.line_segment(
                [
                    pos2(c.x - r * 0.20, c.y - r * 0.68),
                    pos2(c.x + r * 0.20, c.y - r * 0.68),
                ],
                stroke,
            );
        }
        Icon::Alert => {
            let tri = vec![
                pos2(c.x, c.y - r * 0.74),
                pos2(c.x + r * 0.76, c.y + r * 0.64),
                pos2(c.x - r * 0.76, c.y + r * 0.64),
                pos2(c.x, c.y - r * 0.74),
            ];
            painter.add(Shape::line(tri, stroke));
            painter.line_segment(
                [
                    pos2(c.x, c.y - r * 0.24),
                    pos2(c.x, c.y + r * 0.22),
                ],
                stroke,
            );
            painter.circle_filled(pos2(c.x, c.y + r * 0.44), sw * 0.65, color);
        }
        Icon::ExternalLink => {
            let box_r = Rect::from_min_max(
                pos2(c.x - r * 0.72, c.y - r * 0.34),
                pos2(c.x + r * 0.34, c.y + r * 0.72),
            );
            painter.rect_stroke(box_r, CornerRadius::same(2), stroke, StrokeKind::Middle);
            painter.line_segment(
                [
                    pos2(c.x - r * 0.10, c.y + r * 0.10),
                    pos2(c.x + r * 0.68, c.y - r * 0.68),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x + r * 0.16, c.y - r * 0.68),
                    pos2(c.x + r * 0.68, c.y - r * 0.68),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x + r * 0.68, c.y - r * 0.68),
                    pos2(c.x + r * 0.68, c.y - r * 0.16),
                ],
                stroke,
            );
        }
    }
}

/// Circular icon button with hover feedback, 2 dp focus ring, tooltip, and AccessKit semantics.
#[allow(clippy::too_many_arguments)]
pub fn circle_icon_button(
    ui: &mut Ui,
    diameter: f32,
    fill: Color32,
    icon: Icon,
    icon_size: f32,
    icon_color: Color32,
    label: &str,
    focus_ring: Color32,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(diameter, diameter), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let draw_fill = if resp.is_pointer_button_down_on() {
            if fill.a() > 0 {
                blend_color(fill, Color32::BLACK, 0.18)
            } else {
                Color32::from_rgba_unmultiplied(128, 138, 156, 48)
            }
        } else if resp.hovered() {
            if fill.a() > 0 {
                blend_color(fill, Color32::WHITE, 0.12)
            } else {
                Color32::from_rgba_unmultiplied(128, 138, 156, 30)
            }
        } else {
            fill
        };
        if draw_fill.a() > 0 {
            p.circle_filled(rect.center(), diameter * 0.5, draw_fill);
        }
        paint_icon(p, rect.center(), icon_size, icon, icon_color);
        if resp.has_focus() {
            p.circle_stroke(rect.center(), diameter * 0.5 + 2.0, Stroke::new(2.0_f32, focus_ring));
        }
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(label)
}

/// Neutral chip visual styles for Concept A Swiss Console.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ChipStyle {
    SolidPill,
    OutlinedSurface,
}

pub fn filter_chip(
    ui: &mut Ui,
    label: &str,
    selected: bool,
    style: ChipStyle,
    p: &LookPalette,
) -> Response {
    let font = if selected {
        font_semibold(13.0)
    } else {
        font_medium(13.0)
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), p.text_primary);
    let (pad_x, h, radius) = match style {
        ChipStyle::SolidPill => (16.0, 32.0, 16u8),
        ChipStyle::OutlinedSurface => (14.0, 34.0, 8u8),
    };
    let size = vec2(galley.size().x + pad_x * 2.0, h);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| {
        WidgetInfo::selected(WidgetType::SelectableLabel, ui.is_enabled(), selected, label)
    });
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let (fill, stroke, text_col) = match style {
            ChipStyle::SolidPill => {
                if selected {
                    (p.accent, Stroke::NONE, p.on_accent)
                } else {
                    let bg = if resp.hovered() {
                        p.surface_3
                    } else {
                        p.surface_2
                    };
                    let st = if p.high_contrast || resp.hovered() {
                        Stroke::new(1.0_f32, p.border)
                    } else {
                        Stroke::NONE
                    };
                    (bg, st, p.text_primary)
                }
            }
            ChipStyle::OutlinedSurface => {
                if selected {
                    (
                        blend_color(p.surface_2, p.accent, 0.22),
                        Stroke::new(1.5_f32, p.accent),
                        p.text_primary,
                    )
                } else {
                    let bg = if resp.hovered() {
                        p.surface_2
                    } else {
                        p.surface_1
                    };
                    (bg, Stroke::new(1.0_f32, p.border), p.text_secondary)
                }
            }
        };
        painter.rect(rect, CornerRadius::same(radius), fill, stroke, StrokeKind::Inside);
        painter.text(rect.center(), Align2::CENTER_CENTER, label, font, text_col);
        if resp.has_focus() {
            paint_focus_ring(painter, rect, radius, p.focus_ring);
        }
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Full-width primary/secondary pill button with hover, focus ring, and AccessKit semantics.
#[allow(clippy::too_many_arguments)]
pub fn pill_action_button(
    ui: &mut Ui,
    width: f32,
    height: f32,
    label: &str,
    fill: Color32,
    text_color: Color32,
    outline: Option<Stroke>,
    focus_ring: Color32,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let draw_fill = if resp.is_pointer_button_down_on() && fill.a() > 0 {
            blend_color(fill, Color32::BLACK, 0.14)
        } else if resp.hovered() && fill.a() > 0 {
            blend_color(fill, Color32::WHITE, 0.08)
        } else {
            fill
        };
        let radius = (height * 0.5).min(24.0) as u8;
        let cr = CornerRadius::same(radius);
        if let Some(st) = outline {
            p.rect(rect, cr, draw_fill, st, StrokeKind::Inside);
        } else {
            p.rect_filled(rect, cr, draw_fill);
        }
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            font_semibold(14.5),
            text_color,
        );
        if resp.has_focus() {
            paint_focus_ring(p, rect, radius, focus_ring);
        }
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Compact pill button for header and banner actions.
pub fn small_pill_button(
    ui: &mut Ui,
    label: &str,
    fill: Color32,
    text_color: Color32,
    outline: Option<Stroke>,
    focus_ring: Color32,
) -> Response {
    let font = font_semibold(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), text_color);
    let size = vec2((galley.size().x + 24.0).max(68.0), 30.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let draw_fill = if resp.is_pointer_button_down_on() && fill.a() > 0 {
            blend_color(fill, Color32::BLACK, 0.15)
        } else if resp.hovered() && fill.a() > 0 {
            blend_color(fill, Color32::WHITE, 0.09)
        } else {
            fill
        };
        let cr = CornerRadius::same(15);
        if let Some(st) = outline {
            p.rect(rect, cr, draw_fill, st, StrokeKind::Inside);
        } else {
            p.rect_filled(rect, cr, draw_fill);
        }
        p.text(rect.center(), Align2::CENTER_CENTER, label, font, text_color);
        if resp.has_focus() {
            paint_focus_ring(p, rect, 15, focus_ring);
        }
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Interactive accessible scrubber with hover thumb expansion, 2 dp focus ring, and AccessKit slider info.
#[allow(clippy::too_many_arguments)]
pub fn interactive_scrubber(
    ui: &mut Ui,
    width: f32,
    fraction: f32,
    active_color: Color32,
    track_color: Color32,
    focus_ring: Color32,
    label: &str,
) -> Option<f32> {
    let frac = fraction.clamp(0.0, 1.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 28.0), Sense::click_and_drag());
    let track_h = 4.0;
    let cy = rect.center().y;
    let track = Rect::from_min_max(
        pos2(rect.left(), cy - track_h * 0.5),
        pos2(rect.right(), cy + track_h * 0.5),
    );

    let mut sought = None;
    let mut display_frac = frac;
    if (resp.dragged() || resp.clicked()) && rect.width() > 1.0 {
        if let Some(pos) = resp.interact_pointer_pos() {
            let f = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
            display_frac = f;
            sought = Some(f);
        }
    }

    resp.widget_info(|| WidgetInfo::slider(ui.is_enabled(), display_frac as f64, label));

    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect_filled(track, CornerRadius::same(2), track_color);
        let fill_x = rect.left() + rect.width() * display_frac;
        let fill_rect = Rect::from_min_max(track.left_top(), pos2(fill_x, track.bottom()));
        p.rect_filled(fill_rect, CornerRadius::same(2), active_color);
        let thumb_r = if resp.dragged() {
            7.5
        } else if resp.hovered() || resp.has_focus() {
            6.5
        } else {
            5.0
        };
        p.circle_filled(pos2(fill_x, cy), thumb_r, active_color);
        if resp.has_focus() {
            paint_focus_ring(p, rect, 6, focus_ring);
        }
    }
    let _ = resp.on_hover_cursor(CursorIcon::PointingHand);
    sought
}

/// Single-pass O(1) text truncation to one line with `…` via `egui::text::LayoutJob`.
pub fn paint_single_line_ellipsis(
    painter: &egui::Painter,
    pos: Pos2,
    max_width: f32,
    text: &str,
    font: FontId,
    color: Color32,
) {
    if max_width <= 8.0 || text.is_empty() {
        return;
    }
    let mut job = egui::text::LayoutJob::single_section(
        text.to_owned(),
        egui::TextFormat::simple(font, color),
    );
    job.wrap = egui::text::TextWrapping {
        max_width,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let galley = painter.layout_job(job);
    painter.galley(pos, galley, color);
}

/// Paints up to 2 lines of text inside `rect` using single-pass `LayoutJob`.
pub fn paint_two_line_text(
    painter: &egui::Painter,
    rect: Rect,
    text: &str,
    font: FontId,
    color: Color32,
) {
    if rect.width() <= 8.0 || text.is_empty() {
        return;
    }
    let mut job = egui::text::LayoutJob::single_section(
        text.to_owned(),
        egui::TextFormat::simple(font, color),
    );
    job.wrap = egui::text::TextWrapping {
        max_width: rect.width(),
        max_rows: 2,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    let galley = painter.layout_job(job);
    let clipped = painter.with_clip_rect(rect);
    let y = rect.top() + ((rect.height() - galley.size().y).max(0.0) * 0.5).min(4.0);
    clipped.galley(pos2(rect.left(), y), galley, color);
}

/// Subtle space helper on the 4 dp grid.
pub fn vspace(ui: &mut Ui, dp: f32) {
    ui.allocate_exact_size(Vec2::new(1.0, dp), Sense::hover());
}
