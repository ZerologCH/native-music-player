//! Three Structurally Authentic Mobile Looks (Spotify, YouTube Music, VLC)
//! + Minimalist 1-Click Welcome, Avatar Profile/Look Sheet, and Full-Screen Now Playing.
//!
//! Built strictly on a 4 dp grid using custom `egui::Painter` widgets — zero stock `egui`
//! boxes, zero 1px wireframe strokes, zero permanent look-switcher bars, zero dev forms.

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, Id, Order, Rect, ScrollArea, Sense, Stroke,
    StrokeKind, TextEdit, Ui,
};
use nmp_audio::{EQ_BAND_FREQUENCIES_HZ, EQ_MAX_GAIN_DB, EQ_MIN_GAIN_DB};
use nmp_core::{LayoutMode, ProviderId, RepeatMode, Track};
use nmp_ui::format_duration_ms;

use crate::theme::{
    blend_color, font_bold, font_medium, font_mono, font_mono_medium, font_regular, font_semibold,
    palette_for_look, LookPalette,
};
use crate::widgets::{
    avatar_button, circle_icon_button, filter_chip, interactive_scrubber, paint_cover_art,
    paint_icon, paint_liked_songs_art, paint_single_line_ellipsis, paint_two_line_text,
    paint_vertical_gradient_2, paint_vertical_gradient_3, pill_action_button, rounded_fab,
    small_pill_button, vspace, ChipStyle, Icon,
};
use crate::{MobileMusicApp, MobileNavTab, VlcSubTab};

/// Main top-level render dispatcher called every frame at up to 144 Hz.
pub fn render_mobile_shell(app: &mut MobileMusicApp, ctx: &egui::Context) {
    let p = palette_for_look(app.layout);
    let screen = ctx.screen_rect();
    let top_inset = app.top_inset_dp.clamp(24.0, 56.0);
    let bottom_inset = app.bottom_inset_dp.clamp(12.0, 44.0);

    // Full-screen Now Playing sheet takes over cleanly when expanded
    if app.now_playing_open {
        render_now_playing_sheet(app, ctx, p, screen, top_inset, bottom_inset);
        if app.eq_sheet_open {
            render_eq_bottom_sheet(app, ctx, p, screen, bottom_inset);
        }
        render_snackbar(app, ctx, screen, bottom_inset + 24.0);
        return;
    }

    // Hide embedded YouTube video surface whenever Now Playing Video mode is not active
    app.sync_yt_video_surface(false, Rect::NOTHING, ctx.pixels_per_point());

    // Ultra-clean Signed-Out Welcome when no provider & no local tracks are ready yet (unless user dismissed)
    if app.should_show_welcome() {
        render_welcome_screen(app, ctx, p, screen, top_inset, bottom_inset);
        if app.profile_sheet_open {
            render_profile_sheet(app, ctx, p, screen, bottom_inset);
        }
        render_snackbar(app, ctx, screen, bottom_inset + 24.0);
        return;
    }

    let has_mini = app.active_title.is_some();
    let nav_h = 56.0 + bottom_inset;
    let mini_h = match app.layout {
        LayoutMode::Library => if has_mini { 64.0 } else { 0.0 },
        LayoutMode::Discovery => if has_mini { 60.0 } else { 0.0 },
        LayoutMode::Classic => if has_mini { 58.0 } else { 0.0 },
    };
    let bottom_reserved = nav_h + mini_h;

    // 1. Central scrollable content area (full screen, art scrolls underneath translucent nav!)
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(p.bg))
        .show(ctx, |ui| {
            let content_rect = ui.max_rect();

            // YouTube Music signature top ambient wash mesh behind header & mood chips
            if app.layout == LayoutMode::Discovery {
                let dom = app.ambient_dominant_color();
                let top_col = blend_color(p.bg, dom, 0.36);
                let mid_col = blend_color(p.bg, dom, 0.14);
                let wash_rect = Rect::from_min_max(
                    content_rect.left_top(),
                    pos2(content_rect.right(), content_rect.top() + 280.0 + top_inset),
                );
                paint_vertical_gradient_3(ui.painter(), wash_rect, top_col, mid_col, 0.55, p.bg);
            }

            if let Some(pl_idx) = app.open_playlist_index {
                render_playlist_detail(app, ui, p, pl_idx, top_inset, bottom_reserved);
            } else {
                match app.layout {
                    LayoutMode::Library => {
                        render_spotify_look(app, ui, p, top_inset, bottom_reserved)
                    }
                    LayoutMode::Discovery => {
                        render_ytmusic_look(app, ui, p, top_inset, bottom_reserved)
                    }
                    LayoutMode::Classic => {
                        render_vlc_look(app, ui, p, top_inset, bottom_reserved)
                    }
                }
            }
        });

    // 2. VLC Signature Floating Orange Shuffle FAB (above mini-player, bottom-right)
    if app.layout == LayoutMode::Classic && app.open_playlist_index.is_none() && app.nav_tab == MobileNavTab::Home {
        let fab_size = 56.0;
        let fab_rect = Rect::from_min_size(
            pos2(
                screen.right() - 16.0 - fab_size,
                screen.bottom() - bottom_reserved - 16.0 - fab_size,
            ),
            vec2(fab_size, fab_size),
        );
        egui::Area::new(Id::new("vlc_shuffle_fab"))
            .order(Order::Middle)
            .fixed_pos(fab_rect.left_top())
            .show(ctx, |ui| {
                let local_rect = Rect::from_min_size(ui.min_rect().left_top(), vec2(fab_size, fab_size));
                if rounded_fab(ui, local_rect, 16, p.accent, Icon::Shuffle, p.on_accent).clicked() {
                    app.play_shuffle_all();
                }
            });
    }

    // 3. Bottom Chrome: Mini-Player + 3-Tab Navigation Bar
    render_bottom_chrome(app, ctx, p, screen, nav_h, mini_h, bottom_inset);

    // 4. Modals: Avatar Profile & Look Bottom Sheet + 10-Band EQ Sheet
    if app.profile_sheet_open {
        render_profile_sheet(app, ctx, p, screen, bottom_inset);
    }
    if app.eq_sheet_open {
        render_eq_bottom_sheet(app, ctx, p, screen, bottom_inset);
    }

    // 5. Ephemeral 4s Snackbar
    render_snackbar(app, ctx, screen, bottom_reserved + 12.0);
}

// ============================================================================
// 1. ULTRA-CLEAN SIGNED-OUT WELCOME ("Womit hörst du?")
// ============================================================================

fn render_welcome_screen(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    p: LookPalette,
    screen: Rect,
    top_inset: f32,
    bottom_inset: f32,
) {
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(Color32::from_rgb(0x0A, 0x0A, 0x0C)))
        .show(ctx, |ui| {
            let full = ui.max_rect();
            // Subtle calm emerald-to-obsidian ambient wash at top
            paint_vertical_gradient_3(
                ui.painter(),
                full,
                Color32::from_rgb(0x14, 0x26, 0x1E),
                Color32::from_rgb(0x0D, 0x0F, 0x12),
                0.42,
                Color32::from_rgb(0x08, 0x08, 0x0A),
            );

            let side = 24.0;
            let btn_w = (screen.width() - side * 2.0).max(200.0);

            ScrollArea::vertical()
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    vspace(ui, top_inset + 24.0);

                    // Top right subtle Look picker trigger even on Welcome
                    ui.horizontal(|ui| {
                        ui.allocate_exact_size(vec2(screen.width() - side - 36.0, 36.0), Sense::hover());
                        if avatar_button(ui, 32.0, "Z", p.accent, false).clicked() {
                            app.profile_sheet_open = true;
                        }
                    });

                    vspace(ui, (screen.height() * 0.12).clamp(32.0, 96.0));

                    ui.horizontal(|ui| {
                        ui.allocate_exact_size(vec2(side, 1.0), Sense::hover());
                        ui.vertical(|ui| {
                            // Brand mark circle
                            let (mark_rect, _) = ui.allocate_exact_size(vec2(52.0, 52.0), Sense::hover());
                            ui.painter().circle_filled(mark_rect.center(), 26.0, p.accent);
                            paint_icon(ui.painter(), mark_rect.center(), 24.0, Icon::Play, p.on_accent);

                            vspace(ui, 24.0);
                            ui.label(
                                egui::RichText::new("Womit hörst du?")
                                    .font(font_bold(32.0))
                                    .color(Color32::WHITE),
                            );
                            vspace(ui, 8.0);
                            ui.allocate_ui(vec2(btn_w, 44.0), |ui| {
                                ui.label(
                                    egui::RichText::new(
                                        "Ein Klick genügt — deine Playlists, Lieblingssongs und Empfehlungen laden direkt.",
                                    )
                                    .font(font_regular(15.0))
                                    .color(Color32::from_rgb(0xB3, 0xB3, 0xB3)),
                                );
                            });

                            vspace(ui, 32.0);

                            // 1-Click YouTube Music Sign-In (White pill — works out of the box!)
                            if pill_action_button(
                                ui,
                                btn_w,
                                52.0,
                                "Mit YouTube Music anmelden",
                                Color32::WHITE,
                                Color32::from_rgb(0x03, 0x03, 0x03),
                                None,
                            )
                            .clicked()
                            {
                                app.start_youtube_one_click_login();
                            }

                            vspace(ui, 12.0);

                            // 1-Click Spotify Sign-In (#1ED760 pill)
                            if pill_action_button(
                                ui,
                                btn_w,
                                52.0,
                                "Mit Spotify anmelden",
                                Color32::from_rgb(0x1E, 0xD7, 0x60),
                                Color32::BLACK,
                                None,
                            )
                            .clicked()
                            {
                                app.start_spotify_one_click_login();
                            }

                            vspace(ui, 12.0);

                            // 1-Click Local Music (Android MediaStore)
                            if pill_action_button(
                                ui,
                                btn_w,
                                50.0,
                                "Musik auf diesem Gerät",
                                Color32::from_rgba_unmultiplied(255, 255, 255, 14),
                                Color32::WHITE,
                                Some(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 42))),
                            )
                            .clicked()
                            {
                                app.dismiss_welcome = true;
                                app.request_and_scan_local();
                            }

                            vspace(ui, 24.0);

                            // Quiet text-only skip into live radio / look preview
                            let (skip_rect, skip_resp) =
                                ui.allocate_exact_size(vec2(btn_w, 40.0), Sense::click());
                            ui.painter().text(
                                skip_rect.center(),
                                Align2::CENTER_CENTER,
                                "Ohne Konto starten (Radio & Looks ansehen)",
                                font_medium(14.0),
                                Color32::from_rgb(0x9E, 0x9E, 0x9E),
                            );
                            if skip_resp.clicked() {
                                app.dismiss_welcome = true;
                            }
                        });
                    });

                    vspace(ui, bottom_inset + 24.0);
                });
        });
}

// ============================================================================
// 2. LOOK A — SPOTIFY ANDROID REFERENCE (#121212 Charcoal, 2x4 Grid, Carousels)
// ============================================================================

fn render_spotify_look(
    app: &mut MobileMusicApp,
    ui: &mut Ui,
    p: LookPalette,
    top_inset: f32,
    bottom_reserved: f32,
) {
    let w = ui.available_width();
    ScrollArea::vertical()
        .id_salt("spotify_main_scroll")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            vspace(ui, top_inset + 8.0);

            match app.nav_tab {
                MobileNavTab::Home => render_spotify_home(app, ui, p, w),
                MobileNavTab::Search => render_spotify_search(app, ui, p, w),
                MobileNavTab::Library => render_spotify_library(app, ui, p, w),
            }

            vspace(ui, bottom_reserved + 20.0);
        });
}

fn render_spotify_home(app: &mut MobileMusicApp, ui: &mut Ui, p: LookPalette, w: f32) {
    // Top Header: 32dp Avatar LEFT + horizontal pill chips (All, Music, Playlists, Local)
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(16.0, 44.0), Sense::hover());
        let initial = app.avatar_initial();
        let connected = app.has_any_cloud_account();
        if avatar_button(ui, 34.0, initial, p.accent, connected).clicked() {
            app.profile_sheet_open = true;
        }
        ui.allocate_exact_size(vec2(10.0, 1.0), Sense::hover());

        ScrollArea::horizontal()
            .id_salt("sp_filter_chips")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (idx, lbl) in ["Alle", "Musik", "Playlists", "Lokal", "Radio"].iter().enumerate() {
                        if filter_chip(ui, lbl, app.home_filter_idx == idx, ChipStyle::Spotify, p.accent)
                            .clicked()
                        {
                            app.home_filter_idx = idx;
                        }
                        ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                    }
                    ui.allocate_exact_size(vec2(12.0, 1.0), Sense::hover());
                });
            });
    });

    vspace(ui, 16.0);

    // Compact 1-click connect nudge ONLY when no cloud provider connected yet (ultra-clean pill, no box wall)
    if !app.has_any_cloud_account() && app.home_filter_idx == 0 {
        render_inline_connect_strip(app, ui, p, w);
        vspace(ui, 16.0);
    }

    // Signature Spotify 2x3 / 2x4 Compact Shortcut Grid (56dp tall, r=4dp, #282828, flush-left art)
    let shortcuts = app.build_spotify_shortcuts();
    if !shortcuts.is_empty() && app.home_filter_idx != 4 {
        let gap = 8.0;
        let tile_w = ((w - 32.0 - gap) * 0.5).max(120.0);
        let tile_h = 56.0;

        for pair in shortcuts.chunks(2) {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(16.0, tile_h), Sense::hover());
                for (col_idx, item) in pair.iter().enumerate() {
                    let (rect, resp) = ui.allocate_exact_size(vec2(tile_w, tile_h), Sense::click());
                    if ui.is_rect_visible(rect) {
                        let painter = ui.painter();
                        let fill = if resp.is_pointer_button_down_on() { p.surface_3 } else { p.surface_2 };
                        painter.rect_filled(rect, CornerRadius::same(4), fill);

                        let art_rect = Rect::from_min_size(rect.left_top(), vec2(tile_h, tile_h));
                        if item.is_liked_tile {
                            paint_liked_songs_art(painter, art_rect, 4);
                        } else {
                            let art = app.artwork.get_or_fetch(item.cover_url.as_deref(), app.rt.as_ref());
                            paint_cover_art(painter, art_rect, 4, art.as_ref(), &item.title);
                        }

                        let text_rect = Rect::from_min_max(
                            pos2(art_rect.right() + 8.0, rect.top() + 6.0),
                            pos2(rect.right() - 8.0, rect.bottom() - 6.0),
                        );
                        paint_two_line_text(painter, text_rect, &item.title, font_bold(12.5), p.text_primary);
                    }
                    if resp.clicked() {
                        app.activate_shortcut(item);
                    }
                    if col_idx == 0 {
                        ui.allocate_exact_size(vec2(gap, tile_h), Sense::hover());
                    }
                }
            });
            vspace(ui, gap);
        }
        vspace(ui, 16.0);
    }

    // Horizontal Carousels ("Deine Playlists", "Weiterhören", "Live Radio") — borderless 148dp covers on #121212
    let playlists = app.all_playlists_cloned();
    if !playlists.is_empty() && app.home_filter_idx != 3 && app.home_filter_idx != 4 {
        render_section_heading(ui, p, "Deine Playlists", None);
        vspace(ui, 10.0);
        ScrollArea::horizontal()
            .id_salt("sp_playlists_carousel")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
                    for (idx, pl) in playlists.iter().enumerate() {
                        let card_w = 148.0;
                        let card_h = 198.0;
                        let (rect, resp) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::click());
                        if ui.is_rect_visible(rect) {
                            let art_rect = Rect::from_min_size(rect.left_top(), vec2(card_w, card_w));
                            let pl_cover = app.playlist_cover_url(&pl.id.opaque_id);
let art = app.artwork.get_or_fetch(pl_cover.as_deref(), app.rt.as_ref());
                            paint_cover_art(ui.painter(), art_rect, 4, art.as_ref(), &pl.name);

                            paint_single_line_ellipsis(
                                ui.painter(),
                                pos2(rect.left(), art_rect.bottom() + 8.0),
                                card_w,
                                &pl.name,
                                font_semibold(13.5),
                                p.text_primary,
                            );
                            let sub = pl
                                .description
                                .as_deref()
                                .filter(|s| !s.is_empty())
                                .map(|s| s.to_string())
                                .unwrap_or_else(|| {
                                    if pl.track_count > 0 {
                                        format!("Playlist · {} Titel", pl.track_count)
                                    } else {
                                        "Playlist".to_string()
                                    }
                                });
                            paint_single_line_ellipsis(
                                ui.painter(),
                                pos2(rect.left(), art_rect.bottom() + 27.0),
                                card_w,
                                &sub,
                                font_regular(12.0),
                                p.text_secondary,
                            );
                        }
                        if resp.clicked() {
                            app.open_playlist_by_index(idx);
                        }
                        ui.allocate_exact_size(vec2(12.0, 1.0), Sense::hover());
                    }
                    ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                });
            });
        vspace(ui, 22.0);
    }

    // Track Carousel ("Zuletzt & Empfohlen" or Local tracks)
    let tracks = app.filtered_home_tracks();
    if !tracks.is_empty() && app.home_filter_idx != 4 {
        let heading = match app.home_filter_idx {
            3 => "Auf diesem Gerät",
            _ => "Weiterhören",
        };
        render_section_heading(ui, p, heading, None);
        vspace(ui, 10.0);
        ScrollArea::horizontal()
            .id_salt("sp_tracks_carousel")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
                    for track in tracks.iter().take(18) {
                        let card_w = 148.0;
                        let card_h = 198.0;
                        let (rect, resp) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::click());
                        if ui.is_rect_visible(rect) {
                            let art_rect = Rect::from_min_size(rect.left_top(), vec2(card_w, card_w));
                            let track_cover = crate::track_artwork_url(track);
let art = app.artwork.get_or_fetch(track_cover.as_deref(), app.rt.as_ref());
                            paint_cover_art(ui.painter(), art_rect, 4, art.as_ref(), &track.title);

                            let is_active = app.is_track_active(track);
                            paint_single_line_ellipsis(
                                ui.painter(),
                                pos2(rect.left(), art_rect.bottom() + 8.0),
                                card_w,
                                &track.title,
                                font_semibold(13.5),
                                if is_active { p.accent } else { p.text_primary },
                            );
                            paint_single_line_ellipsis(
                                ui.painter(),
                                pos2(rect.left(), art_rect.bottom() + 27.0),
                                card_w,
                                &track.artist,
                                font_regular(12.0),
                                p.text_secondary,
                            );
                        }
                        if resp.clicked() {
                            app.play_any_track(track.clone(), tracks.clone());
                        }
                        ui.allocate_exact_size(vec2(12.0, 1.0), Sense::hover());
                    }
                    ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                });
            });
        vspace(ui, 22.0);
    }

    // Live Radio Carousel (always available, zero login required)
    if app.home_filter_idx == 0 || app.home_filter_idx == 4 {
        render_section_heading(ui, p, "Live Radio", None);
        vspace(ui, 10.0);
        let stations = app.stations.clone();
        ScrollArea::horizontal()
            .id_salt("sp_radio_carousel")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
                    for st in &stations {
                        let card_w = 136.0;
                        let card_h = 184.0;
                        let (rect, resp) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::click());
                        if ui.is_rect_visible(rect) {
                            let art_rect = Rect::from_min_size(rect.left_top(), vec2(card_w, card_w));
                            paint_cover_art(ui.painter(), art_rect, 6, None, &st.name);
                            paint_icon(
                                ui.painter(),
                                art_rect.center(),
                                34.0,
                                Icon::Radio,
                                Color32::from_rgba_unmultiplied(255, 255, 255, 210),
                            );
                            paint_single_line_ellipsis(
                                ui.painter(),
                                pos2(rect.left(), art_rect.bottom() + 8.0),
                                card_w,
                                &st.name,
                                font_semibold(13.0),
                                p.text_primary,
                            );
                            paint_single_line_ellipsis(
                                ui.painter(),
                                pos2(rect.left(), art_rect.bottom() + 26.0),
                                card_w,
                                &st.genre,
                                font_regular(11.5),
                                p.text_secondary,
                            );
                        }
                        if resp.clicked() {
                            app.play_radio_station(st.clone());
                        }
                        ui.allocate_exact_size(vec2(12.0, 1.0), Sense::hover());
                    }
                    ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                });
            });
    }
}

fn render_spotify_search(app: &mut MobileMusicApp, ui: &mut Ui, p: LookPalette, w: f32) {
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
        ui.label(egui::RichText::new("Suche").font(font_bold(24.0)).color(p.text_primary));
    });
    vspace(ui, 14.0);

    // Classic Spotify High-Contrast White Search Box (#FFFFFF fill, #121212 icon & text)
    let bar_w = (w - 32.0).max(160.0);
    let mut trigger_search = false;
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(16.0, 46.0), Sense::hover());
        let (bar_rect, _) = ui.allocate_exact_size(vec2(bar_w, 46.0), Sense::hover());
        ui.painter().rect_filled(bar_rect, CornerRadius::same(6), Color32::WHITE);
        paint_icon(
            ui.painter(),
            pos2(bar_rect.left() + 22.0, bar_rect.center().y),
            18.0,
            Icon::Search,
            Color32::from_rgb(0x12, 0x12, 0x12),
        );

        let edit_rect = Rect::from_min_max(
            pos2(bar_rect.left() + 42.0, bar_rect.top() + 8.0),
            pos2(bar_rect.right() - 42.0, bar_rect.bottom() - 8.0),
        );
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(edit_rect), |ui| {
            let resp = ui.add(
                TextEdit::singleline(&mut app.search_query)
                    .frame(false)
                    .font(font_medium(15.0))
                    .text_color(Color32::from_rgb(0x12, 0x12, 0x12))
                    .hint_text(
                        egui::RichText::new("Was möchtest du hören?")
                            .font(font_medium(15.0))
                            .color(Color32::from_rgb(0x55, 0x55, 0x55)),
                    )
                    .desired_width(edit_rect.width()),
            );
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                trigger_search = true;
            }
        });

        if !app.search_query.is_empty() {
            let clear_rect = Rect::from_center_size(pos2(bar_rect.right() - 22.0, bar_rect.center().y), vec2(32.0, 32.0));
            let cresp = ui.interact(clear_rect, Id::new("sp_search_clear"), Sense::click());
            paint_icon(ui.painter(), clear_rect.center(), 14.0, Icon::Close, Color32::from_rgb(0x33, 0x33, 0x33));
            if cresp.clicked() {
                app.search_query.clear();
                app.search_results.clear();
            }
        }
    });

    if !app.search_query.trim().is_empty() {
        vspace(ui, 10.0);
        ui.horizontal(|ui| {
            ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
            if small_pill_button(ui, "Online suchen", p.accent, p.on_accent, None).clicked() {
                trigger_search = true;
            }
        });
    }
    if trigger_search {
        app.run_unified_search();
    }

    vspace(ui, 16.0);
    render_search_results_or_browse(app, ui, p, w);
}

fn render_spotify_library(app: &mut MobileMusicApp, ui: &mut Ui, p: LookPalette, w: f32) {
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(16.0, 44.0), Sense::hover());
        if avatar_button(ui, 32.0, app.avatar_initial(), p.accent, app.has_any_cloud_account()).clicked() {
            app.profile_sheet_open = true;
        }
        ui.allocate_exact_size(vec2(12.0, 1.0), Sense::hover());
        ui.label(egui::RichText::new("Bibliothek").font(font_bold(22.0)).color(p.text_primary));
    });
    vspace(ui, 12.0);
    render_unified_library_rows(app, ui, p, w);
}

// ============================================================================
// 3. LOOK B — YOUTUBE MUSIC ANDROID REFERENCE (#030303 OLED, Ambient Wash,
//             Glass Mood Chips, 3x3 Speed Dial, 4-Row Paginated Quick Picks)
// ============================================================================

fn render_ytmusic_look(
    app: &mut MobileMusicApp,
    ui: &mut Ui,
    p: LookPalette,
    top_inset: f32,
    bottom_reserved: f32,
) {
    let w = ui.available_width();
    ScrollArea::vertical()
        .id_salt("ytm_main_scroll")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            vspace(ui, top_inset + 8.0);

            match app.nav_tab {
                MobileNavTab::Home => render_ytm_home(app, ui, p, w),
                MobileNavTab::Search => render_ytm_search(app, ui, p, w),
                MobileNavTab::Library => render_ytm_library(app, ui, p, w),
            }

            vspace(ui, bottom_reserved + 20.0);
        });
}

fn render_ytm_home(app: &mut MobileMusicApp, ui: &mut Ui, p: LookPalette, w: f32) {
    // Header: YT Music Emblem LEFT; Search icon + 30dp Avatar RIGHT
    let (hdr_rect, _) = ui.allocate_exact_size(vec2(w, 48.0), Sense::hover());
    {
        let painter = ui.painter();
        let circle_c = pos2(hdr_rect.left() + 29.0, hdr_rect.center().y);
        painter.circle_filled(circle_c, 13.0, Color32::from_rgb(0xFF, 0x00, 0x33));
        painter.circle_stroke(circle_c, 9.0, Stroke::new(1.2_f32, Color32::WHITE));
        paint_icon(painter, pos2(circle_c.x + 1.0, circle_c.y), 9.0, Icon::Play, Color32::WHITE);
        painter.text(
            pos2(circle_c.x + 20.0, hdr_rect.center().y),
            Align2::LEFT_CENTER,
            "Music",
            font_bold(20.0),
            Color32::WHITE,
        );
    }
    let search_hit = Rect::from_center_size(pos2(hdr_rect.right() - 72.0, hdr_rect.center().y), vec2(40.0, 40.0));
    paint_icon(ui.painter(), search_hit.center(), 20.0, Icon::Search, Color32::WHITE);
    if ui.interact(search_hit, Id::new("ytm_hdr_search"), Sense::click()).clicked() {
        app.nav_tab = MobileNavTab::Search;
    }
    let avatar_rect = Rect::from_center_size(pos2(hdr_rect.right() - 30.0, hdr_rect.center().y), vec2(30.0, 30.0));
    ui.painter().circle_filled(avatar_rect.center(), 15.0, Color32::from_rgb(0x7E, 0x57, 0xC2));
    ui.painter().text(
        avatar_rect.center(),
        Align2::CENTER_CENTER,
        app.avatar_initial(),
        font_bold(13.0),
        Color32::WHITE,
    );
    if ui.interact(avatar_rect.expand(6.0), Id::new("ytm_hdr_avatar"), Sense::click()).clicked() {
        app.profile_sheet_open = true;
    }

    vspace(ui, 10.0);

    // Glassmorphic Mood/Activity Chips (r=8dp, white 10% fill + 1dp subtle outline)
    let mood_labels: Vec<String> = if !app.ytm_home.mood_chips.is_empty() {
        let mut v = vec!["Alle".to_string()];
        for (lbl, _) in app.ytm_home.mood_chips.iter().take(6) {
            v.push(lbl.clone());
        }
        v
    } else {
        vec![
            "Alle".to_string(),
            "Energie".to_string(),
            "Fokus".to_string(),
            "Entspannen".to_string(),
            "Playlists".to_string(),
            "Lokal".to_string(),
        ]
    };

    ScrollArea::horizontal()
        .id_salt("ytm_mood_chips")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
                for (idx, lbl) in mood_labels.iter().enumerate() {
                    if filter_chip(ui, lbl, app.ytm_mood_idx == idx, ChipStyle::YtGlass, Color32::WHITE)
                        .clicked()
                    {
                        app.ytm_mood_idx = idx;
                        if idx > 0 {
                            if let Some((_, Some(params))) = app.ytm_home.mood_chips.get(idx - 1) {
                                let p_owned = params.clone();
                                app.fetch_ytm_home_with_params(Some(p_owned));
                            }
                        } else if app.ytm_session.is_some() {
                            app.fetch_ytm_home_with_params(None);
                        }
                    }
                    ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                }
                ui.allocate_exact_size(vec2(12.0, 1.0), Sense::hover());
            });
        });

    vspace(ui, 18.0);

    if !app.has_any_cloud_account() {
        render_inline_connect_strip(app, ui, p, w);
        vspace(ui, 18.0);
    }

    // Signature YT Music 3x3 Speed Dial Grid (square cover + dark bottom gradient + overlaid title)
    let speed_dial = app.build_ytm_speed_dial();
    if !speed_dial.is_empty() {
        render_section_heading(ui, p, "Schnellauswahl", Some("KURZWAHL"));
        vspace(ui, 10.0);

        let gap = 8.0;
        let tile = ((w - 32.0 - gap * 2.0) / 3.0).max(86.0);
        for row in speed_dial.chunks(3).take(3) {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(16.0, tile), Sense::hover());
                for (ci, track) in row.iter().enumerate() {
                    let (rect, resp) = ui.allocate_exact_size(vec2(tile, tile), Sense::click());
                    if ui.is_rect_visible(rect) {
                        let track_cover = crate::track_artwork_url(track);
let art = app.artwork.get_or_fetch(track_cover.as_deref(), app.rt.as_ref());
                        paint_cover_art(ui.painter(), rect, 6, art.as_ref(), &track.title);
                        // Bottom scrim for legible overlaid title
                        let scrim = Rect::from_min_max(
                            pos2(rect.left(), rect.bottom() - tile * 0.48),
                            rect.right_bottom(),
                        );
                        paint_vertical_gradient_2(
                            ui.painter(),
                            scrim,
                            Color32::TRANSPARENT,
                            Color32::from_rgba_unmultiplied(0, 0, 0, 210),
                        );
                        paint_single_line_ellipsis(
                            ui.painter(),
                            pos2(rect.left() + 6.0, rect.bottom() - 20.0),
                            tile - 12.0,
                            &track.title,
                            font_semibold(11.5),
                            Color32::WHITE,
                        );
                    }
                    if resp.clicked() {
                        app.play_any_track(track.clone(), speed_dial.clone());
                    }
                    if ci < 2 {
                        ui.allocate_exact_size(vec2(gap, tile), Sense::hover());
                    }
                }
            });
            vspace(ui, gap);
        }
        vspace(ui, 18.0);
    }

    // Signature YT Music "Quick Picks" — 4-Row Horizontally-Paged Song Shelf (next column peeks!)
    let quick_picks = app.build_ytm_quick_picks();
    if !quick_picks.is_empty() {
        ui.horizontal(|ui| {
            ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
            ui.vertical(|ui| {
                ui.label(
                    egui::RichText::new("RADIO VON EINEM SONG STARTEN")
                        .font(font_medium(10.5))
                        .color(p.text_secondary),
                );
                ui.label(
                    egui::RichText::new("Quick Picks")
                        .font(font_bold(22.0))
                        .color(p.text_primary),
                );
            });
            let remaining = (w - 220.0).max(12.0);
            ui.allocate_exact_size(vec2(remaining, 1.0), Sense::hover());
            if small_pill_button(
                ui,
                "Alle",
                Color32::TRANSPARENT,
                Color32::WHITE,
                Some(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 55))),
            )
            .clicked()
            {
                if let Some(first) = quick_picks.first().cloned() {
                    app.play_any_track(first, quick_picks.clone());
                }
            }
        });
        vspace(ui, 10.0);

        let col_w = (w * 0.84).clamp(260.0, 360.0);
        ScrollArea::horizontal()
            .id_salt("ytm_quick_picks_shelf")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
                    for col_tracks in quick_picks.chunks(4) {
                        ui.allocate_ui(vec2(col_w, 4.0 * 60.0), |ui| {
                            ui.vertical(|ui| {
                                for track in col_tracks {
                                    render_compact_track_row(
                                        app,
                                        ui,
                                        p,
                                        col_w,
                                        58.0,
                                        48.0,
                                        track,
                                        &quick_picks,
                                        false,
                                    );
                                }
                            });
                        });
                        ui.allocate_exact_size(vec2(12.0, 1.0), Sense::hover());
                    }
                    ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                });
            });
        vspace(ui, 22.0);
    }

    // Dynamic YouTube Music Shelves ("Nochmal anhören", "Für dich gemixt", Playlists)
    let playlists = app.all_playlists_cloned();
    if !playlists.is_empty() {
        render_section_heading(ui, p, "Deine Playlists", Some("MEDIATHEK"));
        vspace(ui, 10.0);
        ScrollArea::horizontal()
            .id_salt("ytm_playlists_shelf")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
                    for (idx, pl) in playlists.iter().enumerate() {
                        let card_w = 152.0;
                        let card_h = 200.0;
                        let (rect, resp) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::click());
                        if ui.is_rect_visible(rect) {
                            let art_rect = Rect::from_min_size(rect.left_top(), vec2(card_w, card_w));
                            let pl_cover = app.playlist_cover_url(&pl.id.opaque_id);
let art = app.artwork.get_or_fetch(pl_cover.as_deref(), app.rt.as_ref());
                            paint_cover_art(ui.painter(), art_rect, 8, art.as_ref(), &pl.name);
                            paint_single_line_ellipsis(
                                ui.painter(),
                                pos2(rect.left(), art_rect.bottom() + 8.0),
                                card_w,
                                &pl.name,
                                font_semibold(13.5),
                                p.text_primary,
                            );
                            paint_single_line_ellipsis(
                                ui.painter(),
                                pos2(rect.left(), art_rect.bottom() + 27.0),
                                card_w,
                                pl.description.as_deref().unwrap_or("Playlist"),
                                font_regular(12.0),
                                p.text_secondary,
                            );
                        }
                        if resp.clicked() {
                            app.open_playlist_by_index(idx);
                        }
                        ui.allocate_exact_size(vec2(12.0, 1.0), Sense::hover());
                    }
                    ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                });
            });
    }
}

fn render_ytm_search(app: &mut MobileMusicApp, ui: &mut Ui, p: LookPalette, w: f32) {
    let bar_w = (w - 32.0).max(160.0);
    let mut trigger_search = false;
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(16.0, 44.0), Sense::hover());
        let (bar_rect, _) = ui.allocate_exact_size(vec2(bar_w, 44.0), Sense::hover());
        ui.painter().rect_filled(bar_rect, CornerRadius::same(22), p.surface_2);
        paint_icon(
            ui.painter(),
            pos2(bar_rect.left() + 22.0, bar_rect.center().y),
            17.0,
            Icon::Search,
            p.text_secondary,
        );
        let edit_rect = Rect::from_min_max(
            pos2(bar_rect.left() + 42.0, bar_rect.top() + 7.0),
            pos2(bar_rect.right() - 40.0, bar_rect.bottom() - 7.0),
        );
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(edit_rect), |ui| {
            let resp = ui.add(
                TextEdit::singleline(&mut app.search_query)
                    .frame(false)
                    .font(font_medium(15.0))
                    .text_color(Color32::WHITE)
                    .hint_text(
                        egui::RichText::new("Songs, Alben, Künstler suchen")
                            .font(font_medium(15.0))
                            .color(p.text_secondary),
                    )
                    .desired_width(edit_rect.width()),
            );
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                trigger_search = true;
            }
        });
        if !app.search_query.is_empty() {
            let clear_rect = Rect::from_center_size(pos2(bar_rect.right() - 20.0, bar_rect.center().y), vec2(32.0, 32.0));
            paint_icon(ui.painter(), clear_rect.center(), 14.0, Icon::Close, p.text_secondary);
            if ui.interact(clear_rect, Id::new("ytm_search_clear"), Sense::click()).clicked() {
                app.search_query.clear();
                app.search_results.clear();
            }
        }
    });

    if !app.search_query.trim().is_empty() {
        vspace(ui, 10.0);
        ui.horizontal(|ui| {
            ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
            if small_pill_button(ui, "Suchen", Color32::WHITE, Color32::from_rgb(0x03, 0x03, 0x03), None)
                .clicked()
            {
                trigger_search = true;
            }
        });
    }
    if trigger_search {
        app.run_unified_search();
    }

    vspace(ui, 16.0);
    render_search_results_or_browse(app, ui, p, w);
}

fn render_ytm_library(app: &mut MobileMusicApp, ui: &mut Ui, p: LookPalette, w: f32) {
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(16.0, 44.0), Sense::hover());
        ui.label(egui::RichText::new("Mediathek").font(font_bold(22.0)).color(p.text_primary));
        let rem = (w - 170.0).max(12.0);
        ui.allocate_exact_size(vec2(rem, 1.0), Sense::hover());
        if avatar_button(ui, 30.0, app.avatar_initial(), Color32::from_rgb(0x7E, 0x57, 0xC2), app.has_any_cloud_account()).clicked() {
            app.profile_sheet_open = true;
        }
    });
    vspace(ui, 12.0);
    render_unified_library_rows(app, ui, p, w);
}

// ============================================================================
// 4. LOOK C — VLC ANDROID REFERENCE (#121212, #1E1E1E Toolbar, #FF8800 Tabs,
//             Dense 58dp Rows + JetBrains Mono Duration & Codec Badges)
// ============================================================================

fn render_vlc_look(
    app: &mut MobileMusicApp,
    ui: &mut Ui,
    p: LookPalette,
    top_inset: f32,
    bottom_reserved: f32,
) {
    let w = ui.available_width();

    // Solid #1E1E1E VLC Top App Bar (extends behind status bar)
    let (hdr_rect, _) = ui.allocate_exact_size(vec2(w, top_inset + 52.0), Sense::hover());
    ui.painter().rect_filled(hdr_rect, CornerRadius::ZERO, p.surface_1);
    let bar_cy = hdr_rect.bottom() - 26.0;
    paint_icon(ui.painter(), pos2(28.0, bar_cy), 22.0, Icon::VlcCone, p.accent);
    ui.painter().text(
        pos2(48.0, bar_cy),
        Align2::LEFT_CENTER,
        "Audio",
        font_bold(20.0),
        p.text_primary,
    );

    let search_hit = Rect::from_center_size(pos2(w - 68.0, bar_cy), vec2(40.0, 40.0));
    paint_icon(ui.painter(), search_hit.center(), 19.0, Icon::Search, p.text_primary);
    if ui.interact(search_hit, Id::new("vlc_hdr_search"), Sense::click()).clicked() {
        app.nav_tab = MobileNavTab::Search;
    }
    let avatar_hit = Rect::from_center_size(pos2(w - 28.0, bar_cy), vec2(30.0, 30.0));
    ui.painter().circle_filled(avatar_hit.center(), 14.0, p.accent);
    ui.painter().text(avatar_hit.center(), Align2::CENTER_CENTER, app.avatar_initial(), font_bold(12.5), p.on_accent);
    if ui.interact(avatar_hit.expand(6.0), Id::new("vlc_hdr_avatar"), Sense::click()).clicked() {
        app.profile_sheet_open = true;
    }

    // VLC Sub-Tab Strip with crisp 2.5dp #FF8800 bottom underline
    if app.nav_tab != MobileNavTab::Search {
        let (tab_rect, _) = ui.allocate_exact_size(vec2(w, 42.0), Sense::hover());
        ui.painter().rect_filled(tab_rect, CornerRadius::ZERO, p.surface_1);
        let tabs = [
            (VlcSubTab::Tracks, "TITEL"),
            (VlcSubTab::Playlists, "PLAYLISTS"),
            (VlcSubTab::Radio, "RADIO"),
            (VlcSubTab::Local, "LOKAL"),
        ];
        let seg_w = w / tabs.len() as f32;
        for (i, (sub, label)) in tabs.iter().enumerate() {
            let r = Rect::from_min_size(pos2(tab_rect.left() + seg_w * i as f32, tab_rect.top()), vec2(seg_w, 42.0));
            let active = app.vlc_sub_tab == *sub;
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                *label,
                if active { font_bold(12.5) } else { font_medium(12.5) },
                if active { p.accent } else { p.text_secondary },
            );
            if active {
                let ind = Rect::from_min_max(pos2(r.left() + 8.0, r.bottom() - 2.5), pos2(r.right() - 8.0, r.bottom()));
                ui.painter().rect_filled(ind, CornerRadius::ZERO, p.accent);
            }
            if ui.interact(r, Id::new(("vlc_sub", i)), Sense::click()).clicked() {
                app.vlc_sub_tab = *sub;
                app.nav_tab = MobileNavTab::Home;
            }
        }
    }

    ScrollArea::vertical()
        .id_salt("vlc_main_scroll")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            if app.nav_tab == MobileNavTab::Search {
                vspace(ui, 12.0);
                render_ytm_search(app, ui, p, w);
            } else {
                match app.vlc_sub_tab {
                    VlcSubTab::Tracks => {
                        let tracks = app.all_tracks_cloned();
                        if tracks.is_empty() {
                            vspace(ui, 24.0);
                            render_inline_connect_strip(app, ui, p, w);
                        } else {
                            for track in &tracks {
                                render_compact_track_row(app, ui, p, w, 58.0, 42.0, track, &tracks, true);
                            }
                        }
                    }
                    VlcSubTab::Playlists => {
                        vspace(ui, 8.0);
                        render_unified_library_rows(app, ui, p, w);
                    }
                    VlcSubTab::Radio => {
                        let stations = app.stations.clone();
                        for st in &stations {
                            let (rect, resp) = ui.allocate_exact_size(vec2(w, 58.0), Sense::click());
                            if ui.is_rect_visible(rect) {
                                let art_r = Rect::from_min_size(pos2(rect.left() + 16.0, rect.top() + 8.0), vec2(42.0, 42.0));
                                paint_cover_art(ui.painter(), art_r, 3, None, &st.name);
                                paint_icon(ui.painter(), art_r.center(), 18.0, Icon::Radio, Color32::WHITE);
                                paint_single_line_ellipsis(
                                    ui.painter(),
                                    pos2(art_r.right() + 12.0, rect.top() + 11.0),
                                    w - 150.0,
                                    &st.name,
                                    font_medium(14.5),
                                    p.text_primary,
                                );
                                paint_single_line_ellipsis(
                                    ui.painter(),
                                    pos2(art_r.right() + 12.0, rect.top() + 31.0),
                                    w - 150.0,
                                    &st.genre,
                                    font_regular(12.0),
                                    p.text_secondary,
                                );
                                ui.painter().text(
                                    pos2(rect.right() - 16.0, rect.center().y),
                                    Align2::RIGHT_CENTER,
                                    &st.bitrate,
                                    font_mono(11.0),
                                    p.accent,
                                );
                            }
                            if resp.clicked() {
                                app.play_radio_station(st.clone());
                            }
                        }
                    }
                    VlcSubTab::Local => {
                        let tracks = app.local_tracks.clone();
                        if tracks.is_empty() {
                            vspace(ui, 24.0);
                            ui.horizontal(|ui| {
                                ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
                                if pill_action_button(
                                    ui,
                                    (w - 32.0).max(160.0),
                                    48.0,
                                    "Gerätemusik scannen",
                                    p.accent,
                                    p.on_accent,
                                    None,
                                )
                                .clicked()
                                {
                                    app.request_and_scan_local();
                                }
                            });
                        } else {
                            for track in &tracks {
                                render_compact_track_row(app, ui, p, w, 58.0, 42.0, track, &tracks, true);
                            }
                        }
                    }
                }
            }
            vspace(ui, bottom_reserved + 84.0);
        });
}

// ============================================================================
// 5. SHARED COMPONENTS: Playlist Detail, Track Rows, Search Results, Connect Strip
// ============================================================================

fn render_playlist_detail(
    app: &mut MobileMusicApp,
    ui: &mut Ui,
    p: LookPalette,
    pl_idx: usize,
    top_inset: f32,
    bottom_reserved: f32,
) {
    let Some(pl) = app.all_playlists_cloned().get(pl_idx).cloned() else {
        app.open_playlist_index = None;
        return;
    };
    let w = ui.available_width();
    let tracks = app.active_playlist_tracks.clone();

    ScrollArea::vertical()
        .id_salt("playlist_detail_scroll")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            // Dominant-color vertical hero gradient
            let hero_h = top_inset + 300.0;
            let hero_rect = Rect::from_min_size(ui.cursor().left_top(), vec2(w, hero_h));
            let pl_cover = app.playlist_cover_url(&pl.id.opaque_id);
            let dom = app
                .artwork
                .dominant_for(pl_cover.as_deref())
                .unwrap_or_else(|| crate::theme::fallback_art_colors(&pl.name).0);
            paint_vertical_gradient_3(
                ui.painter(),
                hero_rect,
                blend_color(p.bg, dom, 0.52),
                blend_color(p.bg, dom, 0.22),
                0.60,
                p.bg,
            );

            vspace(ui, top_inset + 8.0);

            // Back arrow
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(8.0, 44.0), Sense::hover());
                if circle_icon_button(ui, 44.0, Color32::TRANSPARENT, Icon::ChevronLeft, 22.0, Color32::WHITE).clicked() {
                    app.open_playlist_index = None;
                }
            });

            // Centered 200x200 cover art
            let art_size = 200.0;
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(((w - art_size) * 0.5).max(16.0), art_size), Sense::hover());
                let (art_rect, _) = ui.allocate_exact_size(vec2(art_size, art_size), Sense::hover());
                let pl_cover = app.playlist_cover_url(&pl.id.opaque_id);
let art = app.artwork.get_or_fetch(pl_cover.as_deref(), app.rt.as_ref());
                paint_cover_art(ui.painter(), art_rect, 6, art.as_ref(), &pl.name);
            });

            vspace(ui, 18.0);

            // Left title + count; Right 52dp Play FAB
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(16.0, 56.0), Sense::hover());
                let text_w = (w - 104.0).max(140.0);
                ui.allocate_ui(vec2(text_w, 56.0), |ui| {
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(&pl.name).font(font_bold(22.0)).color(p.text_primary));
                        vspace(ui, 4.0);
                        let sub = if !tracks.is_empty() {
                            format!("{} Titel", tracks.len())
                        } else if app.loading_busy {
                            "Wird geladen…".to_string()
                        } else {
                            pl.description.clone().unwrap_or_else(|| "Playlist".to_string())
                        };
                        ui.label(egui::RichText::new(sub).font(font_regular(13.0)).color(p.text_secondary));
                    });
                });
                let fab_fill = match app.layout {
                    LayoutMode::Discovery => Color32::WHITE,
                    _ => p.accent,
                };
                let fab_ink = match app.layout {
                    LayoutMode::Discovery => Color32::BLACK,
                    _ => p.on_accent,
                };
                if circle_icon_button(ui, 52.0, fab_fill, Icon::Play, 22.0, fab_ink).clicked() {
                    if let Some(first) = tracks.first().cloned() {
                        app.play_any_track(first, tracks.clone());
                    }
                }
            });

            vspace(ui, 12.0);

            if tracks.is_empty() {
                ui.horizontal(|ui| {
                    ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
                    let msg = if app.loading_busy {
                        "Titel werden synchronisiert…"
                    } else {
                        "Keine Titel gefunden."
                    };
                    ui.label(egui::RichText::new(msg).font(font_regular(14.0)).color(p.text_secondary));
                });
            } else {
                for track in &tracks {
                    render_compact_track_row(
                        app,
                        ui,
                        p,
                        w,
                        60.0,
                        48.0,
                        track,
                        &tracks,
                        app.layout == LayoutMode::Classic,
                    );
                }
            }

            vspace(ui, bottom_reserved + 24.0);
        });
}

#[allow(clippy::too_many_arguments)]
fn render_compact_track_row(
    app: &mut MobileMusicApp,
    ui: &mut Ui,
    p: LookPalette,
    w: f32,
    row_h: f32,
    art_size: f32,
    track: &Track,
    queue_context: &[Track],
    show_mono_meta: bool,
) {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, row_h), Sense::click());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if resp.is_pointer_button_down_on() {
            painter.rect_filled(rect, CornerRadius::ZERO, p.surface_1);
        }

        let left_pad = if w < 360.0 { 0.0 } else { 16.0 };
        let art_y = rect.top() + (row_h - art_size) * 0.5;
        let art_rect = Rect::from_min_size(pos2(rect.left() + left_pad, art_y), vec2(art_size, art_size));
        let track_cover = crate::track_artwork_url(track);
let art = app.artwork.get_or_fetch(track_cover.as_deref(), app.rt.as_ref());
        let r = if show_mono_meta { 3 } else { 4 };
        paint_cover_art(painter, art_rect, r, art.as_ref(), &track.title);

        let is_active = app.is_track_active(track);
        let title_col = if is_active {
            if app.layout == LayoutMode::Discovery {
                Color32::WHITE
            } else {
                p.accent
            }
        } else {
            p.text_primary
        };

        let right_reserve = if show_mono_meta { 96.0 } else { 36.0 };
        let text_x = art_rect.right() + 12.0;
        let text_w = (rect.right() - text_x - right_reserve).max(80.0);

        paint_single_line_ellipsis(
            painter,
            pos2(text_x, rect.top() + row_h * 0.19),
            text_w,
            &track.title,
            if is_active { font_semibold(14.5) } else { font_medium(14.5) },
            title_col,
        );
        paint_single_line_ellipsis(
            painter,
            pos2(text_x, rect.top() + row_h * 0.54),
            text_w,
            &track.artist,
            font_regular(12.5),
            p.text_secondary,
        );

        if show_mono_meta {
            let dur = if track.duration_ms > 0 {
                format_duration_ms(track.duration_ms)
            } else {
                "--:--".to_string()
            };
            painter.text(
                pos2(rect.right() - 16.0, rect.top() + row_h * 0.34),
                Align2::RIGHT_CENTER,
                dur,
                font_mono_medium(11.5),
                if is_active { p.accent } else { p.text_secondary },
            );
            let badge = match track.id.provider {
                ProviderId::YouTubeMusic => "YTM",
                ProviderId::Spotify => "SPOT",
                ProviderId::Local => track.codec.as_deref().unwrap_or("PCM"),
                _ => "AUDIO",
            };
            painter.text(
                pos2(rect.right() - 16.0, rect.top() + row_h * 0.68),
                Align2::RIGHT_CENTER,
                badge,
                font_mono(9.5),
                p.text_muted,
            );
        } else {
            paint_icon(
                painter,
                pos2(rect.right() - 18.0, rect.center().y),
                15.0,
                Icon::MoreVert,
                p.text_secondary,
            );
        }
    }
    if resp.clicked() {
        app.play_any_track(track.clone(), queue_context.to_vec());
    }
}

fn render_inline_connect_strip(app: &mut MobileMusicApp, ui: &mut Ui, p: LookPalette, w: f32) {
    let card_w = (w - 32.0).max(200.0);
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
        let (rect, _) = ui.allocate_exact_size(vec2(card_w, 86.0), Sense::hover());
        ui.painter().rect_filled(rect, CornerRadius::same(12), p.surface_1);
        ui.painter().text(
            pos2(rect.left() + 14.0, rect.top() + 20.0),
            Align2::LEFT_CENTER,
            "Konto verbinden — 1 Klick",
            font_semibold(14.0),
            p.text_primary,
        );
        let btn_area = Rect::from_min_max(
            pos2(rect.left() + 14.0, rect.top() + 42.0),
            pos2(rect.right() - 14.0, rect.bottom() - 10.0),
        );
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(btn_area), |ui| {
            ui.horizontal(|ui| {
                if small_pill_button(ui, "YouTube Music", Color32::WHITE, Color32::BLACK, None).clicked() {
                    app.start_youtube_one_click_login();
                }
                ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                if small_pill_button(
                    ui,
                    "Spotify",
                    Color32::from_rgb(0x1E, 0xD7, 0x60),
                    Color32::BLACK,
                    None,
                )
                .clicked()
                {
                    app.start_spotify_one_click_login();
                }
                ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                if small_pill_button(ui, "Lokal", p.surface_2, p.text_primary, None).clicked() {
                    app.request_and_scan_local();
                }
            });
        });
    });
}

fn render_search_results_or_browse(app: &mut MobileMusicApp, ui: &mut Ui, p: LookPalette, w: f32) {
    let results = app.filtered_search_tracks();
    if !results.is_empty() {
        for track in &results {
            render_compact_track_row(
                app,
                ui,
                p,
                w,
                60.0,
                48.0,
                track,
                &results,
                app.layout == LayoutMode::Classic,
            );
        }
        return;
    }

    if app.loading_busy {
        ui.horizontal(|ui| {
            ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
            ui.label(egui::RichText::new("Suche läuft…").font(font_medium(14.0)).color(p.text_secondary));
        });
        return;
    }

    // Minimalist colorful 2-column quick-search category cards (Spotify/YTM vibe!)
    render_section_heading(ui, p, "Entdecken", None);
    vspace(ui, 10.0);
    let categories: &[(&str, Color32)] = &[
        ("Pop", Color32::from_rgb(0x8D, 0x67, 0xAB)),
        ("Hip-Hop", Color32::from_rgb(0xBA, 0x5D, 0x07)),
        ("Electronic", Color32::from_rgb(0x1E, 0x32, 0x64)),
        ("Indie & Rock", Color32::from_rgb(0xE8, 0x11, 0x5B)),
        ("Chill & Lo-Fi", Color32::from_rgb(0x14, 0x8A, 0x08)),
        ("Jazz & Klassik", Color32::from_rgb(0x47, 0x7D, 0x95)),
    ];
    let gap = 10.0;
    let card_w = ((w - 32.0 - gap) * 0.5).max(120.0);
    for pair in categories.chunks(2) {
        ui.horizontal(|ui| {
            ui.allocate_exact_size(vec2(16.0, 82.0), Sense::hover());
            for (ci, &(name, color)) in pair.iter().enumerate() {
                let (rect, resp) = ui.allocate_exact_size(vec2(card_w, 82.0), Sense::click());
                if ui.is_rect_visible(rect) {
                    ui.painter().rect_filled(rect, CornerRadius::same(8), color);
                    ui.painter().text(
                        pos2(rect.left() + 14.0, rect.top() + 20.0),
                        Align2::LEFT_CENTER,
                        name,
                        font_bold(16.0),
                        Color32::WHITE,
                    );
                }
                if resp.clicked() {
                    app.search_query = name.to_string();
                    app.run_unified_search();
                }
                if ci == 0 {
                    ui.allocate_exact_size(vec2(gap, 82.0), Sense::hover());
                }
            }
        });
        vspace(ui, gap);
    }
}

fn render_unified_library_rows(app: &mut MobileMusicApp, ui: &mut Ui, p: LookPalette, w: f32) {
    let playlists = app.all_playlists_cloned();

    // Pinned "Lieblingssongs" row when any cloud tracks exist
    if !app.yt_tracks.is_empty() || !app.spotify_tracks.is_empty() {
        let count = app.yt_tracks.len() + app.spotify_tracks.len();
        let (rect, resp) = ui.allocate_exact_size(vec2(w, 68.0), Sense::click());
        if ui.is_rect_visible(rect) {
            let art_r = Rect::from_min_size(pos2(rect.left() + 16.0, rect.top() + 8.0), vec2(52.0, 52.0));
            paint_liked_songs_art(ui.painter(), art_r, 4);
            paint_single_line_ellipsis(
                ui.painter(),
                pos2(art_r.right() + 12.0, rect.top() + 16.0),
                w - 110.0,
                "Lieblingssongs",
                font_semibold(15.5),
                p.text_primary,
            );
            paint_single_line_ellipsis(
                ui.painter(),
                pos2(art_r.right() + 12.0, rect.top() + 38.0),
                w - 110.0,
                &format!("Playlist · {count} Titel"),
                font_regular(13.0),
                p.text_secondary,
            );
        }
        if resp.clicked() {
            let combined = app.all_tracks_cloned();
            if let Some(first) = combined.first().cloned() {
                app.play_any_track(first, combined);
            }
        }
    }

    for (idx, pl) in playlists.iter().enumerate() {
        let (rect, resp) = ui.allocate_exact_size(vec2(w, 68.0), Sense::click());
        if ui.is_rect_visible(rect) {
            let art_r = Rect::from_min_size(pos2(rect.left() + 16.0, rect.top() + 8.0), vec2(52.0, 52.0));
            let pl_cover = app.playlist_cover_url(&pl.id.opaque_id);
let art = app.artwork.get_or_fetch(pl_cover.as_deref(), app.rt.as_ref());
            paint_cover_art(ui.painter(), art_r, 4, art.as_ref(), &pl.name);
            paint_single_line_ellipsis(
                ui.painter(),
                pos2(art_r.right() + 12.0, rect.top() + 16.0),
                w - 110.0,
                &pl.name,
                font_semibold(15.0),
                p.text_primary,
            );
            let prov_lbl = match pl.id.provider {
                ProviderId::YouTubeMusic => "YouTube Music",
                ProviderId::Spotify => "Spotify",
                _ => "Lokal",
            };
            paint_single_line_ellipsis(
                ui.painter(),
                pos2(art_r.right() + 12.0, rect.top() + 38.0),
                w - 110.0,
                &format!("Playlist · {prov_lbl}"),
                font_regular(12.5),
                p.text_secondary,
            );
        }
        if resp.clicked() {
            app.open_playlist_by_index(idx);
        }
    }

    if playlists.is_empty() && app.local_tracks.is_empty() {
        vspace(ui, 16.0);
        render_inline_connect_strip(app, ui, p, w);
    }
}

fn render_section_heading(ui: &mut Ui, p: LookPalette, title: &str, eyebrow: Option<&str>) {
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
        ui.vertical(|ui| {
            if let Some(ey) = eyebrow {
                ui.label(egui::RichText::new(ey).font(font_medium(10.5)).color(p.text_secondary));
            }
            ui.label(egui::RichText::new(title).font(font_bold(20.0)).color(p.text_primary));
        });
    });
}

// ============================================================================
// 6. BOTTOM CHROME: FLOATING vs DOCKED MINI-PLAYER + 3-TAB BOTTOM NAV
// ============================================================================

fn render_bottom_chrome(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    p: LookPalette,
    screen: Rect,
    nav_h: f32,
    mini_h: f32,
    bottom_inset: f32,
) {
    let total_h = nav_h + mini_h;
    let bar_rect = Rect::from_min_max(
        pos2(screen.left(), screen.bottom() - total_h),
        screen.right_bottom(),
    );

    egui::Area::new(Id::new("mobile_bottom_chrome"))
        .order(Order::Foreground)
        .fixed_pos(bar_rect.left_top())
        .show(ctx, |ui| {
            let (full, _) = ui.allocate_exact_size(bar_rect.size(), Sense::hover());
            let painter = ui.painter();

            // Spotify: Smooth transparent-to-black gradient fade behind floating mini-player + nav
            // YT Music & VLC: Crisp solid docked surface
            match app.layout {
                LayoutMode::Library => {
                    paint_vertical_gradient_2(
                        painter,
                        full,
                        Color32::from_rgba_unmultiplied(0x12, 0x12, 0x12, 0),
                        Color32::from_rgba_unmultiplied(0x0A, 0x0A, 0x0A, 248),
                    );
                }
                LayoutMode::Discovery | LayoutMode::Classic => {
                    let nav_rect = Rect::from_min_max(pos2(full.left(), full.bottom() - nav_h), full.right_bottom());
                    painter.rect_filled(nav_rect, CornerRadius::ZERO, p.nav_bg);
                }
            }

            // A) MINI-PLAYER (Structurally distinct per Look!)
            if mini_h > 0.0 {
                let (playing, pos_ms, dur_ms) = app.playback_progress();
                let frac = if dur_ms > 0 {
                    (pos_ms as f32 / dur_ms as f32).clamp(0.0, 1.0)
                } else if playing {
                    1.0
                } else {
                    0.0
                };
                let title = app.active_title.clone().unwrap_or_default();
                let sub = app.active_subtitle.clone().unwrap_or_default();
                let cover_url = app.active_artwork_uri.clone();

                let (mp_rect, mp_radius, mp_fill) = match app.layout {
                    // Spotify: FLOATING 8dp-inset rounded tinted bar!
                    LayoutMode::Library => {
                        let r = Rect::from_min_max(
                            pos2(full.left() + 8.0, full.top() + 4.0),
                            pos2(full.right() - 8.0, full.top() + 60.0),
                        );
                        let dom = app.ambient_dominant_color();
                        (r, 8u8, blend_color(Color32::from_rgb(0x1C, 0x1C, 0x1E), dom, 0.36))
                    }
                    // YouTube Music: EDGE-TO-EDGE docked #212121 bar!
                    LayoutMode::Discovery => {
                        let r = Rect::from_min_max(full.left_top(), pos2(full.right(), full.top() + mini_h));
                        (r, 0u8, p.mini_bg_default)
                    }
                    // VLC: EDGE-TO-EDGE docked #222222 bar with TOP #FF8800 progress!
                    LayoutMode::Classic => {
                        let r = Rect::from_min_max(full.left_top(), pos2(full.right(), full.top() + mini_h));
                        (r, 0u8, p.mini_bg_default)
                    }
                };

                painter.rect_filled(mp_rect, CornerRadius::same(mp_radius), mp_fill);

                // Art thumbnail
                let art_s = match app.layout {
                    LayoutMode::Library => 40.0,
                    _ => 44.0,
                };
                let art_x = mp_rect.left() + if mp_radius > 0 { 8.0 } else { 12.0 };
                let art_rect = Rect::from_min_size(
                    pos2(art_x, mp_rect.center().y - art_s * 0.5),
                    vec2(art_s, art_s),
                );
                let art = app.artwork.get_or_fetch(cover_url.as_deref(), app.rt.as_ref());
                paint_cover_art(painter, art_rect, 4, art.as_ref(), &title);

                // Controls width depends on Look (VLC has Prev+Play+Next; YTM has Play+Next; Spotify has Play)
                let ctrl_reserve = match app.layout {
                    LayoutMode::Classic => 126.0,
                    LayoutMode::Discovery => 88.0,
                    LayoutMode::Library => 52.0,
                };
                let tx = art_rect.right() + 10.0;
                let tw = (mp_rect.right() - tx - ctrl_reserve).max(80.0);

                paint_single_line_ellipsis(
                    painter,
                    pos2(tx, mp_rect.top() + 11.0),
                    tw,
                    &title,
                    font_semibold(13.5),
                    Color32::WHITE,
                );
                paint_single_line_ellipsis(
                    painter,
                    pos2(tx, mp_rect.top() + 30.0),
                    tw,
                    &sub,
                    font_regular(12.0),
                    Color32::from_rgba_unmultiplied(255, 255, 255, 185),
                );

                // Tap body -> open Full-Screen Now Playing
                let body_hit = Rect::from_min_max(mp_rect.left_top(), pos2(mp_rect.right() - ctrl_reserve, mp_rect.bottom()));
                if ui.interact(body_hit, Id::new("mini_expand"), Sense::click()).clicked() {
                    app.now_playing_open = true;
                }

                // Transport buttons on Mini-Player
                match app.layout {
                    LayoutMode::Library => {
                        let play_r = Rect::from_center_size(pos2(mp_rect.right() - 26.0, mp_rect.center().y), vec2(44.0, 44.0));
                        paint_icon(painter, play_r.center(), 20.0, if playing { Icon::Pause } else { Icon::Play }, Color32::WHITE);
                        if ui.interact(play_r, Id::new("mini_sp_play"), Sense::click()).clicked() {
                            app.toggle_play_pause();
                        }
                    }
                    LayoutMode::Discovery => {
                        let play_r = Rect::from_center_size(pos2(mp_rect.right() - 64.0, mp_rect.center().y), vec2(40.0, 44.0));
                        paint_icon(painter, play_r.center(), 20.0, if playing { Icon::Pause } else { Icon::Play }, Color32::WHITE);
                        if ui.interact(play_r, Id::new("mini_yt_play"), Sense::click()).clicked() {
                            app.toggle_play_pause();
                        }
                        let next_r = Rect::from_center_size(pos2(mp_rect.right() - 24.0, mp_rect.center().y), vec2(40.0, 44.0));
                        paint_icon(painter, next_r.center(), 18.0, Icon::Next, Color32::WHITE);
                        if ui.interact(next_r, Id::new("mini_yt_next"), Sense::click()).clicked() {
                            app.next_track();
                        }
                    }
                    LayoutMode::Classic => {
                        let prev_r = Rect::from_center_size(pos2(mp_rect.right() - 102.0, mp_rect.center().y), vec2(36.0, 44.0));
                        paint_icon(painter, prev_r.center(), 16.0, Icon::Prev, Color32::WHITE);
                        if ui.interact(prev_r, Id::new("mini_vlc_prev"), Sense::click()).clicked() {
                            app.prev_track();
                        }
                        let play_r = Rect::from_center_size(pos2(mp_rect.right() - 62.0, mp_rect.center().y), vec2(38.0, 44.0));
                        paint_icon(painter, play_r.center(), 19.0, if playing { Icon::Pause } else { Icon::Play }, p.accent);
                        if ui.interact(play_r, Id::new("mini_vlc_play"), Sense::click()).clicked() {
                            app.toggle_play_pause();
                        }
                        let next_r = Rect::from_center_size(pos2(mp_rect.right() - 24.0, mp_rect.center().y), vec2(36.0, 44.0));
                        paint_icon(painter, next_r.center(), 16.0, Icon::Next, Color32::WHITE);
                        if ui.interact(next_r, Id::new("mini_vlc_next"), Sense::click()).clicked() {
                            app.next_track();
                        }
                    }
                }

                // Progress hairline (Spotify: bottom inset 8dp white; YTM: bottom full-width white; VLC: TOP full-width #FF8800!)
                match app.layout {
                    LayoutMode::Library => {
                        let y = mp_rect.bottom() - 2.5;
                        let x0 = mp_rect.left() + 8.0;
                        let x1 = mp_rect.right() - 8.0;
                        painter.rect_filled(Rect::from_min_max(pos2(x0, y), pos2(x1, y + 2.0)), CornerRadius::same(1), Color32::from_rgba_unmultiplied(255, 255, 255, 55));
                        painter.rect_filled(Rect::from_min_max(pos2(x0, y), pos2(x0 + (x1 - x0) * frac, y + 2.0)), CornerRadius::same(1), Color32::WHITE);
                    }
                    LayoutMode::Discovery => {
                        let y = mp_rect.bottom() - 2.0;
                        painter.rect_filled(Rect::from_min_max(pos2(mp_rect.left(), y), pos2(mp_rect.right(), y + 2.0)), CornerRadius::ZERO, Color32::from_rgba_unmultiplied(255, 255, 255, 40));
                        painter.rect_filled(Rect::from_min_max(pos2(mp_rect.left(), y), pos2(mp_rect.left() + mp_rect.width() * frac, y + 2.0)), CornerRadius::ZERO, Color32::WHITE);
                    }
                    LayoutMode::Classic => {
                        let y = mp_rect.top();
                        painter.rect_filled(Rect::from_min_max(pos2(mp_rect.left(), y), pos2(mp_rect.right(), y + 3.0)), CornerRadius::ZERO, Color32::from_rgba_unmultiplied(255, 255, 255, 32));
                        painter.rect_filled(Rect::from_min_max(pos2(mp_rect.left(), y), pos2(mp_rect.left() + mp_rect.width() * frac, y + 3.0)), CornerRadius::ZERO, p.accent);
                    }
                }
            }

            // B) 3-TAB BOTTOM NAVIGATION (Minimalist: Home / Search / Library)
            let nav_top = full.bottom() - nav_h;
            let nav_row_h = nav_h - bottom_inset;
            let tabs: [(MobileNavTab, &str, Icon, Icon); 3] = match app.layout {
                LayoutMode::Library => [
                    (MobileNavTab::Home, "Start", Icon::Home, Icon::HomeFilled),
                    (MobileNavTab::Search, "Suche", Icon::Search, Icon::Search),
                    (MobileNavTab::Library, "Bibliothek", Icon::Library, Icon::LibraryFilled),
                ],
                LayoutMode::Discovery => [
                    (MobileNavTab::Home, "Start", Icon::Home, Icon::HomeFilled),
                    (MobileNavTab::Search, "Entdecken", Icon::Explore, Icon::Explore),
                    (MobileNavTab::Library, "Mediathek", Icon::Library, Icon::LibraryFilled),
                ],
                LayoutMode::Classic => [
                    (MobileNavTab::Home, "Audio", Icon::MusicNote, Icon::MusicNote),
                    (MobileNavTab::Search, "Suche", Icon::Search, Icon::Search),
                    (MobileNavTab::Library, "Playlists", Icon::Library, Icon::LibraryFilled),
                ],
            };

            let col_w = full.width() / 3.0;
            for (i, (tab, label, icon_idle, icon_active)) in tabs.iter().enumerate() {
                let r = Rect::from_min_size(pos2(full.left() + col_w * i as f32, nav_top), vec2(col_w, nav_row_h));
                let selected = app.nav_tab == *tab && app.open_playlist_index.is_none();
                let col = if selected {
                    if app.layout == LayoutMode::Classic {
                        p.accent
                    } else {
                        Color32::WHITE
                    }
                } else {
                    p.text_secondary
                };
                paint_icon(
                    painter,
                    pos2(r.center().x, r.top() + 20.0),
                    21.0,
                    if selected { *icon_active } else { *icon_idle },
                    col,
                );
                painter.text(
                    pos2(r.center().x, r.top() + 42.0),
                    Align2::CENTER_CENTER,
                    *label,
                    if selected { font_semibold(10.5) } else { font_regular(10.5) },
                    col,
                );
                let resp = ui.interact(r, Id::new(("nav_tab", i)), Sense::click());
                if resp.clicked() {
                    app.nav_tab = *tab;
                    app.open_playlist_index = None;
                }
                // Position-stable shortcut: secondary click / long-press on Home opens Profile & Look Sheet
                if i == 0 && resp.secondary_clicked() {
                    app.profile_sheet_open = true;
                }
            }
        });
}

// ============================================================================
// 7. FULL-SCREEN NOW PLAYING SHEET (Tailored per Look + YT Song/Video Toggle)
// ============================================================================

fn render_now_playing_sheet(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    p: LookPalette,
    screen: Rect,
    top_inset: f32,
    bottom_inset: f32,
) {
    let w = screen.width();
    let title = app.active_title.clone().unwrap_or_else(|| "Nichts aktiv".to_string());
    let subtitle = app.active_subtitle.clone().unwrap_or_default();
    let cover_url = app.active_artwork_uri.clone();
    let (playing, pos_ms, dur_ms) = app.playback_progress();
    let dom = app.ambient_dominant_color();
    let is_yt_active = app.active_yt_video_id.is_some();

    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(p.bg))
        .show(ctx, |ui| {
            let full = ui.max_rect();
            let top_grad = match app.layout {
                LayoutMode::Classic => p.surface_1,
                _ => blend_color(p.bg, dom, 0.52),
            };
            let mid_grad = match app.layout {
                LayoutMode::Classic => p.bg,
                _ => blend_color(p.bg, dom, 0.22),
            };
            paint_vertical_gradient_3(ui.painter(), full, top_grad, mid_grad, 0.56, p.bg);

            ScrollArea::vertical()
                .id_salt("now_playing_scroll")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    vspace(ui, top_inset + 8.0);

                    // Top bar: Chevron Down (left), Context or Song|Video pill (center), EQ / Profile (right)
                    let (top_r, _) = ui.allocate_exact_size(vec2(w, 44.0), Sense::hover());
                    let down_hit = Rect::from_center_size(pos2(28.0, top_r.center().y), vec2(44.0, 44.0));
                    paint_icon(ui.painter(), down_hit.center(), 20.0, Icon::ChevronDown, Color32::WHITE);
                    if ui.interact(down_hit, Id::new("np_close"), Sense::click()).clicked() {
                        app.now_playing_open = false;
                        app.yt_video_mode = false;
                    }

                    if app.layout == LayoutMode::Discovery && is_yt_active {
                        // Authentic YouTube Music Song | Video segmented glass pill
                        let pill_w = 136.0;
                        let pill_r = Rect::from_center_size(top_r.center(), vec2(pill_w, 30.0));
                        ui.painter().rect_filled(pill_r, CornerRadius::same(15), Color32::from_rgba_unmultiplied(255, 255, 255, 24));
                        let left_half = Rect::from_min_size(pill_r.left_top(), vec2(pill_w * 0.5, 30.0));
                        let right_half = Rect::from_min_size(pos2(pill_r.center().x, pill_r.top()), vec2(pill_w * 0.5, 30.0));
                        let active_half = if app.yt_video_mode { right_half } else { left_half };
                        ui.painter().rect_filled(active_half, CornerRadius::same(15), Color32::from_rgba_unmultiplied(255, 255, 255, 58));
                        ui.painter().text(left_half.center(), Align2::CENTER_CENTER, "Song", font_semibold(12.5), Color32::WHITE);
                        ui.painter().text(right_half.center(), Align2::CENTER_CENTER, "Video", font_semibold(12.5), Color32::WHITE);
                        if ui.interact(left_half, Id::new("yt_mode_song"), Sense::click()).clicked() {
                            app.yt_video_mode = false;
                        }
                        if ui.interact(right_half, Id::new("yt_mode_video"), Sense::click()).clicked() {
                            app.yt_video_mode = true;
                        }
                    } else {
                        let ctx_lbl = match app.layout {
                            LayoutMode::Library => "AKTUELLE WIEDERGABE",
                            LayoutMode::Discovery => "YOUTUBE MUSIC",
                            LayoutMode::Classic => "VLC AUDIO ENGINE",
                        };
                        ui.painter().text(top_r.center(), Align2::CENTER_CENTER, ctx_lbl, font_semibold(11.0), Color32::from_rgba_unmultiplied(255, 255, 255, 195));
                    }

                    let eq_hit = Rect::from_center_size(pos2(w - 28.0, top_r.center().y), vec2(44.0, 44.0));
                    paint_icon(ui.painter(), eq_hit.center(), 19.0, Icon::Equalizer, if app.eq_enabled { p.accent } else { Color32::WHITE });
                    if ui.interact(eq_hit, Id::new("np_eq_btn"), Sense::click()).clicked() {
                        app.eq_sheet_open = true;
                    }

                    vspace(ui, 18.0);

                    // Large Square Artwork (or official YouTube embedded video viewport in Video mode!)
                    let side = 24.0;
                    let art_size = (w - side * 2.0).clamp(240.0, 356.0);
                    let mut art_rect_screen = Rect::NOTHING;
                    ui.horizontal(|ui| {
                        ui.allocate_exact_size(vec2(((w - art_size) * 0.5).max(16.0), art_size), Sense::hover());
                        let (art_r, _) = ui.allocate_exact_size(vec2(art_size, art_size), Sense::hover());
                        art_rect_screen = art_r;
                        if !(app.yt_video_mode && is_yt_active) {
                            let art = app.artwork.get_or_fetch(cover_url.as_deref(), app.rt.as_ref());
                            let r = if app.layout == LayoutMode::Classic { 4 } else { 10 };
                            paint_cover_art(ui.painter(), art_r, r, art.as_ref(), &title);
                        } else {
                            ui.painter().rect_filled(art_r, CornerRadius::same(10), Color32::BLACK);
                        }
                    });
                    app.sync_yt_video_surface(app.yt_video_mode && is_yt_active, art_rect_screen, ctx.pixels_per_point());

                    vspace(ui, 26.0);

                    // Track Title + Artist + Heart/Like
                    ui.horizontal(|ui| {
                        ui.allocate_exact_size(vec2(side, 54.0), Sense::hover());
                        let tw = (w - side * 2.0 - 44.0).max(150.0);
                        let (t_rect, _) = ui.allocate_exact_size(vec2(tw, 54.0), Sense::hover());
                        paint_single_line_ellipsis(
                            ui.painter(),
                            pos2(t_rect.left(), t_rect.top() + 2.0),
                            tw,
                            &title,
                            font_bold(22.0),
                            Color32::WHITE,
                        );
                        paint_single_line_ellipsis(
                            ui.painter(),
                            pos2(t_rect.left(), t_rect.top() + 31.0),
                            tw,
                            &subtitle,
                            font_regular(15.0),
                            Color32::from_rgba_unmultiplied(255, 255, 255, 190),
                        );

                        let heart_icon = if app.liked_current { Icon::HeartFilled } else { Icon::Heart };
                        let heart_col = if app.liked_current { p.accent } else { Color32::WHITE };
                        if circle_icon_button(ui, 44.0, Color32::TRANSPARENT, heart_icon, 22.0, heart_col).clicked() {
                            app.liked_current = !app.liked_current;
                        }
                    });

                    // YT Music translucent action pills row
                    if app.layout == LayoutMode::Discovery {
                        vspace(ui, 8.0);
                        ScrollArea::horizontal()
                            .id_salt("ytm_np_pills")
                            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.allocate_exact_size(vec2(side, 1.0), Sense::hover());
                                    if small_pill_button(ui, "Gefällt mir", Color32::from_rgba_unmultiplied(255, 255, 255, 24), Color32::WHITE, None).clicked() {
                                        app.liked_current = !app.liked_current;
                                    }
                                    ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                                    if small_pill_button(ui, "10-Band EQ", Color32::from_rgba_unmultiplied(255, 255, 255, 24), Color32::WHITE, None).clicked() {
                                        app.eq_sheet_open = true;
                                    }
                                    ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                                    if is_yt_active
                                        && small_pill_button(
                                            ui,
                                            if app.yt_video_mode { "Nur Audio" } else { "Video" },
                                            Color32::from_rgba_unmultiplied(255, 255, 255, 24),
                                            Color32::WHITE,
                                            None,
                                        )
                                        .clicked()
                                    {
                                        app.yt_video_mode = !app.yt_video_mode;
                                    }
                                });
                            });
                    }

                    vspace(ui, 12.0);

                    // Interactive Thin Scrubber + Monospace Timestamps
                    let scrub_w = (w - side * 2.0).max(200.0);
                    let frac = if dur_ms > 0 {
                        (pos_ms as f32 / dur_ms as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let active_scrub_col = if app.layout == LayoutMode::Classic { p.accent } else { Color32::WHITE };
                    ui.horizontal(|ui| {
                        ui.allocate_exact_size(vec2(side, 36.0), Sense::hover());
                        if let Some(new_f) = interactive_scrubber(
                            ui,
                            scrub_w,
                            frac,
                            active_scrub_col,
                            Color32::from_rgba_unmultiplied(255, 255, 255, 52),
                        ) {
                            if dur_ms > 0 {
                                app.seek_to_ms((new_f * dur_ms as f32) as u64);
                            }
                        }
                    });
                    let (ts_rect, _) = ui.allocate_exact_size(vec2(w, 16.0), Sense::hover());
                    ui.painter().text(
                        pos2(side, ts_rect.center().y),
                        Align2::LEFT_CENTER,
                        format_duration_ms(pos_ms),
                        font_mono(11.0),
                        Color32::from_rgba_unmultiplied(255, 255, 255, 170),
                    );
                    let dur_txt = if dur_ms > 0 { format_duration_ms(dur_ms) } else { "LIVE".to_string() };
                    ui.painter().text(
                        pos2(w - side, ts_rect.center().y),
                        Align2::RIGHT_CENTER,
                        dur_txt,
                        font_mono(11.0),
                        Color32::from_rgba_unmultiplied(255, 255, 255, 170),
                    );

                    vspace(ui, 18.0);

                    // Transport Row: Shuffle · Prev · BIG Solid White Play/Pause Circle · Next · Repeat
                    let play_d = match app.layout {
                        LayoutMode::Discovery => 68.0,
                        _ => 64.0,
                    };
                    let play_fill = if app.layout == LayoutMode::Classic { p.accent } else { Color32::WHITE };
                    let play_ink = Color32::BLACK;
                    let total_ctrl_w = 44.0 + 48.0 + play_d + 48.0 + 44.0 + 4.0 * 14.0;
                    let left_margin = ((w - total_ctrl_w) * 0.5).max(12.0);
                    ui.horizontal(|ui| {
                        ui.allocate_exact_size(vec2(left_margin, play_d), Sense::hover());
                        let shuf_col = if app.shuffle { p.accent } else { Color32::from_rgba_unmultiplied(255, 255, 255, 185) };
                        if circle_icon_button(ui, 44.0, Color32::TRANSPARENT, Icon::Shuffle, 20.0, shuf_col).clicked() {
                            app.toggle_shuffle();
                        }
                        ui.allocate_exact_size(vec2(14.0, 1.0), Sense::hover());
                        if circle_icon_button(ui, 48.0, Color32::TRANSPARENT, Icon::Prev, 26.0, Color32::WHITE).clicked() {
                            app.prev_track();
                        }
                        ui.allocate_exact_size(vec2(14.0, 1.0), Sense::hover());
                        if circle_icon_button(
                            ui,
                            play_d,
                            play_fill,
                            if playing { Icon::Pause } else { Icon::Play },
                            28.0,
                            play_ink,
                        )
                        .clicked()
                        {
                            app.toggle_play_pause();
                        }
                        ui.allocate_exact_size(vec2(14.0, 1.0), Sense::hover());
                        if circle_icon_button(ui, 48.0, Color32::TRANSPARENT, Icon::Next, 26.0, Color32::WHITE).clicked() {
                            app.next_track();
                        }
                        ui.allocate_exact_size(vec2(14.0, 1.0), Sense::hover());
                        let rep_active = app.repeat_mode != RepeatMode::Off;
                        let rep_col = if rep_active { p.accent } else { Color32::from_rgba_unmultiplied(255, 255, 255, 185) };
                        if circle_icon_button(ui, 44.0, Color32::TRANSPARENT, Icon::Repeat, 20.0, rep_col).clicked() {
                            app.cycle_repeat();
                        }
                    });

                    // YT Music Bottom Peek Tabs (NÄCHSTE · INFOS · ÄHNLICH)
                    if app.layout == LayoutMode::Discovery {
                        vspace(ui, 28.0);
                        let (peek_r, _) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover());
                        let col_w = w / 3.0;
                        for (i, lbl) in ["NÄCHSTE", "AUDIO", "ÄHNLICH"].iter().enumerate() {
                            ui.painter().text(
                                pos2(col_w * (i as f32 + 0.5), peek_r.center().y),
                                Align2::CENTER_CENTER,
                                *lbl,
                                font_semibold(12.0),
                                Color32::from_rgba_unmultiplied(255, 255, 255, 195),
                            );
                        }
                    }

                    vspace(ui, bottom_inset + 24.0);
                });
        });
}

// ============================================================================
// 8. AVATAR PROFILE & LOOK BOTTOM SHEET (Minimalist 1-Click Accounts + Visual Look Cards)
// ============================================================================

fn render_profile_sheet(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    p: LookPalette,
    screen: Rect,
    bottom_inset: f32,
) {
    // Dimmed backdrop scrim — tap outside to close
    egui::Area::new(Id::new("profile_sheet_scrim"))
        .order(Order::Foreground)
        .fixed_pos(screen.left_top())
        .show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(r, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(0, 0, 0, 175));
            if resp.clicked() {
                app.profile_sheet_open = false;
            }
        });

    let sheet_h = (screen.height() * 0.72).clamp(430.0, 620.0);
    let sheet_rect = Rect::from_min_max(
        pos2(screen.left(), screen.bottom() - sheet_h),
        screen.right_bottom(),
    );

    egui::Area::new(Id::new("profile_sheet_body"))
        .order(Order::Tooltip)
        .fixed_pos(sheet_rect.left_top())
        .show(ctx, |ui| {
            ui.painter().rect_filled(
                sheet_rect,
                CornerRadius { nw: 20, ne: 20, sw: 0, se: 0 },
                p.sheet_bg,
            );
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(sheet_rect), |ui| {
                ScrollArea::vertical()
                    .id_salt("profile_sheet_scroll")
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        let w = sheet_rect.width();
                        // Drag handle
                        let (h_r, _) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
                        ui.painter().rect_filled(
                            Rect::from_center_size(h_r.center(), vec2(36.0, 4.0)),
                            CornerRadius::same(2),
                            Color32::from_rgba_unmultiplied(255, 255, 255, 65),
                        );

                        // Header
                        ui.horizontal(|ui| {
                            ui.allocate_exact_size(vec2(20.0, 32.0), Sense::hover());
                            ui.label(egui::RichText::new("Look & Konten").font(font_bold(19.0)).color(Color32::WHITE));
                        });

                        vspace(ui, 14.0);

                        // SECTION 1: 3 Visual Schematic Look Cards (Instant Hot-Swap!)
                        let gap = 10.0;
                        let card_w = ((w - 40.0 - gap * 2.0) / 3.0).max(90.0);
                        ui.horizontal(|ui| {
                            ui.allocate_exact_size(vec2(20.0, 108.0), Sense::hover());
                            let looks = [
                                (LayoutMode::Library, "Spotify", Color32::from_rgb(0x1E, 0xD7, 0x60), Color32::from_rgb(0x12, 0x12, 0x12)),
                                (LayoutMode::Discovery, "YT Music", Color32::from_rgb(0xFF, 0x00, 0x33), Color32::from_rgb(0x03, 0x03, 0x03)),
                                (LayoutMode::Classic, "VLC", Color32::from_rgb(0xFF, 0x88, 0x00), Color32::from_rgb(0x18, 0x18, 0x18)),
                            ];
                            for (i, (mode, label, accent, bg_preview)) in looks.iter().enumerate() {
                                let selected = app.layout == *mode;
                                let (r, resp) = ui.allocate_exact_size(vec2(card_w, 108.0), Sense::click());
                                let painter = ui.painter();
                                let stroke = if selected {
                                    Stroke::new(2.0_f32, *accent)
                                } else {
                                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 22))
                                };
                                painter.rect(r, CornerRadius::same(12), *bg_preview, stroke, StrokeKind::Inside);

                                // Miniature schematic preview of each distinct layout!
                                let px = r.left() + 10.0;
                                let pw = r.width() - 20.0;
                                match mode {
                                    LayoutMode::Library => {
                                        // Spotify 2x2 tiles + floating tinted mini-bar
                                        let tw = (pw - 4.0) * 0.5;
                                        for row in 0..2 {
                                            for col in 0..2 {
                                                let tr = Rect::from_min_size(pos2(px + col as f32 * (tw + 4.0), r.top() + 14.0 + row as f32 * 16.0), vec2(tw, 12.0));
                                                painter.rect_filled(tr, CornerRadius::same(2), Color32::from_rgb(0x2A, 0x2A, 0x2A));
                                            }
                                        }
                                        painter.rect_filled(Rect::from_min_size(pos2(px, r.top() + 56.0), vec2(pw, 12.0)), CornerRadius::same(3), Color32::from_rgb(0x1C, 0x3A, 0x27));
                                    }
                                    LayoutMode::Discovery => {
                                        // YT Music ambient wash + 3x2 Speed Dial squares + docked bar
                                        painter.rect_filled(Rect::from_min_size(pos2(r.left() + 2.0, r.top() + 2.0), vec2(r.width() - 4.0, 26.0)), CornerRadius::same(10), Color32::from_rgba_unmultiplied(0xFF, 0x00, 0x33, 35));
                                        let sq = (pw - 6.0) / 3.0;
                                        for col in 0..3 {
                                            painter.rect_filled(Rect::from_min_size(pos2(px + col as f32 * (sq + 3.0), r.top() + 18.0), vec2(sq, sq)), CornerRadius::same(3), Color32::from_rgb(0x28, 0x28, 0x28));
                                        }
                                        painter.rect_filled(Rect::from_min_size(pos2(px, r.top() + 48.0), vec2(pw, 6.0)), CornerRadius::same(2), Color32::from_rgb(0x24, 0x24, 0x24));
                                        painter.rect_filled(Rect::from_min_size(pos2(px, r.top() + 58.0), vec2(pw * 0.75, 6.0)), CornerRadius::same(2), Color32::from_rgb(0x24, 0x24, 0x24));
                                    }
                                    LayoutMode::Classic => {
                                        // VLC dense rows + orange FAB
                                        for row in 0..3 {
                                            painter.rect_filled(Rect::from_min_size(pos2(px, r.top() + 16.0 + row as f32 * 14.0), vec2(pw, 8.0)), CornerRadius::same(2), Color32::from_rgb(0x2A, 0x2A, 0x2A));
                                        }
                                        painter.rect_filled(Rect::from_min_size(pos2(r.right() - 24.0, r.top() + 50.0), vec2(16.0, 16.0)), CornerRadius::same(5), *accent);
                                    }
                                }

                                painter.text(
                                    pos2(r.center().x, r.bottom() - 16.0),
                                    Align2::CENTER_CENTER,
                                    *label,
                                    if selected { font_bold(13.0) } else { font_medium(12.5) },
                                    if selected { Color32::WHITE } else { p.text_secondary },
                                );
                                if resp.clicked() {
                                    app.switch_layout(*mode);
                                }
                                if i < 2 {
                                    ui.allocate_exact_size(vec2(gap, 1.0), Sense::hover());
                                }
                            }
                        });

                        vspace(ui, 22.0);

                        // SECTION 2: 1-Click Provider Accounts
                        ui.horizontal(|ui| {
                            ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                            ui.label(egui::RichText::new("Musik-Konten").font(font_semibold(13.0)).color(p.text_secondary));
                        });
                        vspace(ui, 8.0);

                        // Row 1: YouTube Music
                        let ytm_connected = app.ytm_session.is_some();
                        let ytm_sub = if ytm_connected {
                            format!(
                                "Verbunden · {} Playlists · {} Titel",
                                app.yt_playlists.len(),
                                app.yt_tracks.len() + app.ytm_home.quick_picks.len()
                            )
                        } else {
                            "1-Klick-Login für Home, Quick Picks & Playlists".to_string()
                        };
                        match render_account_row(
                            ui,
                            w,
                            p,
                            "YouTube Music",
                            &ytm_sub,
                            Color32::from_rgb(0xFF, 0x00, 0x33),
                            ytm_connected,
                        ) {
                            Some(AccountAction::Connect) => app.start_youtube_one_click_login(),
                            Some(AccountAction::Sync) => app.sync_ytm_everything(),
                            Some(AccountAction::Disconnect) => app.disconnect_youtube_music(),
                            None => {}
                        }

                        // Row 2: Spotify
                        let sp_connected = !app.spotify_token.trim().is_empty();
                        let sp_sub = if sp_connected {
                            format!(
                                "Verbunden · {} Playlists · {} Titel",
                                app.spotify_playlists.len(),
                                app.spotify_tracks.len()
                            )
                        } else {
                            "1-Klick-Login für Playlists, Favoriten & Suche".to_string()
                        };
                        match render_account_row(
                            ui,
                            w,
                            p,
                            "Spotify",
                            &sp_sub,
                            Color32::from_rgb(0x1E, 0xD7, 0x60),
                            sp_connected,
                        ) {
                            Some(AccountAction::Connect) => app.start_spotify_one_click_login(),
                            Some(AccountAction::Sync) => app.sync_spotify_library(),
                            Some(AccountAction::Disconnect) => app.disconnect_spotify(),
                            None => {}
                        }

                        // Row 3: Local Device Audio
                        let local_sub = if !app.local_tracks.is_empty() {
                            format!("{} Titel auf diesem Gerät", app.local_tracks.len())
                        } else {
                            "FLAC, MP3, OGG, WAV direkt über MediaStore".to_string()
                        };
                        match render_account_row(
                            ui,
                            w,
                            p,
                            "Gerätemusik",
                            &local_sub,
                            Color32::from_rgb(0xFF, 0x88, 0x00),
                            !app.local_tracks.is_empty(),
                        ) {
                            Some(AccountAction::Connect | AccountAction::Sync) => app.request_and_scan_local(),
                            Some(AccountAction::Disconnect) | None => {}
                        }

                        vspace(ui, 14.0);

                        // Audio Equalizer Quick Row
                        let (eq_r, eq_resp) = ui.allocate_exact_size(vec2(w, 48.0), Sense::click());
                        paint_icon(ui.painter(), pos2(32.0, eq_r.center().y), 18.0, Icon::Equalizer, p.accent);
                        ui.painter().text(pos2(56.0, eq_r.center().y), Align2::LEFT_CENTER, "10-Band Equalizer", font_medium(14.5), Color32::WHITE);
                        paint_icon(ui.painter(), pos2(w - 28.0, eq_r.center().y), 14.0, Icon::ChevronRight, p.text_secondary);
                        if eq_resp.clicked() {
                            app.profile_sheet_open = false;
                            app.eq_sheet_open = true;
                        }

                        // Collapsed "Erweitert" toggle (keeps optional custom Spotify Client ID totally hidden from normal users)
                        let (adv_r, adv_resp) = ui.allocate_exact_size(vec2(w, 44.0), Sense::click());
                        ui.painter().text(
                            pos2(20.0, adv_r.center().y),
                            Align2::LEFT_CENTER,
                            if app.show_advanced_auth { "Erweitert ausblenden" } else { "Erweitert (Spotify OAuth Client ID)" },
                            font_medium(13.0),
                            p.text_secondary,
                        );
                        if adv_resp.clicked() {
                            app.show_advanced_auth = !app.show_advanced_auth;
                        }

                        if app.show_advanced_auth {
                            ui.horizontal(|ui| {
                                ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                                ui.allocate_ui(vec2((w - 40.0).max(160.0), 80.0), |ui| {
                                    ui.vertical(|ui| {
                                        ui.label(
                                            egui::RichText::new("Redirect URI: zerologmusic://callback")
                                                .font(font_mono(11.0))
                                                .color(p.text_secondary),
                                        );
                                        vspace(ui, 6.0);
                                        let r = ui.add(
                                            TextEdit::singleline(&mut app.spotify_client_id)
                                                .hint_text("Spotify OAuth Client ID (optional)")
                                                .desired_width((w - 48.0).max(150.0)),
                                        );
                                        if r.changed() {
                                            app.persist_prefs();
                                        }
                                    });
                                });
                            });
                        }

                        vspace(ui, bottom_inset + 24.0);
                    });
            });
        });
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum AccountAction {
    Connect,
    Sync,
    Disconnect,
}

fn render_account_row(
    ui: &mut Ui,
    w: f32,
    p: LookPalette,
    name: &str,
    subtitle: &str,
    dot_color: Color32,
    connected: bool,
) -> Option<AccountAction> {
    let mut action = None;
    let (rect, _) = ui.allocate_exact_size(vec2(w, 60.0), Sense::hover());
    ui.painter().circle_filled(pos2(30.0, rect.center().y), 6.0, dot_color);
    let tw = (w - 172.0).max(100.0);
    paint_single_line_ellipsis(ui.painter(), pos2(48.0, rect.top() + 12.0), tw, name, font_semibold(15.0), Color32::WHITE);
    paint_single_line_ellipsis(ui.painter(), pos2(48.0, rect.top() + 33.0), tw, subtitle, font_regular(12.0), p.text_secondary);

    let btn_box = Rect::from_min_max(pos2(w - 120.0, rect.top() + 14.0), pos2(w - 16.0, rect.bottom() - 14.0));
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(btn_box), |ui| {
        ui.horizontal(|ui| {
            if !connected {
                if small_pill_button(ui, "Anmelden", Color32::WHITE, Color32::BLACK, None).clicked() {
                    action = Some(AccountAction::Connect);
                }
            } else {
                if circle_icon_button(ui, 32.0, p.surface_2, Icon::Refresh, 14.0, Color32::WHITE).clicked() {
                    action = Some(AccountAction::Sync);
                }
                ui.allocate_exact_size(vec2(6.0, 1.0), Sense::hover());
                if small_pill_button(ui, "Trennen", p.surface_2, p.text_secondary, None).clicked() {
                    action = Some(AccountAction::Disconnect);
                }
            }
        });
    });
    action
}

// ============================================================================
// 9. 10-BAND EQUALIZER BOTTOM SHEET + EPHEMERAL SNACKBAR
// ============================================================================

fn render_eq_bottom_sheet(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    p: LookPalette,
    screen: Rect,
    bottom_inset: f32,
) {
    egui::Area::new(Id::new("eq_scrim"))
        .order(Order::Foreground)
        .fixed_pos(screen.left_top())
        .show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(r, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(0, 0, 0, 170));
            if resp.clicked() {
                app.eq_sheet_open = false;
            }
        });

    let h = (screen.height() * 0.68).clamp(400.0, 560.0);
    let rect = Rect::from_min_max(pos2(screen.left(), screen.bottom() - h), screen.right_bottom());

    egui::Area::new(Id::new("eq_sheet"))
        .order(Order::Tooltip)
        .fixed_pos(rect.left_top())
        .show(ctx, |ui| {
            ui.painter().rect_filled(rect, CornerRadius { nw: 20, ne: 20, sw: 0, se: 0 }, p.sheet_bg);
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rect), |ui| {
                ScrollArea::vertical()
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        let w = rect.width();
                        vspace(ui, 16.0);
                        ui.horizontal(|ui| {
                            ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                            ui.label(egui::RichText::new("10-Band Equalizer").font(font_bold(18.0)).color(Color32::WHITE));
                            ui.allocate_exact_size(vec2((w - 250.0).max(16.0), 1.0), Sense::hover());
                            let lbl = if app.eq_enabled { "Aktiv" } else { "Aus" };
                            if small_pill_button(
                                ui,
                                lbl,
                                if app.eq_enabled { p.accent } else { p.surface_2 },
                                if app.eq_enabled { p.on_accent } else { Color32::WHITE },
                                None,
                            )
                            .clicked()
                            {
                                app.eq_enabled = !app.eq_enabled;
                                app.push_eq_to_audio();
                            }
                        });
                        vspace(ui, 12.0);
                        ui.horizontal(|ui| {
                            ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                            if small_pill_button(ui, "Flat", p.surface_2, Color32::WHITE, None).clicked() {
                                app.apply_eq_preset([0.0; 10]);
                            }
                            ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                            if small_pill_button(ui, "Bass", p.surface_2, Color32::WHITE, None).clicked() {
                                app.apply_eq_preset([5.0, 4.0, 2.5, 1.0, 0.0, 0.0, 0.5, 1.0, 1.5, 1.0]);
                            }
                            ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                            if small_pill_button(ui, "RedMagic", p.surface_2, Color32::WHITE, None).clicked() {
                                app.apply_eq_preset([3.5, 2.5, 1.0, 0.0, 1.0, 2.0, 2.5, 3.0, 3.5, 2.5]);
                            }
                        });
                        vspace(ui, 12.0);

                        for (idx, &hz) in EQ_BAND_FREQUENCIES_HZ.iter().enumerate() {
                            let lbl = if hz >= 1000.0 {
                                format!("{:.0} kHz", hz / 1000.0)
                            } else {
                                format!("{hz:.0} Hz")
                            };
                            let frac = ((app.eq_gains_db[idx] - EQ_MIN_GAIN_DB) / (EQ_MAX_GAIN_DB - EQ_MIN_GAIN_DB)).clamp(0.0, 1.0);
                            ui.horizontal(|ui| {
                                ui.allocate_exact_size(vec2(20.0, 34.0), Sense::hover());
                                let (lr, _) = ui.allocate_exact_size(vec2(54.0, 34.0), Sense::hover());
                                ui.painter().text(lr.left_center(), Align2::LEFT_CENTER, lbl, font_mono(11.5), p.text_secondary);
                                let sw = (w - 150.0).max(120.0);
                                if let Some(nf) = interactive_scrubber(ui, sw, frac, p.accent, p.surface_3) {
                                    app.eq_gains_db[idx] = EQ_MIN_GAIN_DB + nf * (EQ_MAX_GAIN_DB - EQ_MIN_GAIN_DB);
                                    app.eq_enabled = true;
                                    app.push_eq_to_audio();
                                }
                                let (vr, _) = ui.allocate_exact_size(vec2(52.0, 34.0), Sense::hover());
                                ui.painter().text(
                                    vr.right_center(),
                                    Align2::RIGHT_CENTER,
                                    format!("{:+.1}", app.eq_gains_db[idx]),
                                    font_mono(11.0),
                                    Color32::WHITE,
                                );
                            });
                        }
                        vspace(ui, bottom_inset + 20.0);
                    });
            });
        });
}

fn render_snackbar(app: &mut MobileMusicApp, ctx: &egui::Context, screen: Rect, bottom_offset: f32) {
    let Some((msg, shown_at)) = &app.snackbar else {
        return;
    };
    if shown_at.elapsed().as_secs_f32() > 4.0 {
        app.snackbar = None;
        return;
    }
    let msg = msg.clone();
    let bar_w = (screen.width() - 32.0).clamp(200.0, 380.0);
    let pos = pos2(screen.center().x - bar_w * 0.5, screen.bottom() - bottom_offset - 44.0);
    egui::Area::new(Id::new("mobile_snackbar"))
        .order(Order::Tooltip)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(bar_w, 42.0), Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::same(10), Color32::from_rgb(0x28, 0x28, 0x2C));
            paint_single_line_ellipsis(
                ui.painter(),
                pos2(r.left() + 14.0, r.top() + 13.0),
                bar_w - 28.0,
                &msg,
                font_medium(13.0),
                Color32::WHITE,
            );
        });
    ctx.request_repaint_after(std::time::Duration::from_millis(250));
}
