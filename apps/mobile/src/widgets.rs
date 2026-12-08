//! Custom `egui::Painter` Mobile Widget Kit (144 Hz Vulkan, Zero Default-egui Chrome).
//!
//! Every visual primitive here is drawn directly with `egui::Painter` and `egui::Mesh`:
//! - Single-draw-call rounded cover art (`RectShape::filled().with_texture`)
//! - Smooth multi-stop vertical gradients & ambient glows (`egui::Mesh`, zero custom shaders)
//! - Razor-sharp geometric vector icons (no broken Unicode glyphs or stock text buttons)
//! - Provider-authentic chips (Spotify pill, YouTube Music glass chip, VLC underline tab)
//! - Thin scrubbers with generous 40 dp mobile touch targets
//! - Circular Play/Pause buttons, Spotify emerald FAB, VLC orange rounded-square FAB

use eframe::egui::{
    self, epaint::Vertex, pos2, vec2, Align2, Color32, CornerRadius, FontId, Mesh, Pos2, Rect,
    Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
};

use crate::artwork::ResolvedArt;
use crate::theme::{fallback_art_colors, font_bold, font_medium, font_semibold};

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
    VlcCone,
    MusicNote,
    Radio,
    User,
    Video,
    Plus,
    Refresh,
}

/// Paints a smooth 2-stop vertical gradient rectangle using an `egui::Mesh` (zero custom shaders).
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
    mesh.vertices.push(Vertex { pos: rect.left_top(), uv, color: top });
    mesh.vertices.push(Vertex { pos: rect.right_top(), uv, color: top });
    mesh.vertices.push(Vertex { pos: rect.right_bottom(), uv, color: bottom });
    mesh.vertices.push(Vertex { pos: rect.left_bottom(), uv, color: bottom });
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
    mesh.vertices.push(Vertex { pos: rect.left_top(), uv, color: top });
    mesh.vertices.push(Vertex { pos: rect.right_top(), uv, color: top });
    mesh.vertices.push(Vertex { pos: pos2(rect.right(), mid_y), uv, color: mid });
    mesh.vertices.push(Vertex { pos: pos2(rect.left(), mid_y), uv, color: mid });
    mesh.vertices.push(Vertex { pos: rect.right_bottom(), uv, color: bottom });
    mesh.vertices.push(Vertex { pos: rect.left_bottom(), uv, color: bottom });
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3, 3, 2, 4, 3, 4, 5]);
    painter.add(Shape::mesh(mesh));
}

/// Paints album cover art in a single draw call with rounded corners (or circular when radius >= size/2).
/// Falls back to a tasteful deterministic dark gradient + subtle vector note when art is loading or missing.
pub fn paint_cover_art(
    painter: &egui::Painter,
    rect: Rect,
    radius: u8,
    art: Option<&ResolvedArt>,
    seed: &str,
) {
    let (c_top, c_bot) = fallback_art_colors(seed);
    let cr = CornerRadius::same(radius);

    // Base placeholder surface (always painted underneath so fade-in looks silky)
    painter.rect_filled(rect, cr, c_bot);
    let inner_glow = Rect::from_min_max(
        rect.left_top(),
        pos2(rect.right(), rect.top() + rect.height() * 0.62),
    );
    painter.rect_filled(
        inner_glow,
        CornerRadius { nw: radius, ne: radius, sw: 0, se: 0 },
        Color32::from_rgba_unmultiplied(c_top.r(), c_top.g(), c_top.b(), 155),
    );

    if let Some(a) = art {
        let shape = egui::epaint::RectShape::filled(
            rect,
            cr,
            Color32::from_white_alpha(a.alpha),
        )
        .with_texture(
            a.tex_id,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        );
        painter.add(shape);
    } else {
        let icon_size = (rect.width().min(rect.height()) * 0.36).clamp(14.0, 48.0);
        paint_icon(
            painter,
            rect.center(),
            icon_size,
            Icon::MusicNote,
            Color32::from_rgba_unmultiplied(255, 255, 255, 110),
        );
    }
}

/// Signature Spotify "Lieblingssongs" purple-to-cyan gradient heart cover tile.
pub fn paint_liked_songs_art(painter: &egui::Painter, rect: Rect, radius: u8) {
    let cr = CornerRadius::same(radius);
    painter.rect_filled(rect, cr, Color32::from_rgb(0x45, 0x0A, 0xF5));
    let bottom_half = Rect::from_min_max(
        pos2(rect.left(), rect.top() + rect.height() * 0.45),
        rect.right_bottom(),
    );
    painter.rect_filled(
        bottom_half,
        CornerRadius { nw: 0, ne: 0, sw: radius, se: radius },
        Color32::from_rgba_unmultiplied(0xC4, 0xEF, 0xD9, 130),
    );
    let heart_size = (rect.width().min(rect.height()) * 0.40).clamp(14.0, 44.0);
    paint_icon(painter, rect.center(), heart_size, Icon::HeartFilled, Color32::WHITE);
}

/// Paints crisp geometric vector icons at any display density (3.25× RedMagic 11 Pro ready).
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
                // Door cutout
                let door = Rect::from_min_max(
                    pos2(c.x - r * 0.22, c.y + r * 0.14),
                    pos2(c.x + r * 0.22, c.y + r * 0.78),
                );
                painter.rect_filled(door, CornerRadius::same(2), Color32::from_rgb(0x12, 0x12, 0x12));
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
            let bar1 = Rect::from_min_max(pos2(c.x - r * 0.72, c.y - r * 0.74), pos2(c.x - r * 0.72 + w, c.y + r * 0.76));
            let bar2 = Rect::from_min_max(pos2(c.x - r * 0.22, c.y - r * 0.74), pos2(c.x - r * 0.22 + w, c.y + r * 0.76));
            if matches!(icon, Icon::LibraryFilled) {
                painter.rect_filled(bar1, CornerRadius::same(1), color);
                painter.rect_filled(bar2, CornerRadius::same(1), color);
                painter.line_segment(
                    [pos2(c.x + r * 0.26, c.y - r * 0.68), pos2(c.x + r * 0.68, c.y + r * 0.72)],
                    Stroke::new(w * 1.15, color),
                );
            } else {
                painter.line_segment([pos2(c.x - r * 0.64, c.y - r * 0.74), pos2(c.x - r * 0.64, c.y + r * 0.74)], stroke);
                painter.line_segment([pos2(c.x - r * 0.16, c.y - r * 0.74), pos2(c.x - r * 0.16, c.y + r * 0.74)], stroke);
                painter.line_segment([pos2(c.x + r * 0.26, c.y - r * 0.68), pos2(c.x + r * 0.68, c.y + r * 0.72)], stroke);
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
            let left = Rect::from_min_max(pos2(c.x - gap - bw, c.y - r * 0.66), pos2(c.x - gap, c.y + r * 0.66));
            let right = Rect::from_min_max(pos2(c.x + gap, c.y - r * 0.66), pos2(c.x + gap + bw, c.y + r * 0.66));
            painter.rect_filled(left, CornerRadius::same(2), color);
            painter.rect_filled(right, CornerRadius::same(2), color);
        }
        Icon::Prev => {
            let bar = Rect::from_min_max(pos2(c.x - r * 0.68, c.y - r * 0.60), pos2(c.x - r * 0.46, c.y + r * 0.60));
            painter.rect_filled(bar, CornerRadius::same(1), color);
            let tri = vec![
                pos2(c.x + r * 0.62, c.y - r * 0.60),
                pos2(c.x - r * 0.40, c.y),
                pos2(c.x + r * 0.62, c.y + r * 0.60),
            ];
            painter.add(Shape::convex_polygon(tri, color, Stroke::NONE));
        }
        Icon::Next => {
            let bar = Rect::from_min_max(pos2(c.x + r * 0.46, c.y - r * 0.60), pos2(c.x + r * 0.68, c.y + r * 0.60));
            painter.rect_filled(bar, CornerRadius::same(1), color);
            let tri = vec![
                pos2(c.x - r * 0.62, c.y - r * 0.60),
                pos2(c.x + r * 0.40, c.y),
                pos2(c.x - r * 0.62, c.y + r * 0.60),
            ];
            painter.add(Shape::convex_polygon(tri, color, Stroke::NONE));
        }
        Icon::Shuffle => {
            painter.line_segment([pos2(c.x - r * 0.72, c.y - r * 0.44), pos2(c.x + r * 0.56, c.y + r * 0.44)], stroke);
            painter.line_segment([pos2(c.x - r * 0.72, c.y + r * 0.44), pos2(c.x + r * 0.56, c.y - r * 0.44)], stroke);
            painter.line_segment([pos2(c.x + r * 0.28, c.y - r * 0.62), pos2(c.x + r * 0.66, c.y - r * 0.44)], stroke);
            painter.line_segment([pos2(c.x + r * 0.28, c.y + r * 0.62), pos2(c.x + r * 0.66, c.y + r * 0.44)], stroke);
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
            let palm = Rect::from_min_max(pos2(c.x - r * 0.24, c.y - r * 0.14), pos2(c.x + r * 0.68, c.y + r * 0.66));
            painter.rect_stroke(palm, CornerRadius::same(3), stroke, StrokeKind::Middle);
            let cuff = Rect::from_min_max(pos2(c.x - r * 0.70, c.y - r * 0.06), pos2(c.x - r * 0.38, c.y + r * 0.66));
            painter.rect_filled(cuff, CornerRadius::same(1), color);
            painter.line_segment([pos2(c.x - r * 0.16, c.y - r * 0.14), pos2(c.x + r * 0.08, c.y - r * 0.72)], stroke);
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
            painter.line_segment([pos2(c.x - r * 0.52, c.y - r * 0.52), pos2(c.x + r * 0.52, c.y + r * 0.52)], stroke);
            painter.line_segment([pos2(c.x + r * 0.52, c.y - r * 0.52), pos2(c.x - r * 0.52, c.y + r * 0.52)], stroke);
        }
        Icon::Equalizer => {
            let bw = r * 0.28;
            let b1 = Rect::from_min_max(pos2(c.x - r * 0.72, c.y + r * 0.04), pos2(c.x - r * 0.72 + bw, c.y + r * 0.72));
            let b2 = Rect::from_min_max(pos2(c.x - bw * 0.5, c.y - r * 0.72), pos2(c.x + bw * 0.5, c.y + r * 0.72));
            let b3 = Rect::from_min_max(pos2(c.x + r * 0.72 - bw, c.y - r * 0.26), pos2(c.x + r * 0.72, c.y + r * 0.72));
            painter.rect_filled(b1, CornerRadius::same(1), color);
            painter.rect_filled(b2, CornerRadius::same(1), color);
            painter.rect_filled(b3, CornerRadius::same(1), color);
        }
        Icon::VlcCone => {
            // Iconic VLC geometric traffic cone in orange + two white stripes
            let cone = vec![
                pos2(c.x - r * 0.18, c.y - r * 0.78),
                pos2(c.x + r * 0.18, c.y - r * 0.78),
                pos2(c.x + r * 0.62, c.y + r * 0.58),
                pos2(c.x - r * 0.62, c.y + r * 0.58),
            ];
            painter.add(Shape::convex_polygon(cone, color, Stroke::NONE));
            let base = Rect::from_min_max(pos2(c.x - r * 0.80, c.y + r * 0.52), pos2(c.x + r * 0.80, c.y + r * 0.78));
            painter.rect_filled(base, CornerRadius::same(2), color);
            painter.line_segment(
                [pos2(c.x - r * 0.30, c.y - r * 0.24), pos2(c.x + r * 0.30, c.y - r * 0.24)],
                Stroke::new((size * 0.12).clamp(1.5, 3.0), Color32::WHITE),
            );
            painter.line_segment(
                [pos2(c.x - r * 0.46, c.y + r * 0.18), pos2(c.x + r * 0.46, c.y + r * 0.18)],
                Stroke::new((size * 0.12).clamp(1.5, 3.0), Color32::WHITE),
            );
        }
        Icon::MusicNote => {
            painter.line_segment([pos2(c.x + r * 0.16, c.y - r * 0.66), pos2(c.x + r * 0.16, c.y + r * 0.36)], stroke);
            painter.line_segment([pos2(c.x + r * 0.16, c.y - r * 0.66), pos2(c.x + r * 0.68, c.y - r * 0.44)], Stroke::new(sw * 1.4, color));
            painter.circle_filled(pos2(c.x - r * 0.14, c.y + r * 0.42), r * 0.30, color);
        }
        Icon::Radio => {
            painter.circle_filled(c, r * 0.20, color);
            painter.circle_stroke(c, r * 0.48, stroke);
            painter.circle_stroke(c, r * 0.78, Stroke::new(sw * 0.85, Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 150)));
        }
        Icon::User => {
            painter.circle_filled(pos2(c.x, c.y - r * 0.26), r * 0.32, color);
            let body = Rect::from_min_max(pos2(c.x - r * 0.56, c.y + r * 0.18), pos2(c.x + r * 0.56, c.y + r * 0.72));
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
    }
}

/// Circular icon button (e.g. 64dp Spotify Play circle, 52dp Spotify emerald FAB, 44dp transport hit target).
pub fn circle_icon_button(
    ui: &mut Ui,
    diameter: f32,
    fill: Color32,
    icon: Icon,
    icon_size: f32,
    icon_color: Color32,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(diameter, diameter), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if fill.a() > 0 {
            let draw_fill = if resp.is_pointer_button_down_on() {
                Color32::from_rgba_unmultiplied(fill.r(), fill.g(), fill.b(), fill.a().saturating_sub(36))
            } else {
                fill
            };
            p.circle_filled(rect.center(), diameter * 0.5, draw_fill);
        }
        paint_icon(p, rect.center(), icon_size, icon, icon_color);
    }
    resp
}

/// Rounded-square FAB (VLC `#FF8800` Shuffle FAB, `56×56 dp`, `r=16`).
pub fn rounded_fab(
    ui: &mut Ui,
    rect: Rect,
    radius: u8,
    fill: Color32,
    icon: Icon,
    icon_color: Color32,
) -> Response {
    let resp = ui.interact(rect, ui.id().with("fab"), Sense::click());
    let p = ui.painter();
    // Subtle dark elevation halo (no harsh drop shadow)
    p.rect_filled(
        rect.expand(1.5).translate(vec2(0.0, 2.0)),
        CornerRadius::same(radius.saturating_add(1)),
        Color32::from_rgba_unmultiplied(0, 0, 0, 110),
    );
    p.rect_filled(rect, CornerRadius::same(radius), fill);
    paint_icon(p, rect.center(), rect.width() * 0.42, icon, icon_color);
    resp
}

/// Pill chip for Spotify (`r=255`, borderless) or YouTube Music (`r=8`, translucent glass + subtle hairline).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ChipStyle {
    Spotify,
    YtGlass,
}

pub fn filter_chip(
    ui: &mut Ui,
    label: &str,
    selected: bool,
    style: ChipStyle,
    accent: Color32,
) -> Response {
    let font = if selected { font_semibold(13.0) } else { font_medium(13.0) };
    let galley = ui.painter().layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE);
    let pad_x = match style {
        ChipStyle::Spotify => 16.0,
        ChipStyle::YtGlass => 14.0,
    };
    let h = match style {
        ChipStyle::Spotify => 32.0,
        ChipStyle::YtGlass => 34.0,
    };
    let size = vec2(galley.size().x + pad_x * 2.0, h);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        match style {
            ChipStyle::Spotify => {
                let fill = if selected {
                    accent
                } else {
                    Color32::from_rgb(0x28, 0x28, 0x28)
                };
                let text_col = if selected { Color32::BLACK } else { Color32::WHITE };
                p.rect_filled(rect, CornerRadius::same(255), fill);
                p.text(rect.center(), Align2::CENTER_CENTER, label, font, text_col);
            }
            ChipStyle::YtGlass => {
                let fill = if selected {
                    Color32::WHITE
                } else {
                    Color32::from_rgba_unmultiplied(255, 255, 255, 26)
                };
                let stroke = if selected {
                    Stroke::NONE
                } else {
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 34))
                };
                let text_col = if selected { Color32::from_rgb(0x03, 0x03, 0x03) } else { Color32::WHITE };
                p.rect(rect, CornerRadius::same(8), fill, stroke, StrokeKind::Inside);
                p.text(rect.center(), Align2::CENTER_CENTER, label, font, text_col);
            }
        }
    }
    resp
}

/// Full-width minimalist 1-click pill button (e.g. "Mit YouTube Music anmelden", "Mit Spotify anmelden").
pub fn pill_action_button(
    ui: &mut Ui,
    width: f32,
    height: f32,
    label: &str,
    fill: Color32,
    text_color: Color32,
    outline: Option<Stroke>,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let draw_fill = if resp.is_pointer_button_down_on() && fill.a() > 0 {
            Color32::from_rgba_unmultiplied(fill.r(), fill.g(), fill.b(), fill.a().saturating_sub(32))
        } else {
            fill
        };
        let cr = CornerRadius::same((height * 0.5).min(255.0) as u8);
        if let Some(st) = outline {
            p.rect(rect, cr, draw_fill, st, StrokeKind::Inside);
        } else {
            p.rect_filled(rect, cr, draw_fill);
        }
        p.text(rect.center(), Align2::CENTER_CENTER, label, font_bold(15.0), text_color);
    }
    resp
}

/// Compact pill button for header actions ("Alle abspielen", "Anmelden", "Sync").
pub fn small_pill_button(
    ui: &mut Ui,
    label: &str,
    fill: Color32,
    text_color: Color32,
    outline: Option<Stroke>,
) -> Response {
    let font = font_semibold(12.5);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font.clone(), text_color);
    let size = vec2((galley.size().x + 24.0).max(68.0), 30.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if let Some(st) = outline {
            p.rect(rect, CornerRadius::same(15), fill, st, StrokeKind::Inside);
        } else {
            p.rect_filled(rect, CornerRadius::same(15), fill);
        }
        p.text(rect.center(), Align2::CENTER_CENTER, label, font, text_color);
    }
    resp
}

/// Interactive thin mobile scrubber (3.5 dp track + 12 dp thumb inside a generous 36 dp touch zone).
/// Returns `Some(new_fraction)` when the user taps or drags the scrubber.
pub fn interactive_scrubber(
    ui: &mut Ui,
    width: f32,
    fraction: f32,
    active_color: Color32,
    track_color: Color32,
) -> Option<f32> {
    let frac = fraction.clamp(0.0, 1.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 36.0), Sense::click_and_drag());
    let track_h = 3.5;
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
        let thumb_r = if resp.dragged() { 7.5 } else { 5.5 };
        p.circle_filled(pos2(fill_x, cy), thumb_r, active_color);
    }
    sought
}

/// Truncates text cleanly to a single line with `…` so titles never wrap awkwardly or overflow.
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
    let full = painter.layout_no_wrap(text.to_string(), font.clone(), color);
    if full.size().x <= max_width {
        painter.galley(pos, full, color);
        return;
    }
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 1usize;
    let mut hi = chars.len();
    let mut best = 1usize;
    while lo <= hi {
        let mid = (lo + hi) / 2;
        let mut cand: String = chars[..mid].iter().collect();
        cand.push('…');
        let g = painter.layout_no_wrap(cand, font.clone(), color);
        if g.size().x <= max_width {
            best = mid;
            lo = mid + 1;
        } else if mid == 0 {
            break;
        } else {
            hi = mid - 1;
        }
    }
    let mut truncated: String = chars[..best].iter().collect();
    truncated.push('…');
    let g = painter.layout_no_wrap(truncated, font, color);
    painter.galley(pos, g, color);
}

/// Paints up to 2 lines of text inside `rect` (used for Spotify 2×4 shortcut tiles & card titles).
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
    let galley = painter.layout(text.to_string(), font, color, rect.width());
    let clipped = painter.with_clip_rect(rect);
    let y = rect.top() + ((rect.height() - galley.size().y).max(0.0) * 0.5).min(4.0);
    clipped.galley(pos2(rect.left(), y), galley, color);
}

/// Circular profile avatar button (Spotify top-left, YT Music top-right, VLC top-right).
pub fn avatar_button(
    ui: &mut Ui,
    diameter: f32,
    initial: &str,
    accent: Color32,
    connected_dot: bool,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(diameter, diameter), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.circle_filled(rect.center(), diameter * 0.5, accent);
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            initial,
            font_bold(diameter * 0.44),
            Color32::BLACK,
        );
        if connected_dot {
            let dot_c = pos2(rect.right() - 4.0, rect.bottom() - 4.0);
            p.circle_filled(dot_c, 5.0, Color32::from_rgb(0x12, 0x12, 0x12));
            p.circle_filled(dot_c, 3.5, Color32::from_rgb(0x1E, 0xD7, 0x60));
        }
    }
    resp
}

/// Subtle space helper so layout code stays readable on the strict 4 dp grid.
pub fn vspace(ui: &mut Ui, dp: f32) {
    ui.allocate_exact_size(Vec2::new(1.0, dp), Sense::hover());
}
