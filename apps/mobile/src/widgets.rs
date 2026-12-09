//! Custom `egui::Painter` ZeroLog Swiss Console Mobile Widget Kit (WCAG AA/AAA, >= 48 dp Touch Targets).
//!
//! - Single-draw-call rounded cover art with zero redundant placeholder overdraw when opaque
//! - Smooth multi-stop vertical gradients (`egui::Mesh`)
//! - Original geometric vector icons & ZeroLog acoustic-wave Favorites emblem
//! - Accessible `>= 48x48 dp` interactive hit targets with `WidgetInfo` labels & focus rings
//! - Single-pass `LayoutJob` ellipsis truncation (zero binary-search layout loops)

use eframe::egui::{
    self,
    epaint::Vertex,
    pos2,
    text::{LayoutJob, TextWrapping},
    vec2, Align2, Color32, CornerRadius, FontId, Mesh, Pos2, Rect, Response, Sense, Shape, Stroke,
    StrokeKind, Ui, Vec2, WidgetInfo, WidgetType,
};

use crate::artwork::ResolvedArt;
use crate::theme::{fallback_art_colors, sfont_bold, sfont_medium, sfont_semibold, LookPalette};

/// Minimum WCAG/Android touch-target size in density-independent pixels (dp).
pub const MIN_TOUCH_TARGET_DP: f32 = 48.0;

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
    Settings,
    Queue,
    Download,
    Transfer,
    Folder,
}

/// Paints a keyboard/accessibility focus ring around `rect`.
#[inline]
pub fn paint_focus_ring(
    painter: &egui::Painter,
    rect: Rect,
    corner_radius: CornerRadius,
    focus_ring: Color32,
) {
    painter.rect_stroke(
        rect.expand(1.5),
        corner_radius,
        Stroke::new(2.0_f32, focus_ring),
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

/// Paints a smooth 3-stop vertical gradient (ideal for ambient top washes and Now Playing backdrops).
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

/// Paints album cover art in a single draw call when loaded & opaque (zero placeholder overdraw!).
/// Uses `fallback_icon` when art is loading or absent so radio/track cards never double-paint icons.
pub fn paint_cover_art_with_fallback(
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
        let shape = egui::epaint::RectShape::filled(rect, cr, Color32::from_white_alpha(a.alpha))
            .with_texture(a.tex_id, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)));
        painter.add(shape);
        return;
    }

    let (c_top, c_bot) = fallback_art_colors(seed);
    painter.rect_filled(rect, cr, c_bot);
    painter.rect_stroke(
        rect,
        cr,
        Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(c_top.r(), c_top.g(), c_top.b(), 140),
        ),
        StrokeKind::Inside,
    );
    let icon_size = (rect.width().min(rect.height()) * 0.38).clamp(16.0, 48.0);
    paint_icon(
        painter,
        rect.center(),
        icon_size,
        fallback_icon,
        Color32::from_rgba_unmultiplied(243, 245, 248, 175),
    );
}

/// Convenience wrapper for music track/playlist covers using [`Icon::MusicNote`] as fallback.
pub fn paint_cover_art(
    painter: &egui::Painter,
    rect: Rect,
    radius: u8,
    art: Option<&ResolvedArt>,
    seed: &str,
) {
    paint_cover_art_with_fallback(painter, rect, radius, art, seed, Icon::MusicNote);
}

/// Original ZeroLog acoustic-wave Favorites emblem (`#193A39 -> #0E1C22`).
pub fn paint_favorites_emblem(painter: &egui::Painter, rect: Rect, radius: u8) {
    let cr = CornerRadius::same(radius);
    let top_col = Color32::from_rgb(0x19, 0x3A, 0x39);
    let bot_col = Color32::from_rgb(0x0E, 0x1C, 0x22);
    painter.rect_filled(rect, cr, bot_col);
    let top_band = Rect::from_min_max(
        rect.left_top(),
        pos2(rect.right(), rect.top() + rect.height() * 0.56),
    );
    painter.rect_filled(
        top_band,
        CornerRadius {
            nw: radius,
            ne: radius,
            sw: 0,
            se: 0,
        },
        top_col,
    );
    painter.rect_stroke(
        rect,
        cr,
        Stroke::new(1.0_f32, Color32::from_rgb(0x2D, 0x61, 0x5E)),
        StrokeKind::Inside,
    );

    // 5 symmetric ZeroLog acoustic-wave bars centered inside the tile
    let c = rect.center();
    let unit = rect.width().min(rect.height());
    let bar_w = (unit * 0.085).clamp(2.5, 6.0);
    let gap = bar_w * 0.85;
    let heights = [0.22_f32, 0.42, 0.60, 0.42, 0.22];
    let colors = [
        Color32::from_rgb(0x36, 0xD6, 0xB7),
        Color32::from_rgb(0x6C, 0xE5, 0xCE),
        Color32::from_rgb(0xF3, 0xF5, 0xF8),
        Color32::from_rgb(0x6C, 0xE5, 0xCE),
        Color32::from_rgb(0x36, 0xD6, 0xB7),
    ];
    let total_w = 5.0 * bar_w + 4.0 * gap;
    let start_x = c.x - total_w * 0.5;
    for i in 0..5 {
        let h = (unit * heights[i]).max(6.0);
        let x0 = start_x + (i as f32) * (bar_w + gap);
        let bar = Rect::from_min_size(pos2(x0, c.y - h * 0.5), vec2(bar_w, h));
        painter.rect_filled(
            bar,
            CornerRadius::same((bar_w * 0.5).ceil() as u8),
            colors[i],
        );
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
                    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 150),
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
            painter.line_segment(
                [pos2(c.x - r * 0.56, c.y), pos2(c.x + r * 0.56, c.y)],
                stroke,
            );
            painter.line_segment(
                [pos2(c.x, c.y - r * 0.56), pos2(c.x, c.y + r * 0.56)],
                stroke,
            );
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
        Icon::Settings => {
            // Precision Swiss Console horizontal sliders mark
            let y_top = c.y - r * 0.44;
            let y_mid = c.y;
            let y_bot = c.y + r * 0.44;
            painter.line_segment(
                [pos2(c.x - r * 0.72, y_top), pos2(c.x + r * 0.72, y_top)],
                stroke,
            );
            painter.line_segment(
                [pos2(c.x - r * 0.72, y_mid), pos2(c.x + r * 0.72, y_mid)],
                stroke,
            );
            painter.line_segment(
                [pos2(c.x - r * 0.72, y_bot), pos2(c.x + r * 0.72, y_bot)],
                stroke,
            );
            let kr = (r * 0.20).max(2.0);
            painter.circle_filled(pos2(c.x - r * 0.24, y_top), kr, color);
            painter.circle_filled(pos2(c.x + r * 0.28, y_mid), kr, color);
            painter.circle_filled(pos2(c.x - r * 0.12, y_bot), kr, color);
        }
        Icon::Queue => {
            let y1 = c.y - r * 0.48;
            let y2 = c.y;
            let y3 = c.y + r * 0.48;
            painter.line_segment([pos2(c.x - r * 0.70, y1), pos2(c.x + r * 0.70, y1)], stroke);
            painter.line_segment([pos2(c.x - r * 0.70, y2), pos2(c.x + r * 0.70, y2)], stroke);
            painter.line_segment([pos2(c.x - r * 0.70, y3), pos2(c.x + r * 0.28, y3)], stroke);
            let tri = vec![
                pos2(c.x + r * 0.42, y3 - r * 0.24),
                pos2(c.x + r * 0.78, y3),
                pos2(c.x + r * 0.42, y3 + r * 0.24),
            ];
            painter.add(Shape::convex_polygon(tri, color, Stroke::NONE));
        }
        Icon::Download => {
            // Downward shaft + chevron + grounded tray
            painter.line_segment(
                [pos2(c.x, c.y - r * 0.68), pos2(c.x, c.y + r * 0.26)],
                stroke,
            );
            painter.add(Shape::line(
                vec![
                    pos2(c.x - r * 0.44, c.y - r * 0.12),
                    pos2(c.x, c.y + r * 0.34),
                    pos2(c.x + r * 0.44, c.y - r * 0.12),
                ],
                stroke,
            ));
            painter.add(Shape::line(
                vec![
                    pos2(c.x - r * 0.68, c.y + r * 0.38),
                    pos2(c.x - r * 0.68, c.y + r * 0.68),
                    pos2(c.x + r * 0.68, c.y + r * 0.68),
                    pos2(c.x + r * 0.68, c.y + r * 0.38),
                ],
                stroke,
            ));
        }
        Icon::Transfer => {
            // Bidirectional horizontal Swiss Console transfer arrows
            let top_y = c.y - r * 0.32;
            let bot_y = c.y + r * 0.32;
            painter.line_segment([pos2(c.x - r * 0.68, top_y), pos2(c.x + r * 0.62, top_y)], stroke);
            painter.add(Shape::line(
                vec![
                    pos2(c.x + r * 0.30, top_y - r * 0.28),
                    pos2(c.x + r * 0.66, top_y),
                    pos2(c.x + r * 0.30, top_y + r * 0.28),
                ],
                stroke,
            ));
            painter.line_segment([pos2(c.x + r * 0.68, bot_y), pos2(c.x - r * 0.62, bot_y)], stroke);
            painter.add(Shape::line(
                vec![
                    pos2(c.x - r * 0.30, bot_y - r * 0.28),
                    pos2(c.x - r * 0.66, bot_y),
                    pos2(c.x - r * 0.30, bot_y + r * 0.28),
                ],
                stroke,
            ));
        }
        Icon::Folder => {
            // Clean geometric folder silhouette
            painter.add(Shape::line(
                vec![
                    pos2(c.x - r * 0.72, c.y - r * 0.52),
                    pos2(c.x - r * 0.16, c.y - r * 0.52),
                    pos2(c.x + r * 0.04, c.y - r * 0.28),
                    pos2(c.x + r * 0.72, c.y - r * 0.28),
                    pos2(c.x + r * 0.72, c.y + r * 0.58),
                    pos2(c.x - r * 0.72, c.y + r * 0.58),
                    pos2(c.x - r * 0.72, c.y - r * 0.52),
                ],
                stroke,
            ));
        }
    }
}

/// Circular icon button with strictly `>= 48x48 dp` touch target, `WidgetInfo`, and focus ring.
#[allow(clippy::too_many_arguments)]
pub fn circle_icon_button(
    ui: &mut Ui,
    visual_diameter: f32,
    fill: Color32,
    icon: Icon,
    icon_size: f32,
    icon_color: Color32,
    a11y_label: &str,
    focus_ring: Color32,
) -> Response {
    let hit = visual_diameter.max(MIN_TOUCH_TARGET_DP);
    let (rect, resp) = ui.allocate_exact_size(vec2(hit, hit), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), a11y_label));
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let draw_r = (visual_diameter * 0.5).min(hit * 0.5);
        if fill.a() > 0 {
            let draw_fill = if resp.is_pointer_button_down_on() {
                Color32::from_rgba_unmultiplied(
                    fill.r(),
                    fill.g(),
                    fill.b(),
                    fill.a().saturating_sub(36),
                )
            } else {
                fill
            };
            p.circle_filled(rect.center(), draw_r, draw_fill);
        }
        paint_icon(p, rect.center(), icon_size, icon, icon_color);
        if resp.has_focus() {
            let ring_r = Rect::from_center_size(rect.center(), vec2(draw_r * 2.0, draw_r * 2.0));
            paint_focus_ring(p, ring_r, CornerRadius::same(255), focus_ring);
        }
    }
    resp
}

/// Rounded-square FAB (`56x56 dp`, `r=16`) with `WidgetInfo` and focus ring.
#[allow(clippy::too_many_arguments)]
pub fn rounded_fab(
    ui: &mut Ui,
    rect: Rect,
    radius: u8,
    fill: Color32,
    icon: Icon,
    icon_color: Color32,
    a11y_label: &str,
    focus_ring: Color32,
) -> Response {
    let resp = ui.interact(rect, ui.id().with("fab"), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), a11y_label));
    let p = ui.painter();
    p.rect_filled(
        rect.expand(1.5).translate(vec2(0.0, 2.0)),
        CornerRadius::same(radius.saturating_add(1)),
        Color32::from_rgba_unmultiplied(0, 0, 0, 100),
    );
    p.rect_filled(rect, CornerRadius::same(radius), fill);
    paint_icon(p, rect.center(), rect.width() * 0.42, icon, icon_color);
    if resp.has_focus() {
        paint_focus_ring(p, rect, CornerRadius::same(radius), focus_ring);
    }
    resp
}

/// Swiss Console chip style: solid pill (`SolidPill`) or bordered surface (`OutlinedSurface`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ChipStyle {
    SolidPill,
    OutlinedSurface,
}

/// Filter / workspace chip with `>= 48x48 dp` touch target, WCAG contrast tokens, `WidgetInfo`, and focus ring.
pub fn filter_chip(
    ui: &mut Ui,
    label: &str,
    selected: bool,
    style: ChipStyle,
    p: LookPalette,
    font_scale: f32,
) -> Response {
    let font = if selected {
        sfont_semibold(13.0, font_scale)
    } else {
        sfont_medium(13.0, font_scale)
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), p.text_primary);
    let pad_x = match style {
        ChipStyle::SolidPill => 16.0,
        ChipStyle::OutlinedSurface => 14.0,
    };
    let hit_w = (galley.size().x + pad_x * 2.0).max(MIN_TOUCH_TARGET_DP);
    let hit_h = (galley.size().y + 18.0).max(MIN_TOUCH_TARGET_DP);
    let (rect, resp) = ui.allocate_exact_size(vec2(hit_w, hit_h), Sense::click());
    resp.widget_info(|| {
        WidgetInfo::selected(
            WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            label,
        )
    });

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let vis_h = (galley.size().y + 16.0).clamp(36.0, hit_h);
        let vis_rect = Rect::from_center_size(rect.center(), vec2(hit_w, vis_h));
        let (cr, fill, stroke, text_col) = match style {
            ChipStyle::SolidPill => {
                let fill = if selected { p.accent } else { p.surface_2 };
                let stroke = if selected {
                    Stroke::NONE
                } else {
                    p.border_stroke()
                };
                let text_col = if selected {
                    p.on_accent
                } else {
                    p.text_primary
                };
                (CornerRadius::same(255), fill, stroke, text_col)
            }
            ChipStyle::OutlinedSurface => {
                let fill = if selected { p.accent } else { p.surface_1 };
                let stroke = if selected {
                    Stroke::NONE
                } else {
                    p.border_stroke()
                };
                let text_col = if selected {
                    p.on_accent
                } else {
                    p.text_primary
                };
                (CornerRadius::same(10), fill, stroke, text_col)
            }
        };
        if stroke != Stroke::NONE {
            painter.rect(vis_rect, cr, fill, stroke, StrokeKind::Inside);
        } else {
            painter.rect_filled(vis_rect, cr, fill);
        }
        painter.text(
            vis_rect.center(),
            Align2::CENTER_CENTER,
            label,
            font,
            text_col,
        );
        if resp.has_focus() {
            paint_focus_ring(painter, vis_rect, cr, p.focus_ring);
        }
    }
    resp
}

/// Full-width 1-click pill action button (`>= 48 dp` height) with `WidgetInfo` and focus ring.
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
    font_scale: f32,
) -> Response {
    let w = width.max(MIN_TOUCH_TARGET_DP);
    let h = height.max(MIN_TOUCH_TARGET_DP);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let draw_fill = if resp.is_pointer_button_down_on() && fill.a() > 0 {
            Color32::from_rgba_unmultiplied(
                fill.r(),
                fill.g(),
                fill.b(),
                fill.a().saturating_sub(32),
            )
        } else {
            fill
        };
        let cr = CornerRadius::same((h * 0.5).min(255.0) as u8);
        if let Some(st) = outline {
            painter.rect(rect, cr, draw_fill, st, StrokeKind::Inside);
        } else {
            painter.rect_filled(rect, cr, draw_fill);
        }
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            sfont_bold(15.0, font_scale),
            text_color,
        );
        if resp.has_focus() {
            paint_focus_ring(painter, rect, cr, focus_ring);
        }
    }
    resp
}

/// Compact pill button with strictly `>= 48x48 dp` touch target, `WidgetInfo`, and focus ring.
#[allow(clippy::too_many_arguments)]
pub fn small_pill_button(
    ui: &mut Ui,
    label: &str,
    fill: Color32,
    text_color: Color32,
    outline: Option<Stroke>,
    focus_ring: Color32,
    font_scale: f32,
) -> Response {
    let font = sfont_semibold(12.5, font_scale);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), text_color);
    let hit_w = (galley.size().x + 28.0).max(MIN_TOUCH_TARGET_DP);
    let hit_h = (galley.size().y + 18.0).max(MIN_TOUCH_TARGET_DP);
    let (rect, resp) = ui.allocate_exact_size(vec2(hit_w, hit_h), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let vis_h = (galley.size().y + 16.0).clamp(36.0, hit_h);
        let vis_rect = Rect::from_center_size(rect.center(), vec2(hit_w, vis_h));
        let cr = CornerRadius::same((vis_h * 0.5).min(255.0) as u8);
        let draw_fill = if resp.is_pointer_button_down_on() && fill.a() > 0 {
            Color32::from_rgba_unmultiplied(
                fill.r(),
                fill.g(),
                fill.b(),
                fill.a().saturating_sub(28),
            )
        } else {
            fill
        };
        if let Some(st) = outline {
            painter.rect(vis_rect, cr, draw_fill, st, StrokeKind::Inside);
        } else {
            painter.rect_filled(vis_rect, cr, draw_fill);
        }
        painter.text(
            vis_rect.center(),
            Align2::CENTER_CENTER,
            label,
            font,
            text_color,
        );
        if resp.has_focus() {
            paint_focus_ring(painter, vis_rect, cr, focus_ring);
        }
    }
    resp
}

/// Interactive thin mobile scrubber (4 dp track + 12/16 dp thumb inside a `>= 48 dp` touch zone).
/// Returns `Some(new_fraction)` when the user taps or drags the scrubber.
#[allow(clippy::too_many_arguments)]
pub fn interactive_scrubber(
    ui: &mut Ui,
    width: f32,
    fraction: f32,
    active_color: Color32,
    track_color: Color32,
    focus_ring: Color32,
    a11y_label: &str,
) -> Option<f32> {
    let frac = fraction.clamp(0.0, 1.0);
    let (rect, resp) = ui.allocate_exact_size(
        vec2(width.max(MIN_TOUCH_TARGET_DP), MIN_TOUCH_TARGET_DP),
        Sense::click_and_drag(),
    );
    resp.widget_info(|| WidgetInfo::slider(ui.is_enabled(), (frac * 100.0) as f64, a11y_label));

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

    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect_filled(track, CornerRadius::same(2), track_color);
        let fill_x = rect.left() + rect.width() * display_frac;
        let fill_rect = Rect::from_min_max(track.left_top(), pos2(fill_x, track.bottom()));
        p.rect_filled(fill_rect, CornerRadius::same(2), active_color);
        let thumb_r = if resp.dragged() { 8.0 } else { 6.0 };
        p.circle_filled(pos2(fill_x, cy), thumb_r, active_color);
        if resp.has_focus() {
            paint_focus_ring(p, rect.shrink(2.0), CornerRadius::same(8), focus_ring);
        }
    }
    sought
}

/// Truncates text in a single `LayoutJob` pass to 1 line with `…` (zero binary search).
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
    let mut job = LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = TextWrapping {
        max_width,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let galley = painter.layout_job(job);
    painter.galley(pos, galley, color);
}

/// Paints up to 2 lines of text inside `rect` in a single `LayoutJob` pass with clean `…` truncation.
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
    let mut job = LayoutJob::simple(text.to_string(), font, color, rect.width());
    job.wrap.max_rows = 2;
    job.wrap.overflow_character = Some('…');
    let galley = painter.layout_job(job);
    let clipped = painter.with_clip_rect(rect);
    let y = rect.top() + ((rect.height() - galley.size().y).max(0.0) * 0.5).min(4.0);
    clipped.galley(pos2(rect.left(), y), galley, color);
}

/// Circular profile avatar button with `>= 48x48 dp` touch target, `WidgetInfo`, and focus ring.
pub fn avatar_button(
    ui: &mut Ui,
    visual_diameter: f32,
    initial: &str,
    p: LookPalette,
    connected_dot: bool,
    a11y_label: &str,
) -> Response {
    let hit = visual_diameter.max(MIN_TOUCH_TARGET_DP);
    let (rect, resp) = ui.allocate_exact_size(vec2(hit, hit), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), a11y_label));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let draw_d = visual_diameter.clamp(32.0, hit);
        let r = draw_d * 0.5;
        painter.circle_filled(rect.center(), r, p.accent);
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            initial,
            sfont_bold((draw_d * 0.42).max(13.0), 1.0),
            p.on_accent,
        );
        if connected_dot {
            let dot_c = pos2(rect.center().x + r * 0.72, rect.center().y + r * 0.72);
            painter.circle_filled(dot_c, 5.5, p.bg);
            painter.circle_filled(dot_c, 3.8, p.success);
        }
        if resp.has_focus() {
            let vis = Rect::from_center_size(rect.center(), vec2(draw_d, draw_d));
            paint_focus_ring(painter, vis, CornerRadius::same(255), p.focus_ring);
        }
    }
    resp
}

/// Subtle space helper so layout code stays readable on the strict 4 dp grid.
pub fn vspace(ui: &mut Ui, dp: f32) {
    ui.allocate_exact_size(Vec2::new(1.0, dp.max(0.0)), Sense::hover());
}
