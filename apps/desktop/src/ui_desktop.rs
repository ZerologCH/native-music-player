//! Three Structurally Authentic Widescreen Desktop Looks (Spotify Desktop, YouTube Music Desktop,
//! VLC Classic Desktop) + Minimalist 1-Click Welcome, Avatar Look & Accounts Popover,
//! Full-Screen Now Playing, and 10-Band EQ Modal.
//!
//! Zero default-egui chrome, zero 1px wireframe boxes, bundled Figtree + JetBrains Mono typography,
//! async cover-art LRU + dominant-color ambient washes.

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, Id, Order, Rect, ScrollArea, Sense, Stroke,
    StrokeKind, TextEdit, Ui,
};
use nmp_audio::{EQ_BAND_FREQUENCIES_HZ, EQ_MAX_GAIN_DB, EQ_MIN_GAIN_DB};
use nmp_core::{LayoutMode, ProviderId, RepeatMode, Track};
use nmp_ui::format_duration_ms;

use crate::app::{DesktopNavTab, NativeMusicPlayerApp, VlcSubTab};
use crate::theme::{
    blend_color, font_bold, font_medium, font_mono, font_mono_medium, font_regular, font_semibold,
    palette_for_look, LookPalette,
};
use crate::widgets::{
    circle_icon_button, filter_chip, interactive_scrubber, paint_cover_art,
    paint_icon, paint_liked_songs_art, paint_single_line_ellipsis, paint_two_line_text,
    paint_vertical_gradient_2, paint_vertical_gradient_3, pill_action_button, small_pill_button,
    vspace, ChipStyle, Icon,
};

pub fn render_desktop_shell(app: &mut NativeMusicPlayerApp, ctx: &egui::Context) {
    let p = palette_for_look(app.layout);
    let screen = ctx.screen_rect();

    // Full-Screen Now Playing takes over cleanly when expanded
    if app.now_playing_open {
        render_desktop_now_playing(app, ctx, p, screen);
        if app.eq_modal_open {
            render_eq_modal(app, ctx, p, screen);
        }
        render_toast(app, ctx, screen, 28.0);
        return;
    }

    // Minimalist Signed-Out Welcome ("Womit hörst du?")
    if app.should_show_welcome() {
        render_desktop_welcome(app, ctx, p, screen);
        if app.profile_modal_open {
            render_profile_modal(app, ctx, p, screen);
        }
        render_toast(app, ctx, screen, 28.0);
        return;
    }

    let bottom_h = match app.layout {
        LayoutMode::Library => 84.0,
        LayoutMode::Discovery => 74.0,
        LayoutMode::Classic => 76.0,
    };

    // 1. Docked Desktop Bottom Player Bar (distinct geometry per Look!)
    render_desktop_bottom_bar(app, ctx, p, bottom_h);

    // 2. Main Desktop Shell (Structurally distinct per Look!)
    match app.layout {
        LayoutMode::Library => render_spotify_desktop(app, ctx, p),
        LayoutMode::Discovery => render_ytmusic_desktop(app, ctx, p),
        LayoutMode::Classic => render_vlc_desktop(app, ctx, p),
    }

    // 3. Modals: Avatar Look & Accounts Popover + 10-Band EQ Modal
    if app.profile_modal_open {
        render_profile_modal(app, ctx, p, screen);
    }
    if app.eq_modal_open {
        render_eq_modal(app, ctx, p, screen);
    }

    render_toast(app, ctx, screen, bottom_h + 16.0);
}

// ============================================================================
// 1. MINIMALIST SIGNED-OUT WELCOME ("Womit hörst du?")
// ============================================================================

fn render_desktop_welcome(
    app: &mut NativeMusicPlayerApp,
    ctx: &egui::Context,
    p: LookPalette,
    screen: Rect,
) {
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(Color32::from_rgb(0x0A, 0x0A, 0x0C)))
        .show(ctx, |ui| {
            let full = ui.max_rect();
            paint_vertical_gradient_3(
                ui.painter(),
                full,
                Color32::from_rgb(0x14, 0x26, 0x1E),
                Color32::from_rgb(0x0D, 0x0F, 0x12),
                0.45,
                Color32::from_rgb(0x08, 0x08, 0x0A),
            );

            // Top-right Look picker trigger
            let av_rect = Rect::from_center_size(pos2(screen.right() - 34.0, screen.top() + 34.0), vec2(34.0, 34.0));
            ui.painter().circle_filled(av_rect.center(), 17.0, p.accent);
            ui.painter().text(av_rect.center(), Align2::CENTER_CENTER, "Z", font_bold(15.0), p.on_accent);
            if ui.interact(av_rect, Id::new("welcome_avatar"), Sense::click()).clicked() {
                app.profile_modal_open = true;
            }

            let card_w = 420.0_f32.min(screen.width() - 48.0);
            let card_h = 430.0;
            let card_rect = Rect::from_center_size(screen.center(), vec2(card_w, card_h));

            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(card_rect), |ui| {
                ui.vertical(|ui| {
                    let (mark, _) = ui.allocate_exact_size(vec2(52.0, 52.0), Sense::hover());
                    ui.painter().circle_filled(mark.center(), 26.0, p.accent);
                    paint_icon(ui.painter(), mark.center(), 24.0, Icon::Play, p.on_accent);

                    vspace(ui, 22.0);
                    ui.label(egui::RichText::new("Womit hörst du?").font(font_bold(34.0)).color(Color32::WHITE));
                    vspace(ui, 8.0);
                    ui.label(
                        egui::RichText::new(
                            "Schnelle, native Alternative zu Spotify & YouTube Music — null Electron, null Telemetrie.",
                        )
                        .font(font_regular(15.0))
                        .color(Color32::from_rgb(0xB3, 0xB3, 0xB3)),
                    );

                    vspace(ui, 30.0);

                    if pill_action_button(
                        ui,
                        card_w,
                        50.0,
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

                    if pill_action_button(
                        ui,
                        card_w,
                        50.0,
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

                    if pill_action_button(
                        ui,
                        card_w,
                        48.0,
                        "Musik auf diesem PC scannen",
                        Color32::from_rgba_unmultiplied(255, 255, 255, 14),
                        Color32::WHITE,
                        Some(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 42))),
                    )
                    .clicked()
                    {
                        app.dismiss_welcome = true;
                        app.scan_local_music();
                    }

                    vspace(ui, 20.0);
                    let (skip_r, skip_resp) = ui.allocate_exact_size(vec2(card_w, 36.0), Sense::click());
                    ui.painter().text(
                        skip_r.center(),
                        Align2::CENTER_CENTER,
                        "Ohne Konto starten (Live Radio & Looks ansehen)",
                        font_medium(13.5),
                        Color32::from_rgb(0x9E, 0x9E, 0x9E),
                    );
                    if skip_resp.clicked() {
                        app.dismiss_welcome = true;
                        app.persist_prefs();
                    }
                });
            });
        });
}

// ============================================================================
// 2. LOOK A — SPOTIFY DESKTOP REFERENCE (#000000 Bento Frame + #121212 Rounded Panels)
// ============================================================================

fn render_spotify_desktop(app: &mut NativeMusicPlayerApp, ctx: &egui::Context, p: LookPalette) {
    // Spotify Desktop Top Bar (#000000): Home button + Centered Pill Search + Avatar right
    egui::TopBottomPanel::top("sp_desktop_top")
        .exact_height(58.0)
        .frame(egui::Frame::NONE.fill(Color32::BLACK))
        .show(ctx, |ui| {
            let rect = ui.max_rect();
            let cy = rect.center().y;

            // Left: Spotify-style navigation back/forward + Home circle
            let home_c = pos2(rect.left() + 34.0, cy);
            let home_r = Rect::from_center_size(home_c, vec2(40.0, 40.0));
            ui.painter().circle_filled(home_c, 20.0, Color32::from_rgb(0x1F, 0x1F, 0x1F));
            paint_icon(
                ui.painter(),
                home_c,
                19.0,
                if app.nav_tab == DesktopNavTab::Home && app.open_playlist_index.is_none() {
                    Icon::HomeFilled
                } else {
                    Icon::Home
                },
                Color32::WHITE,
            );
            if ui.interact(home_r, Id::new("sp_top_home"), Sense::click()).clicked() {
                app.nav_tab = DesktopNavTab::Home;
                app.open_playlist_index = None;
            }

            // Center: Iconic Spotify Desktop Pill Search Bar
            let search_w = (rect.width() * 0.42).clamp(240.0, 460.0);
            let s_rect = Rect::from_center_size(pos2(rect.center().x, cy), vec2(search_w, 42.0));
            ui.painter().rect_filled(s_rect, CornerRadius::same(21), Color32::from_rgb(0x1F, 0x1F, 0x1F));
            paint_icon(ui.painter(), pos2(s_rect.left() + 20.0, cy), 17.0, Icon::Search, p.text_secondary);
            let edit_r = Rect::from_min_max(pos2(s_rect.left() + 38.0, s_rect.top() + 7.0), pos2(s_rect.right() - 36.0, s_rect.bottom() - 7.0));
            let mut do_search = false;
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(edit_r), |ui| {
                let resp = ui.add(
                    TextEdit::singleline(&mut app.search_query)
                        .frame(false)
                        .font(font_regular(14.0))
                        .text_color(Color32::WHITE)
                        .hint_text(
                            egui::RichText::new("Was möchtest du wiedergeben?")
                                .font(font_regular(14.0))
                                .color(p.text_secondary),
                        )
                        .desired_width(edit_r.width()),
                );
                if resp.gained_focus() || resp.changed() {
                    app.nav_tab = DesktopNavTab::Search;
                    app.open_playlist_index = None;
                }
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    do_search = true;
                }
            });
            if !app.search_query.is_empty() {
                let clr = Rect::from_center_size(pos2(s_rect.right() - 18.0, cy), vec2(28.0, 28.0));
                paint_icon(ui.painter(), clr.center(), 13.0, Icon::Close, p.text_secondary);
                if ui.interact(clr, Id::new("sp_top_clr"), Sense::click()).clicked() {
                    app.search_query.clear();
                    app.search_results.clear();
                }
            }
            if do_search {
                app.run_unified_search();
            }

            // Right: Avatar trigger -> Look & Accounts Modal
            let av_rect = Rect::from_center_size(pos2(rect.right() - 28.0, cy), vec2(34.0, 34.0));
            ui.painter().circle_filled(av_rect.center(), 17.0, p.accent);
            ui.painter().text(av_rect.center(), Align2::CENTER_CENTER, app.avatar_initial(), font_bold(14.0), Color32::BLACK);
            if ui.interact(av_rect, Id::new("sp_top_avatar"), Sense::click()).clicked() {
                app.profile_modal_open = true;
            }
        });

    // Spotify Desktop Left Rounded Library Sidebar (264px inside #000000 gutter)
    egui::SidePanel::left("sp_desktop_sidebar")
        .exact_width(268.0)
        .resizable(false)
        .frame(egui::Frame::NONE.fill(Color32::BLACK))
        .show(ctx, |ui| {
            let outer = ui.max_rect();
            let card = Rect::from_min_max(pos2(outer.left() + 8.0, outer.top()), pos2(outer.right() - 4.0, outer.bottom() - 8.0));
            ui.painter().rect_filled(card, CornerRadius::same(8), p.bg);

            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(card), |ui| {
                vspace(ui, 16.0);
                ui.horizontal(|ui| {
                    ui.allocate_exact_size(vec2(16.0, 28.0), Sense::hover());
                    paint_icon(ui.painter(), pos2(card.left() + 24.0, card.top() + 30.0), 18.0, Icon::LibraryFilled, p.text_secondary);
                    ui.allocate_exact_size(vec2(22.0, 1.0), Sense::hover());
                    ui.label(egui::RichText::new("Bibliothek").font(font_bold(15.0)).color(p.text_secondary));
                });
                vspace(ui, 12.0);

                ScrollArea::vertical()
                    .id_salt("sp_sidebar_list")
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        let w = card.width();
                        // Pinned Liked Songs row
                        let all_t = app.all_tracks_cloned();
                        if !all_t.is_empty() {
                            let (r, resp) = ui.allocate_exact_size(vec2(w, 60.0), Sense::click());
                            let art_r = Rect::from_min_size(pos2(r.left() + 10.0, r.top() + 6.0), vec2(48.0, 48.0));
                            paint_liked_songs_art(ui.painter(), art_r, 4);
                            paint_single_line_ellipsis(ui.painter(), pos2(art_r.right() + 10.0, r.top() + 13.0), w - 78.0, "Lieblingssongs", font_semibold(14.0), Color32::WHITE);
                            paint_single_line_ellipsis(ui.painter(), pos2(art_r.right() + 10.0, r.top() + 33.0), w - 78.0, &format!("Playlist · {} Titel", all_t.len()), font_regular(12.0), p.text_secondary);
                            if resp.clicked() {
                                if let Some(first) = all_t.first().cloned() {
                                    app.play_any_track(first, all_t);
                                }
                            }
                        }

                        // Synced playlists
                        let playlists = app.all_playlists_cloned();
                        for (idx, pl) in playlists.iter().enumerate() {
                            let active = app.open_playlist_index == Some(idx);
                            let (r, resp) = ui.allocate_exact_size(vec2(w, 60.0), Sense::click());
                            if active || resp.hovered() {
                                ui.painter().rect_filled(r.shrink2(vec2(6.0, 2.0)), CornerRadius::same(6), p.surface_1);
                            }
                            let art_r = Rect::from_min_size(pos2(r.left() + 10.0, r.top() + 6.0), vec2(48.0, 48.0));
                            let cover = app.playlist_cover_url(&pl.id.opaque_id);
                            let art = app.artwork.get_or_fetch(cover.as_deref(), app.rt.as_ref());
                            paint_cover_art(ui.painter(), art_r, 4, art.as_ref(), &pl.name);
                            paint_single_line_ellipsis(ui.painter(), pos2(art_r.right() + 10.0, r.top() + 13.0), w - 78.0, &pl.name, font_medium(14.0), if active { p.accent } else { Color32::WHITE });
                            paint_single_line_ellipsis(ui.painter(), pos2(art_r.right() + 10.0, r.top() + 33.0), w - 78.0, "Playlist", font_regular(12.0), p.text_secondary);
                            if resp.clicked() {
                                app.open_playlist_by_index(idx);
                            }
                        }

                        // Live Radio shortcut in sidebar
                        vspace(ui, 8.0);
                        for st in app.stations.clone().iter().take(4) {
                            let (r, resp) = ui.allocate_exact_size(vec2(w, 52.0), Sense::click());
                            if resp.hovered() {
                                ui.painter().rect_filled(r.shrink2(vec2(6.0, 2.0)), CornerRadius::same(6), p.surface_1);
                            }
                            let art_r = Rect::from_min_size(pos2(r.left() + 10.0, r.top() + 6.0), vec2(40.0, 40.0));
                            paint_cover_art(ui.painter(), art_r, 4, None, &st.name);
                            paint_icon(ui.painter(), art_r.center(), 16.0, Icon::Radio, Color32::WHITE);
                            paint_single_line_ellipsis(ui.painter(), pos2(art_r.right() + 10.0, r.top() + 10.0), w - 70.0, &st.name, font_medium(13.0), Color32::WHITE);
                            paint_single_line_ellipsis(ui.painter(), pos2(art_r.right() + 10.0, r.top() + 28.0), w - 70.0, "Live Radio", font_regular(11.5), p.text_secondary);
                            if resp.clicked() {
                                app.play_radio_station(st.clone());
                            }
                        }
                    });
            });
        });

    // Spotify Desktop Main Rounded Stage (#121212 inside #000000 gutter)
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(Color32::BLACK))
        .show(ctx, |ui| {
            let outer = ui.max_rect();
            let stage = Rect::from_min_max(pos2(outer.left() + 4.0, outer.top()), pos2(outer.right() - 8.0, outer.bottom() - 8.0));
            ui.painter().rect_filled(stage, CornerRadius::same(8), p.bg);

            // Subtle ambient top wash inside Spotify stage
            let dom = app.ambient_dominant_color();
            let wash = Rect::from_min_max(stage.left_top(), pos2(stage.right(), stage.top() + 220.0));
            paint_vertical_gradient_2(ui.painter(), wash, blend_color(p.bg, dom, 0.28), p.bg);

            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(stage), |ui| {
                if let Some(pl_idx) = app.open_playlist_index {
                    render_desktop_playlist_detail(app, ui, p, pl_idx);
                } else {
                    ScrollArea::vertical()
                        .id_salt("sp_stage_scroll")
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show(ui, |ui| {
                            let w = stage.width();
                            vspace(ui, 16.0);
                            if app.nav_tab == DesktopNavTab::Search {
                                render_desktop_search_view(app, ui, p, w);
                            } else {
                                render_spotify_stage_home(app, ui, p, w);
                            }
                            vspace(ui, 28.0);
                        });
                }
            });
        });
}

fn render_spotify_stage_home(app: &mut NativeMusicPlayerApp, ui: &mut Ui, p: LookPalette, w: f32) {
    // Filter pills
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(24.0, 1.0), Sense::hover());
        for (idx, lbl) in ["Alle", "Musik", "Playlists", "Lokal", "Radio"].iter().enumerate() {
            if filter_chip(ui, lbl, app.home_filter_idx == idx, ChipStyle::Spotify, p.accent).clicked() {
                app.home_filter_idx = idx;
            }
            ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
        }
    });
    vspace(ui, 20.0);

    if !app.has_any_cloud_account() && app.home_filter_idx == 0 {
        render_desktop_connect_banner(app, ui, p, w);
        vspace(ui, 20.0);
    }

    // Responsive 2-col or 3-col Spotify Shortcut Grid (56px tall, #282828, flush-left art)
    let shortcuts = app.build_shortcuts();
    if !shortcuts.is_empty() && app.home_filter_idx != 4 {
        let cols = if w > 820.0 { 3 } else { 2 };
        let gap = 10.0;
        let tile_w = ((w - 48.0 - gap * (cols as f32 - 1.0)) / cols as f32).max(160.0);
        let tile_h = 56.0;
        for row in shortcuts.chunks(cols) {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(24.0, tile_h), Sense::hover());
                for (ci, item) in row.iter().enumerate() {
                    let (rect, resp) = ui.allocate_exact_size(vec2(tile_w, tile_h), Sense::click());
                    if ui.is_rect_visible(rect) {
                        let fill = if resp.hovered() { p.surface_3 } else { p.surface_2 };
                        ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
                        let art_r = Rect::from_min_size(rect.left_top(), vec2(tile_h, tile_h));
                        if item.is_liked_tile {
                            paint_liked_songs_art(ui.painter(), art_r, 4);
                        } else {
                            let art = app.artwork.get_or_fetch(item.cover_url.as_deref(), app.rt.as_ref());
                            paint_cover_art(ui.painter(), art_r, 4, art.as_ref(), &item.title);
                        }
                        let tr = Rect::from_min_max(pos2(art_r.right() + 12.0, rect.top() + 6.0), pos2(rect.right() - 10.0, rect.bottom() - 6.0));
                        paint_two_line_text(ui.painter(), tr, &item.title, font_bold(13.5), Color32::WHITE);
                    }
                    if resp.clicked() {
                        app.activate_shortcut(item);
                    }
                    if ci + 1 < row.len() {
                        ui.allocate_exact_size(vec2(gap, tile_h), Sense::hover());
                    }
                }
            });
            vspace(ui, gap);
        }
        vspace(ui, 24.0);
    }

    // Horizontal Carousels: Playlists, Tracks, Live Radio
    render_desktop_playlists_carousel(app, ui, p, "Deine Playlists", 4);
    render_desktop_tracks_carousel(app, ui, p, if app.home_filter_idx == 3 { "Auf diesem PC" } else { "Weiterhören" }, 4);
    if app.home_filter_idx == 0 || app.home_filter_idx == 4 {
        render_desktop_radio_carousel(app, ui, p);
    }
}

// ============================================================================
// 3. LOOK B — YOUTUBE MUSIC DESKTOP REFERENCE (#030303 OLED + Ambient Wash +
//             Slim Left Rail + Glass Mood Chips + Speed Dial + 4-Row Quick Picks)
// ============================================================================

fn render_ytmusic_desktop(app: &mut NativeMusicPlayerApp, ctx: &egui::Context, p: LookPalette) {
    // Top Bar (#030303)
    egui::TopBottomPanel::top("ytm_desktop_top")
        .exact_height(62.0)
        .frame(egui::Frame::NONE.fill(p.bg))
        .show(ctx, |ui| {
            let rect = ui.max_rect();
            let cy = rect.center().y;
            let c = pos2(rect.left() + 30.0, cy);
            ui.painter().circle_filled(c, 13.0, Color32::from_rgb(0xFF, 0x00, 0x33));
            ui.painter().circle_stroke(c, 9.0, Stroke::new(1.2_f32, Color32::WHITE));
            paint_icon(ui.painter(), pos2(c.x + 1.0, cy), 9.0, Icon::Play, Color32::WHITE);
            ui.painter().text(pos2(c.x + 20.0, cy), Align2::LEFT_CENTER, "Music", font_bold(20.0), Color32::WHITE);

            // YT Music Dark Translucent Search Box
            let sw = (rect.width() * 0.42).clamp(240.0, 480.0);
            let sr = Rect::from_min_size(pos2(220.0, cy - 20.0), vec2(sw, 40.0));
            ui.painter().rect(
                sr,
                CornerRadius::same(8),
                Color32::from_rgba_unmultiplied(255, 255, 255, 22),
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 28)),
                StrokeKind::Inside,
            );
            paint_icon(ui.painter(), pos2(sr.left() + 18.0, cy), 16.0, Icon::Search, p.text_secondary);
            let edit_r = Rect::from_min_max(pos2(sr.left() + 36.0, sr.top() + 7.0), pos2(sr.right() - 16.0, sr.bottom() - 7.0));
            let mut do_search = false;
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(edit_r), |ui| {
                let resp = ui.add(
                    TextEdit::singleline(&mut app.search_query)
                        .frame(false)
                        .font(font_regular(14.0))
                        .text_color(Color32::WHITE)
                        .hint_text(
                            egui::RichText::new("Songs, Alben, Künstler, Playlists suchen")
                                .font(font_regular(14.0))
                                .color(p.text_secondary),
                        )
                        .desired_width(edit_r.width()),
                );
                if resp.gained_focus() || resp.changed() {
                    app.nav_tab = DesktopNavTab::Search;
                    app.open_playlist_index = None;
                }
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    do_search = true;
                }
            });
            if do_search {
                app.run_unified_search();
            }

            // Right Avatar
            let av_r = Rect::from_center_size(pos2(rect.right() - 28.0, cy), vec2(32.0, 32.0));
            ui.painter().circle_filled(av_r.center(), 16.0, Color32::from_rgb(0x7E, 0x57, 0xC2));
            ui.painter().text(av_r.center(), Align2::CENTER_CENTER, app.avatar_initial(), font_bold(13.5), Color32::WHITE);
            if ui.interact(av_r, Id::new("ytm_top_avatar"), Sense::click()).clicked() {
                app.profile_modal_open = true;
            }
        });

    // Left Navigation Rail (#030303, 210px)
    egui::SidePanel::left("ytm_desktop_rail")
        .exact_width(210.0)
        .resizable(false)
        .frame(egui::Frame::NONE.fill(p.bg))
        .show(ctx, |ui| {
            let w = ui.available_width();
            vspace(ui, 8.0);
            for (tab, label, icon) in [
                (DesktopNavTab::Home, "Start", Icon::HomeFilled),
                (DesktopNavTab::Search, "Entdecken", Icon::Explore),
                (DesktopNavTab::Library, "Mediathek", Icon::LibraryFilled),
            ] {
                let active = app.nav_tab == tab && app.open_playlist_index.is_none();
                let (r, resp) = ui.allocate_exact_size(vec2(w, 46.0), Sense::click());
                if active || resp.hovered() {
                    ui.painter().rect_filled(r.shrink2(vec2(10.0, 2.0)), CornerRadius::same(8), Color32::from_rgba_unmultiplied(255, 255, 255, if active { 24 } else { 12 }));
                }
                paint_icon(ui.painter(), pos2(r.left() + 28.0, r.center().y), 19.0, icon, if active { Color32::WHITE } else { p.text_secondary });
                ui.painter().text(pos2(r.left() + 52.0, r.center().y), Align2::LEFT_CENTER, label, if active { font_semibold(14.5) } else { font_medium(14.5) }, if active { Color32::WHITE } else { p.text_secondary });
                if resp.clicked() {
                    app.nav_tab = tab;
                    app.open_playlist_index = None;
                }
            }

            vspace(ui, 16.0);
            let div = Rect::from_min_size(pos2(16.0, ui.cursor().top()), vec2(w - 32.0, 1.0));
            ui.painter().rect_filled(div, CornerRadius::ZERO, p.divider);
            vspace(ui, 14.0);

            ScrollArea::vertical()
                .id_salt("ytm_rail_playlists")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    for (idx, pl) in app.all_playlists_cloned().iter().enumerate() {
                        let active = app.open_playlist_index == Some(idx);
                        let (r, resp) = ui.allocate_exact_size(vec2(w, 42.0), Sense::click());
                        if active || resp.hovered() {
                            ui.painter().rect_filled(r.shrink2(vec2(10.0, 1.0)), CornerRadius::same(8), Color32::from_rgba_unmultiplied(255, 255, 255, 16));
                        }
                        paint_single_line_ellipsis(ui.painter(), pos2(r.left() + 20.0, r.top() + 12.0), w - 34.0, &pl.name, font_medium(13.5), if active { Color32::WHITE } else { p.text_secondary });
                        if resp.clicked() {
                            app.open_playlist_by_index(idx);
                        }
                    }
                });
        });

    // Main OLED Stage with Ambient Wash
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(p.bg))
        .show(ctx, |ui| {
            let full = ui.max_rect();
            let dom = app.ambient_dominant_color();
            let wash = Rect::from_min_max(full.left_top(), pos2(full.right(), full.top() + 300.0));
            paint_vertical_gradient_3(ui.painter(), wash, blend_color(p.bg, dom, 0.34), blend_color(p.bg, dom, 0.12), 0.55, p.bg);

            if let Some(pl_idx) = app.open_playlist_index {
                render_desktop_playlist_detail(app, ui, p, pl_idx);
            } else {
                ScrollArea::vertical()
                    .id_salt("ytm_stage_scroll")
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        let w = full.width();
                        vspace(ui, 14.0);
                        match app.nav_tab {
                            DesktopNavTab::Search => render_desktop_search_view(app, ui, p, w),
                            DesktopNavTab::Library => {
                                render_desktop_playlists_carousel(app, ui, p, "Deine Playlists", 8);
                                render_desktop_tracks_table(app, ui, p, w, &app.all_tracks_cloned(), false);
                            }
                            DesktopNavTab::Home => render_ytm_stage_home(app, ui, p, w),
                        }
                        vspace(ui, 28.0);
                    });
            }
        });
}

fn render_ytm_stage_home(app: &mut NativeMusicPlayerApp, ui: &mut Ui, p: LookPalette, w: f32) {
    // Glassmorphic Mood Chips
    let moods = ["Alle", "Energie", "Fokus", "Entspannen", "Workout", "Playlists", "Lokal"];
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(24.0, 1.0), Sense::hover());
        for (idx, lbl) in moods.iter().enumerate() {
            if filter_chip(ui, lbl, app.ytm_mood_idx == idx, ChipStyle::YtGlass, Color32::WHITE).clicked() {
                app.ytm_mood_idx = idx;
            }
            ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
        }
    });
    vspace(ui, 22.0);

    if !app.has_any_cloud_account() {
        render_desktop_connect_banner(app, ui, p, w);
        vspace(ui, 22.0);
    }

    // 4-Row Horizontally-Paged Quick Picks (authentic YTM Desktop shelf!)
    let qp = app.build_ytm_quick_picks();
    if !qp.is_empty() {
        ui.horizontal(|ui| {
            ui.allocate_exact_size(vec2(24.0, 1.0), Sense::hover());
            ui.vertical(|ui| {
                ui.label(egui::RichText::new("RADIO VON EINEM SONG STARTEN").font(font_medium(11.0)).color(p.text_secondary));
                ui.label(egui::RichText::new("Quick Picks").font(font_bold(24.0)).color(Color32::WHITE));
            });
            ui.allocate_exact_size(vec2((w - 280.0).max(20.0), 1.0), Sense::hover());
            if small_pill_button(
                ui,
                "Alle abspielen",
                Color32::TRANSPARENT,
                Color32::WHITE,
                Some(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 55))),
            )
            .clicked()
            {
                if let Some(first) = qp.first().cloned() {
                    app.play_any_track(first, qp.clone());
                }
            }
        });
        vspace(ui, 12.0);

        let col_w = 340.0;
        ScrollArea::horizontal()
            .id_salt("ytm_desktop_qp")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.allocate_exact_size(vec2(24.0, 1.0), Sense::hover());
                    for col in qp.chunks(4) {
                        ui.allocate_ui(vec2(col_w, 4.0 * 60.0), |ui| {
                            ui.vertical(|ui| {
                                for track in col {
                                    render_desktop_track_row(app, ui, p, col_w, 58.0, 48.0, track, &qp, false);
                                }
                            });
                        });
                        ui.allocate_exact_size(vec2(18.0, 1.0), Sense::hover());
                    }
                    ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
                });
            });
        vspace(ui, 26.0);
    }

    // Speed Dial Square Grid (overlaid title on dark scrim!)
    let sd = app.build_ytm_speed_dial();
    if !sd.is_empty() {
        ui.horizontal(|ui| {
            ui.allocate_exact_size(vec2(24.0, 1.0), Sense::hover());
            ui.label(egui::RichText::new("Schnellauswahl").font(font_bold(22.0)).color(Color32::WHITE));
        });
        vspace(ui, 12.0);
        ScrollArea::horizontal()
            .id_salt("ytm_desktop_sd")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.allocate_exact_size(vec2(24.0, 1.0), Sense::hover());
                    for track in sd.iter().take(12) {
                        let s = 148.0;
                        let (r, resp) = ui.allocate_exact_size(vec2(s, s), Sense::click());
                        if ui.is_rect_visible(r) {
                            let cover = crate::app::track_artwork_url(track);
                            let art = app.artwork.get_or_fetch(cover.as_deref(), app.rt.as_ref());
                            paint_cover_art(ui.painter(), r, 8, art.as_ref(), &track.title);
                            let scrim = Rect::from_min_max(pos2(r.left(), r.bottom() - 56.0), r.right_bottom());
                            paint_vertical_gradient_2(ui.painter(), scrim, Color32::TRANSPARENT, Color32::from_rgba_unmultiplied(0, 0, 0, 215));
                            paint_single_line_ellipsis(ui.painter(), pos2(r.left() + 8.0, r.bottom() - 24.0), s - 16.0, &track.title, font_semibold(12.5), Color32::WHITE);
                        }
                        if resp.clicked() {
                            app.play_any_track(track.clone(), sd.clone());
                        }
                        ui.allocate_exact_size(vec2(12.0, 1.0), Sense::hover());
                    }
                    ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
                });
            });
        vspace(ui, 26.0);
    }

    render_desktop_playlists_carousel(app, ui, p, "Deine Playlists", 8);
    render_desktop_radio_carousel(app, ui, p);
}

// ============================================================================
// 4. LOOK C — VLC DESKTOP CLASSIC REFERENCE (#1E1E1E Toolbar, #FF8800 Tabs,
//             Dense Utilitarian Track Table with JetBrains Mono Duration & Codec)
// ============================================================================

fn render_vlc_desktop(app: &mut NativeMusicPlayerApp, ctx: &egui::Context, p: LookPalette) {
    // VLC Top Toolbar + Orange Underline Tabs
    egui::TopBottomPanel::top("vlc_desktop_top")
        .exact_height(56.0)
        .frame(egui::Frame::NONE.fill(p.surface_1))
        .show(ctx, |ui| {
            let rect = ui.max_rect();
            let cy = rect.center().y;
            paint_icon(ui.painter(), pos2(26.0, cy), 22.0, Icon::VlcCone, p.accent);
            ui.painter().text(pos2(46.0, cy), Align2::LEFT_CENTER, "VLC Audio", font_bold(18.0), Color32::WHITE);

            // Tabs
            let tabs = [
                (VlcSubTab::Tracks, "TITEL"),
                (VlcSubTab::Playlists, "PLAYLISTS"),
                (VlcSubTab::Radio, "RADIO"),
                (VlcSubTab::Local, "LOKAL"),
            ];
            let mut tx = 166.0;
            for (sub, lbl) in tabs {
                let active = app.vlc_sub_tab == sub && app.nav_tab != DesktopNavTab::Search;
                let r = Rect::from_min_size(pos2(tx, rect.top()), vec2(88.0, rect.height()));
                ui.painter().text(r.center(), Align2::CENTER_CENTER, lbl, if active { font_bold(12.5) } else { font_medium(12.5) }, if active { p.accent } else { p.text_secondary });
                if active {
                    ui.painter().rect_filled(Rect::from_min_max(pos2(r.left() + 8.0, r.bottom() - 2.5), pos2(r.right() - 8.0, r.bottom())), CornerRadius::ZERO, p.accent);
                }
                if ui.interact(r, Id::new(("vlc_d_tab", lbl)), Sense::click()).clicked() {
                    app.vlc_sub_tab = sub;
                    app.nav_tab = DesktopNavTab::Home;
                    app.open_playlist_index = None;
                }
                tx += 92.0;
            }

            // Right: Compact Search + Shuffle FAB pill + Avatar
            let shuf_r = Rect::from_center_size(pos2(rect.right() - 96.0, cy), vec2(96.0, 32.0));
            ui.painter().rect_filled(shuf_r, CornerRadius::same(16), p.accent);
            ui.painter().text(shuf_r.center(), Align2::CENTER_CENTER, "Shuffle", font_bold(12.5), p.on_accent);
            if ui.interact(shuf_r, Id::new("vlc_d_shuf"), Sense::click()).clicked() {
                app.play_shuffle_all();
            }

            let av_r = Rect::from_center_size(pos2(rect.right() - 28.0, cy), vec2(30.0, 30.0));
            ui.painter().circle_filled(av_r.center(), 15.0, p.accent);
            ui.painter().text(av_r.center(), Align2::CENTER_CENTER, app.avatar_initial(), font_bold(13.0), p.on_accent);
            if ui.interact(av_r, Id::new("vlc_d_avatar"), Sense::click()).clicked() {
                app.profile_modal_open = true;
            }
        });

    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(p.bg))
        .show(ctx, |ui| {
            let w = ui.available_width();
            if let Some(pl_idx) = app.open_playlist_index {
                render_desktop_playlist_detail(app, ui, p, pl_idx);
            } else {
                ScrollArea::vertical()
                    .id_salt("vlc_table_scroll")
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        match app.vlc_sub_tab {
                            VlcSubTab::Tracks => {
                                let tracks = app.all_tracks_cloned();
                                if tracks.is_empty() {
                                    vspace(ui, 24.0);
                                    render_desktop_connect_banner(app, ui, p, w);
                                } else {
                                    render_desktop_tracks_table(app, ui, p, w, &tracks, true);
                                }
                            }
                            VlcSubTab::Playlists => {
                                vspace(ui, 14.0);
                                render_desktop_playlists_carousel(app, ui, p, "Playlists", 4);
                            }
                            VlcSubTab::Radio => {
                                vspace(ui, 10.0);
                                for st in app.stations.clone() {
                                    let (r, resp) = ui.allocate_exact_size(vec2(w, 48.0), Sense::click());
                                    if resp.hovered() {
                                        ui.painter().rect_filled(r, CornerRadius::ZERO, p.surface_1);
                                    }
                                    paint_icon(ui.painter(), pos2(28.0, r.center().y), 16.0, Icon::Radio, p.accent);
                                    paint_single_line_ellipsis(ui.painter(), pos2(52.0, r.top() + 14.0), w * 0.4, &st.name, font_medium(14.0), Color32::WHITE);
                                    paint_single_line_ellipsis(ui.painter(), pos2(w * 0.48, r.top() + 14.0), w * 0.3, &st.genre, font_regular(13.0), p.text_secondary);
                                    ui.painter().text(pos2(w - 20.0, r.center().y), Align2::RIGHT_CENTER, &st.bitrate, font_mono(12.0), p.accent);
                                    if resp.clicked() {
                                        app.play_radio_station(st);
                                    }
                                }
                            }
                            VlcSubTab::Local => {
                                let tracks = app.local_tracks.clone();
                                if tracks.is_empty() {
                                    vspace(ui, 24.0);
                                    ui.horizontal(|ui| {
                                        ui.allocate_exact_size(vec2(24.0, 1.0), Sense::hover());
                                        if pill_action_button(ui, 260.0, 44.0, "PC-Musikordner scannen", p.accent, p.on_accent, None).clicked() {
                                            app.scan_local_music();
                                        }
                                    });
                                } else {
                                    render_desktop_tracks_table(app, ui, p, w, &tracks, true);
                                }
                            }
                        }
                        vspace(ui, 24.0);
                    });
            }
        });
}

// ============================================================================
// 5. SHARED DESKTOP COMPONENTS (Carousels, Track Tables, Playlist Detail, Search)
// ============================================================================

fn render_desktop_connect_banner(app: &mut NativeMusicPlayerApp, ui: &mut Ui, p: LookPalette, w: f32) {
    let bw = (w - 48.0).max(280.0);
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(24.0, 1.0), Sense::hover());
        let (r, _) = ui.allocate_exact_size(vec2(bw, 70.0), Sense::hover());
        ui.painter().rect_filled(r, CornerRadius::same(10), p.surface_1);
        ui.painter().text(pos2(r.left() + 18.0, r.center().y - 9.0), Align2::LEFT_CENTER, "Konto mit 1 Klick verbinden", font_semibold(15.0), Color32::WHITE);
        ui.painter().text(pos2(r.left() + 18.0, r.center().y + 11.0), Align2::LEFT_CENTER, "Deine Playlists, Quick Picks und Favoriten laden direkt.", font_regular(12.5), p.text_secondary);

        let btn_box = Rect::from_min_max(pos2(r.right() - 330.0, r.top() + 18.0), pos2(r.right() - 16.0, r.bottom() - 18.0));
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(btn_box), |ui| {
            ui.horizontal(|ui| {
                if small_pill_button(ui, "YouTube Music", Color32::WHITE, Color32::BLACK, None).clicked() {
                    app.start_youtube_one_click_login();
                }
                ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                if small_pill_button(ui, "Spotify", Color32::from_rgb(0x1E, 0xD7, 0x60), Color32::BLACK, None).clicked() {
                    app.start_spotify_one_click_login();
                }
                ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                if small_pill_button(ui, "PC-Musik", p.surface_2, Color32::WHITE, None).clicked() {
                    app.scan_local_music();
                }
            });
        });
    });
}

fn render_desktop_playlists_carousel(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    p: LookPalette,
    heading: &str,
    radius: u8,
) {
    let playlists = app.all_playlists_cloned();
    if playlists.is_empty() {
        return;
    }
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(24.0, 1.0), Sense::hover());
        ui.label(egui::RichText::new(heading).font(font_bold(22.0)).color(Color32::WHITE));
    });
    vspace(ui, 12.0);
    ScrollArea::horizontal()
        .id_salt(("d_pl_car", heading))
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(24.0, 1.0), Sense::hover());
                for (idx, pl) in playlists.iter().enumerate() {
                    let cw = 164.0;
                    let ch = 216.0;
                    let (r, resp) = ui.allocate_exact_size(vec2(cw, ch), Sense::click());
                    if ui.is_rect_visible(r) {
                        if resp.hovered() {
                            ui.painter().rect_filled(r.expand(6.0), CornerRadius::same(8), p.surface_1);
                        }
                        let ar = Rect::from_min_size(r.left_top(), vec2(cw, cw));
                        let cover = app.playlist_cover_url(&pl.id.opaque_id);
                        let art = app.artwork.get_or_fetch(cover.as_deref(), app.rt.as_ref());
                        paint_cover_art(ui.painter(), ar, radius, art.as_ref(), &pl.name);
                        paint_single_line_ellipsis(ui.painter(), pos2(r.left(), ar.bottom() + 8.0), cw, &pl.name, font_semibold(14.0), Color32::WHITE);
                        paint_single_line_ellipsis(ui.painter(), pos2(r.left(), ar.bottom() + 28.0), cw, pl.description.as_deref().unwrap_or("Playlist"), font_regular(12.5), p.text_secondary);
                    }
                    if resp.clicked() {
                        app.open_playlist_by_index(idx);
                    }
                    ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
                }
            });
        });
    vspace(ui, 24.0);
}

fn render_desktop_tracks_carousel(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    p: LookPalette,
    heading: &str,
    radius: u8,
) {
    let tracks = app.filtered_home_tracks();
    if tracks.is_empty() {
        return;
    }
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(24.0, 1.0), Sense::hover());
        ui.label(egui::RichText::new(heading).font(font_bold(22.0)).color(Color32::WHITE));
    });
    vspace(ui, 12.0);
    ScrollArea::horizontal()
        .id_salt(("d_tr_car", heading))
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(24.0, 1.0), Sense::hover());
                for track in tracks.iter().take(20) {
                    let cw = 164.0;
                    let ch = 216.0;
                    let (r, resp) = ui.allocate_exact_size(vec2(cw, ch), Sense::click());
                    if ui.is_rect_visible(r) {
                        if resp.hovered() {
                            ui.painter().rect_filled(r.expand(6.0), CornerRadius::same(8), p.surface_1);
                        }
                        let ar = Rect::from_min_size(r.left_top(), vec2(cw, cw));
                        let cover = crate::app::track_artwork_url(track);
                        let art = app.artwork.get_or_fetch(cover.as_deref(), app.rt.as_ref());
                        paint_cover_art(ui.painter(), ar, radius, art.as_ref(), &track.title);
                        let active = app.is_track_active(track);
                        paint_single_line_ellipsis(ui.painter(), pos2(r.left(), ar.bottom() + 8.0), cw, &track.title, font_semibold(14.0), if active { p.accent } else { Color32::WHITE });
                        paint_single_line_ellipsis(ui.painter(), pos2(r.left(), ar.bottom() + 28.0), cw, &track.artist, font_regular(12.5), p.text_secondary);
                    }
                    if resp.clicked() {
                        app.play_any_track(track.clone(), tracks.clone());
                    }
                    ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
                }
            });
        });
    vspace(ui, 24.0);
}

fn render_desktop_radio_carousel(app: &mut NativeMusicPlayerApp, ui: &mut Ui, p: LookPalette) {
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(24.0, 1.0), Sense::hover());
        ui.label(egui::RichText::new("Live Radio").font(font_bold(22.0)).color(Color32::WHITE));
    });
    vspace(ui, 12.0);
    let stations = app.stations.clone();
    ScrollArea::horizontal()
        .id_salt("d_radio_car")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(24.0, 1.0), Sense::hover());
                for st in &stations {
                    let cw = 152.0;
                    let ch = 204.0;
                    let (r, resp) = ui.allocate_exact_size(vec2(cw, ch), Sense::click());
                    if ui.is_rect_visible(r) {
                        if resp.hovered() {
                            ui.painter().rect_filled(r.expand(6.0), CornerRadius::same(8), p.surface_1);
                        }
                        let ar = Rect::from_min_size(r.left_top(), vec2(cw, cw));
                        paint_cover_art(ui.painter(), ar, 6, None, &st.name);
                        paint_icon(ui.painter(), ar.center(), 36.0, Icon::Radio, Color32::from_rgba_unmultiplied(255, 255, 255, 215));
                        paint_single_line_ellipsis(ui.painter(), pos2(r.left(), ar.bottom() + 8.0), cw, &st.name, font_semibold(13.5), Color32::WHITE);
                        paint_single_line_ellipsis(ui.painter(), pos2(r.left(), ar.bottom() + 28.0), cw, &st.genre, font_regular(12.0), p.text_secondary);
                    }
                    if resp.clicked() {
                        app.play_radio_station(st.clone());
                    }
                    ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
                }
            });
        });
}

fn render_desktop_playlist_detail(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    p: LookPalette,
    pl_idx: usize,
) {
    let Some(pl) = app.all_playlists_cloned().get(pl_idx).cloned() else {
        app.open_playlist_index = None;
        return;
    };
    let w = ui.available_width();
    let tracks = app.active_playlist_tracks.clone();

    ScrollArea::vertical()
        .id_salt("d_pl_detail")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            let hero_r = Rect::from_min_size(ui.cursor().left_top(), vec2(w, 250.0));
            let cover = app.playlist_cover_url(&pl.id.opaque_id);
            let dom = app
                .artwork
                .dominant_for(cover.as_deref())
                .unwrap_or_else(|| crate::theme::fallback_art_colors(&pl.name).0);
            paint_vertical_gradient_2(ui.painter(), hero_r, blend_color(p.bg, dom, 0.48), p.bg);

            vspace(ui, 16.0);
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(16.0, 36.0), Sense::hover());
                if circle_icon_button(ui, 36.0, Color32::from_rgba_unmultiplied(0, 0, 0, 110), Icon::ChevronLeft, 18.0, Color32::WHITE).clicked() {
                    app.open_playlist_index = None;
                }
            });
            vspace(ui, 10.0);

            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(24.0, 180.0), Sense::hover());
                let (ar, _) = ui.allocate_exact_size(vec2(180.0, 180.0), Sense::hover());
                let art = app.artwork.get_or_fetch(cover.as_deref(), app.rt.as_ref());
                paint_cover_art(ui.painter(), ar, 6, art.as_ref(), &pl.name);
                ui.allocate_exact_size(vec2(22.0, 1.0), Sense::hover());
                ui.vertical(|ui| {
                    vspace(ui, 34.0);
                    ui.label(egui::RichText::new("PLAYLIST").font(font_semibold(11.5)).color(Color32::WHITE));
                    vspace(ui, 6.0);
                    ui.label(egui::RichText::new(&pl.name).font(font_bold(32.0)).color(Color32::WHITE));
                    vspace(ui, 12.0);
                    let fab_fill = if app.layout == LayoutMode::Discovery { Color32::WHITE } else { p.accent };
                    let fab_ink = if app.layout == LayoutMode::Discovery { Color32::BLACK } else { p.on_accent };
                    if circle_icon_button(ui, 50.0, fab_fill, Icon::Play, 22.0, fab_ink).clicked() {
                        if let Some(first) = tracks.first().cloned() {
                            app.play_any_track(first, tracks.clone());
                        }
                    }
                });
            });

            vspace(ui, 18.0);
            render_desktop_tracks_table(app, ui, p, w, &tracks, app.layout == LayoutMode::Classic);
            vspace(ui, 24.0);
        });
}

fn render_desktop_tracks_table(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    p: LookPalette,
    w: f32,
    tracks: &[Track],
    dense_vlc: bool,
) {
    let row_h = if dense_vlc { 44.0 } else { 54.0 };
    let art_s = if dense_vlc { 32.0 } else { 40.0 };

    // Subtle column headers
    let (hdr, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
    ui.painter().text(pos2(hdr.left() + 28.0, hdr.center().y), Align2::LEFT_CENTER, "#", font_mono(11.0), p.text_muted);
    ui.painter().text(pos2(hdr.left() + 58.0, hdr.center().y), Align2::LEFT_CENTER, "TITEL", font_semibold(11.0), p.text_muted);
    if w > 640.0 {
        ui.painter().text(pos2(hdr.left() + w * 0.54, hdr.center().y), Align2::LEFT_CENTER, "ALBUM", font_semibold(11.0), p.text_muted);
    }
    ui.painter().text(pos2(hdr.right() - 28.0, hdr.center().y), Align2::RIGHT_CENTER, "DAUER", font_semibold(11.0), p.text_muted);

    for (idx, track) in tracks.iter().enumerate() {
        let (r, resp) = ui.allocate_exact_size(vec2(w, row_h), Sense::click());
        if ui.is_rect_visible(r) {
            if resp.hovered() {
                ui.painter().rect_filled(r.shrink2(vec2(12.0, 1.0)), CornerRadius::same(4), p.surface_1);
            }
            let active = app.is_track_active(track);
            ui.painter().text(
                pos2(r.left() + 28.0, r.center().y),
                Align2::LEFT_CENTER,
                format!("{}", idx + 1),
                font_mono(12.0),
                if active { p.accent } else { p.text_muted },
            );

            let ar = Rect::from_min_size(pos2(r.left() + 56.0, r.center().y - art_s * 0.5), vec2(art_s, art_s));
            let cover = crate::app::track_artwork_url(track);
            let art = app.artwork.get_or_fetch(cover.as_deref(), app.rt.as_ref());
            paint_cover_art(ui.painter(), ar, 3, art.as_ref(), &track.title);

            let title_x = ar.right() + 12.0;
            let title_w = if w > 640.0 { (w * 0.54 - title_x - 16.0).max(120.0) } else { (w - title_x - 110.0).max(120.0) };
            let title_col = if active {
                if app.layout == LayoutMode::Discovery { Color32::WHITE } else { p.accent }
            } else {
                Color32::WHITE
            };
            paint_single_line_ellipsis(ui.painter(), pos2(title_x, r.top() + row_h * 0.16), title_w, &track.title, font_medium(14.0), title_col);
            paint_single_line_ellipsis(ui.painter(), pos2(title_x, r.top() + row_h * 0.54), title_w, &track.artist, font_regular(12.0), p.text_secondary);

            if w > 640.0 {
                let alb_w = (w * 0.28).max(80.0);
                paint_single_line_ellipsis(ui.painter(), pos2(r.left() + w * 0.54, r.center().y - 7.0), alb_w, &track.album, font_regular(12.5), p.text_secondary);
            }

            let dur = if track.duration_ms > 0 { format_duration_ms(track.duration_ms) } else { "--:--".to_string() };
            ui.painter().text(pos2(r.right() - 28.0, r.center().y), Align2::RIGHT_CENTER, dur, font_mono_medium(12.0), p.text_secondary);

            if dense_vlc {
                let badge = match track.id.provider {
                    ProviderId::YouTubeMusic => "YTM",
                    ProviderId::Spotify => "SPOT",
                    ProviderId::Local => track.codec.as_deref().unwrap_or("PCM"),
                    _ => "AUDIO",
                };
                ui.painter().text(pos2(r.right() - 88.0, r.center().y), Align2::RIGHT_CENTER, badge, font_mono(10.5), p.accent);
            }
        }
        if resp.clicked() {
            app.play_any_track(track.clone(), tracks.to_vec());
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_desktop_track_row(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    p: LookPalette,
    w: f32,
    row_h: f32,
    art_s: f32,
    track: &Track,
    queue_ctx: &[Track],
    _show_meta: bool,
) {
    let (r, resp) = ui.allocate_exact_size(vec2(w, row_h), Sense::click());
    if ui.is_rect_visible(r) {
        if resp.hovered() {
            ui.painter().rect_filled(r, CornerRadius::same(6), p.surface_1);
        }
        let ar = Rect::from_min_size(pos2(r.left() + 4.0, r.center().y - art_s * 0.5), vec2(art_s, art_s));
        let cover = crate::app::track_artwork_url(track);
        let art = app.artwork.get_or_fetch(cover.as_deref(), app.rt.as_ref());
        paint_cover_art(ui.painter(), ar, 4, art.as_ref(), &track.title);

        let tx = ar.right() + 12.0;
        let tw = (r.right() - tx - 28.0).max(80.0);
        let active = app.is_track_active(track);
        paint_single_line_ellipsis(ui.painter(), pos2(tx, r.top() + 10.0), tw, &track.title, font_medium(14.0), if active { p.accent } else { Color32::WHITE });
        paint_single_line_ellipsis(ui.painter(), pos2(tx, r.top() + 31.0), tw, &track.artist, font_regular(12.5), p.text_secondary);
    }
    if resp.clicked() {
        app.play_any_track(track.clone(), queue_ctx.to_vec());
    }
}

fn render_desktop_search_view(app: &mut NativeMusicPlayerApp, ui: &mut Ui, p: LookPalette, w: f32) {
    let results = app.filtered_search_tracks();
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(24.0, 1.0), Sense::hover());
        ui.label(egui::RichText::new(if app.search_query.trim().is_empty() { "Entdecken" } else { "Suchergebnisse" }).font(font_bold(24.0)).color(Color32::WHITE));
        if !app.search_query.trim().is_empty() {
            ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
            if small_pill_button(ui, "Online suchen", p.accent, p.on_accent, None).clicked() {
                app.run_unified_search();
            }
        }
    });
    vspace(ui, 16.0);

    if !results.is_empty() {
        render_desktop_tracks_table(app, ui, p, w, &results, app.layout == LayoutMode::Classic);
        return;
    }

    let genres: &[(&str, Color32)] = &[
        ("Pop", Color32::from_rgb(0x8D, 0x67, 0xAB)),
        ("Hip-Hop", Color32::from_rgb(0xBA, 0x5D, 0x07)),
        ("Electronic", Color32::from_rgb(0x1E, 0x32, 0x64)),
        ("Indie & Rock", Color32::from_rgb(0xE8, 0x11, 0x5B)),
        ("Chill & Lo-Fi", Color32::from_rgb(0x14, 0x8A, 0x08)),
        ("Jazz & Klassik", Color32::from_rgb(0x47, 0x7D, 0x95)),
    ];
    let gap = 14.0;
    let cw = ((w - 48.0 - gap * 2.0) / 3.0).max(160.0);
    for row in genres.chunks(3) {
        ui.horizontal(|ui| {
            ui.allocate_exact_size(vec2(24.0, 96.0), Sense::hover());
            for (ci, &(name, col)) in row.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(cw, 96.0), Sense::click());
                ui.painter().rect_filled(r, CornerRadius::same(8), col);
                ui.painter().text(pos2(r.left() + 16.0, r.top() + 24.0), Align2::LEFT_CENTER, name, font_bold(18.0), Color32::WHITE);
                if resp.clicked() {
                    app.search_query = name.to_string();
                    app.run_unified_search();
                }
                if ci + 1 < row.len() {
                    ui.allocate_exact_size(vec2(gap, 96.0), Sense::hover());
                }
            }
        });
        vspace(ui, gap);
    }
}

// ============================================================================
// 6. DOCKED DESKTOP BOTTOM PLAYER BAR (Authentic Spotify / YTM / VLC Transport)
// ============================================================================

fn render_desktop_bottom_bar(app: &mut NativeMusicPlayerApp, ctx: &egui::Context, p: LookPalette, height: f32) {
    let bg = match app.layout {
        LayoutMode::Library => Color32::BLACK,
        LayoutMode::Discovery => Color32::from_rgb(0x21, 0x21, 0x21),
        LayoutMode::Classic => p.surface_1,
    };

    egui::TopBottomPanel::bottom("desktop_player_bar")
        .exact_height(height)
        .frame(egui::Frame::NONE.fill(bg))
        .show(ctx, |ui| {
            let rect = ui.max_rect();
            let (playing, pos_ms, dur_ms) = app.playback_progress();
            let frac = if dur_ms > 0 { (pos_ms as f32 / dur_ms as f32).clamp(0.0, 1.0) } else if playing { 1.0 } else { 0.0 };

            // YT Music & VLC: Top-edge progress scrubber right across the full bar width!
            if matches!(app.layout, LayoutMode::Discovery | LayoutMode::Classic) {
                let bar_col = if app.layout == LayoutMode::Classic { p.accent } else { Color32::from_rgb(0xFF, 0x00, 0x33) };
                let top_strip = Rect::from_min_max(rect.left_top(), pos2(rect.right(), rect.top() + 3.0));
                ui.painter().rect_filled(top_strip, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(255, 255, 255, 35));
                ui.painter().rect_filled(Rect::from_min_max(rect.left_top(), pos2(rect.left() + rect.width() * frac, rect.top() + 3.0)), CornerRadius::ZERO, bar_col);
                let hit = Rect::from_min_max(rect.left_top(), pos2(rect.right(), rect.top() + 12.0));
                let resp = ui.interact(hit, Id::new("bar_top_scrub"), Sense::click_and_drag());
                if (resp.clicked() || resp.dragged()) && dur_ms > 0 {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        let f = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
                        app.seek_to_ms((f * dur_ms as f32) as u64);
                    }
                }
            }

            let cy = rect.center().y;
            let title = app.active_title.clone().unwrap_or_else(|| "Bereit zur Wiedergabe".to_string());
            let sub = app.active_subtitle.clone().unwrap_or_else(|| "Wähle einen Titel oder Live-Radio".to_string());
            let cover = app.active_artwork_uri.clone();

            // LEFT ZONE: Cover + Title + Artist (tap -> Full-Screen Now Playing!)
            let art_s = 52.0;
            let art_r = Rect::from_min_size(pos2(rect.left() + 16.0, cy - art_s * 0.5), vec2(art_s, art_s));
            let art = app.artwork.get_or_fetch(cover.as_deref(), app.rt.as_ref());
            paint_cover_art(ui.painter(), art_r, 4, art.as_ref(), &title);
            let left_text_w = (rect.width() * 0.24).clamp(110.0, 260.0);
            paint_single_line_ellipsis(ui.painter(), pos2(art_r.right() + 12.0, cy - 16.0), left_text_w, &title, font_semibold(13.5), Color32::WHITE);
            paint_single_line_ellipsis(ui.painter(), pos2(art_r.right() + 12.0, cy + 4.0), left_text_w, &sub, font_regular(12.0), p.text_secondary);
            let expand_hit = Rect::from_min_max(art_r.left_top(), pos2(art_r.right() + 12.0 + left_text_w, art_r.bottom()));
            if ui.interact(expand_hit, Id::new("d_bar_expand"), Sense::click()).clicked() && app.active_title.is_some() {
                app.now_playing_open = true;
            }

            // CENTER ZONE: Transport controls (+ Spotify center scrubber)
            let center_x = rect.center().x;
            let btn_y = if app.layout == LayoutMode::Library { cy - 12.0 } else { cy };
            let play_fill = if app.layout == LayoutMode::Classic { p.accent } else { Color32::WHITE };

            let shuf_r = Rect::from_center_size(pos2(center_x - 86.0, btn_y), vec2(32.0, 32.0));
            paint_icon(ui.painter(), shuf_r.center(), 15.0, Icon::Shuffle, if app.shuffle { p.accent } else { p.text_secondary });
            if ui.interact(shuf_r, Id::new("d_shuf"), Sense::click()).clicked() {
                app.toggle_shuffle();
            }

            let prev_r = Rect::from_center_size(pos2(center_x - 46.0, btn_y), vec2(34.0, 34.0));
            paint_icon(ui.painter(), prev_r.center(), 17.0, Icon::Prev, Color32::WHITE);
            if ui.interact(prev_r, Id::new("d_prev"), Sense::click()).clicked() {
                app.prev_track();
            }

            let play_r = Rect::from_center_size(pos2(center_x, btn_y), vec2(36.0, 36.0));
            ui.painter().circle_filled(play_r.center(), 18.0, play_fill);
            paint_icon(ui.painter(), play_r.center(), 16.0, if playing { Icon::Pause } else { Icon::Play }, Color32::BLACK);
            if ui.interact(play_r, Id::new("d_play"), Sense::click()).clicked() {
                app.toggle_play_pause();
            }

            let next_r = Rect::from_center_size(pos2(center_x + 46.0, btn_y), vec2(34.0, 34.0));
            paint_icon(ui.painter(), next_r.center(), 17.0, Icon::Next, Color32::WHITE);
            if ui.interact(next_r, Id::new("d_next"), Sense::click()).clicked() {
                app.next_track();
            }

            let rep_r = Rect::from_center_size(pos2(center_x + 86.0, btn_y), vec2(32.0, 32.0));
            paint_icon(ui.painter(), rep_r.center(), 15.0, Icon::Repeat, if app.repeat_mode != RepeatMode::Off { p.accent } else { p.text_secondary });
            if ui.interact(rep_r, Id::new("d_rep"), Sense::click()).clicked() {
                app.cycle_repeat();
            }

            // Spotify Center Scrubber under transport
            if app.layout == LayoutMode::Library {
                let sw = (rect.width() * 0.36).clamp(180.0, 440.0);
                let sy = cy + 20.0;
                let s_rect = Rect::from_center_size(pos2(center_x, sy), vec2(sw, 4.0));
                ui.painter().rect_filled(s_rect, CornerRadius::same(2), Color32::from_rgb(0x4D, 0x4D, 0x4D));
                ui.painter().rect_filled(Rect::from_min_max(s_rect.left_top(), pos2(s_rect.left() + sw * frac, s_rect.bottom())), CornerRadius::same(2), Color32::WHITE);
                ui.painter().text(pos2(s_rect.left() - 8.0, sy), Align2::RIGHT_CENTER, format_duration_ms(pos_ms), font_mono(10.5), p.text_secondary);
                ui.painter().text(pos2(s_rect.right() + 8.0, sy), Align2::LEFT_CENTER, if dur_ms > 0 { format_duration_ms(dur_ms) } else { "LIVE".to_string() }, font_mono(10.5), p.text_secondary);
                let hit = s_rect.expand2(vec2(0.0, 8.0));
                let resp = ui.interact(hit, Id::new("sp_center_scrub"), Sense::click_and_drag());
                if (resp.clicked() || resp.dragged()) && dur_ms > 0 {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        let f = ((pos.x - s_rect.left()) / sw).clamp(0.0, 1.0);
                        app.seek_to_ms((f * dur_ms as f32) as u64);
                    }
                }
            }

            // RIGHT ZONE: EQ + Volume slider
            let eq_r = Rect::from_center_size(pos2(rect.right() - 148.0, cy), vec2(34.0, 34.0));
            paint_icon(ui.painter(), eq_r.center(), 17.0, Icon::Equalizer, if app.eq_enabled { p.accent } else { p.text_secondary });
            if ui.interact(eq_r, Id::new("d_eq_btn"), Sense::click()).clicked() {
                app.eq_modal_open = true;
            }

            let vol_rect = Rect::from_min_size(pos2(rect.right() - 118.0, cy - 2.0), vec2(96.0, 4.0));
            ui.painter().rect_filled(vol_rect, CornerRadius::same(2), Color32::from_rgb(0x4D, 0x4D, 0x4D));
            ui.painter().rect_filled(Rect::from_min_max(vol_rect.left_top(), pos2(vol_rect.left() + vol_rect.width() * app.volume, vol_rect.bottom())), CornerRadius::same(2), if app.layout == LayoutMode::Classic { p.accent } else { Color32::WHITE });
            let vresp = ui.interact(vol_rect.expand2(vec2(0.0, 10.0)), Id::new("d_vol"), Sense::click_and_drag());
            if vresp.clicked() || vresp.dragged() {
                if let Some(pos) = vresp.interact_pointer_pos() {
                    let nv = ((pos.x - vol_rect.left()) / vol_rect.width()).clamp(0.0, 1.0);
                    app.set_volume(nv);
                }
            }
        });
}

// ============================================================================
// 7. FULL-SCREEN NOW PLAYING, AVATAR LOOK/ACCOUNTS MODAL, 10-BAND EQ MODAL
// ============================================================================

fn render_desktop_now_playing(app: &mut NativeMusicPlayerApp, ctx: &egui::Context, p: LookPalette, screen: Rect) {
    let title = app.active_title.clone().unwrap_or_else(|| "Nichts aktiv".to_string());
    let sub = app.active_subtitle.clone().unwrap_or_default();
    let cover = app.active_artwork_uri.clone();
    let (playing, pos_ms, dur_ms) = app.playback_progress();
    let dom = app.ambient_dominant_color();

    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(p.bg))
        .show(ctx, |ui| {
            let full = ui.max_rect();
            paint_vertical_gradient_3(ui.painter(), full, blend_color(p.bg, dom, 0.52), blend_color(p.bg, dom, 0.20), 0.56, p.bg);

            // Top-left Close chevron
            let close_r = Rect::from_center_size(pos2(36.0, 34.0), vec2(40.0, 40.0));
            paint_icon(ui.painter(), close_r.center(), 20.0, Icon::ChevronDown, Color32::WHITE);
            if ui.interact(close_r, Id::new("d_np_close"), Sense::click()).clicked() {
                app.now_playing_open = false;
            }

            let box_w = 420.0_f32.min(screen.width() - 64.0);
            let art_s = 300.0_f32.min(screen.height() * 0.44);
            let center_rect = Rect::from_center_size(screen.center(), vec2(box_w, art_s + 220.0));

            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(center_rect), |ui| {
                ui.vertical_centered(|ui| {
                    let (ar, _) = ui.allocate_exact_size(vec2(art_s, art_s), Sense::hover());
                    let art = app.artwork.get_or_fetch(cover.as_deref(), app.rt.as_ref());
                    paint_cover_art(ui.painter(), ar, 10, art.as_ref(), &title);

                    vspace(ui, 22.0);
                    ui.label(egui::RichText::new(&title).font(font_bold(24.0)).color(Color32::WHITE));
                    vspace(ui, 4.0);
                    ui.label(egui::RichText::new(&sub).font(font_regular(15.0)).color(Color32::from_rgba_unmultiplied(255, 255, 255, 185)));
                    vspace(ui, 14.0);

                    let frac = if dur_ms > 0 { (pos_ms as f32 / dur_ms as f32).clamp(0.0, 1.0) } else { 0.0 };
                    if let Some(nf) = interactive_scrubber(ui, box_w, frac, Color32::WHITE, Color32::from_rgba_unmultiplied(255, 255, 255, 55)) {
                        if dur_ms > 0 {
                            app.seek_to_ms((nf * dur_ms as f32) as u64);
                        }
                    }

                    vspace(ui, 10.0);
                    ui.horizontal(|ui| {
                        ui.allocate_exact_size(vec2(((box_w - 220.0) * 0.5).max(0.0), 60.0), Sense::hover());
                        if circle_icon_button(ui, 48.0, Color32::TRANSPARENT, Icon::Prev, 24.0, Color32::WHITE).clicked() {
                            app.prev_track();
                        }
                        ui.allocate_exact_size(vec2(24.0, 1.0), Sense::hover());
                        if circle_icon_button(ui, 64.0, Color32::WHITE, if playing { Icon::Pause } else { Icon::Play }, 26.0, Color32::BLACK).clicked() {
                            app.toggle_play_pause();
                        }
                        ui.allocate_exact_size(vec2(24.0, 1.0), Sense::hover());
                        if circle_icon_button(ui, 48.0, Color32::TRANSPARENT, Icon::Next, 24.0, Color32::WHITE).clicked() {
                            app.next_track();
                        }
                    });
                });
            });
        });
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum DesktopAcctAction {
    Connect,
    Sync,
    Disconnect,
}

fn render_profile_modal(app: &mut NativeMusicPlayerApp, ctx: &egui::Context, p: LookPalette, screen: Rect) {
    egui::Area::new(Id::new("d_prof_scrim"))
        .order(Order::Foreground)
        .fixed_pos(screen.left_top())
        .show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(r, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(0, 0, 0, 175));
            if resp.clicked() {
                app.profile_modal_open = false;
            }
        });

    let mw = 480.0_f32.min(screen.width() - 40.0);
    let mh = 510.0_f32.min(screen.height() - 48.0);
    let rect = Rect::from_center_size(screen.center(), vec2(mw, mh));

    egui::Area::new(Id::new("d_prof_modal"))
        .order(Order::Tooltip)
        .fixed_pos(rect.left_top())
        .show(ctx, |ui| {
            ui.painter().rect_filled(rect, CornerRadius::same(16), p.sheet_bg);
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rect), |ui| {
                ScrollArea::vertical()
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        let w = rect.width();
                        vspace(ui, 20.0);
                        ui.horizontal(|ui| {
                            ui.allocate_exact_size(vec2(22.0, 1.0), Sense::hover());
                            ui.label(egui::RichText::new("Look & Konten").font(font_bold(20.0)).color(Color32::WHITE));
                            ui.allocate_exact_size(vec2((w - 200.0).max(20.0), 1.0), Sense::hover());
                            if circle_icon_button(ui, 32.0, p.surface_2, Icon::Close, 13.0, p.text_secondary).clicked() {
                                app.profile_modal_open = false;
                            }
                        });
                        vspace(ui, 16.0);

                        // 3 Visual Schematic Look Cards (Instant Hot-Swap! Also Ctrl+1 / Ctrl+2 / Ctrl+3)
                        let gap = 12.0;
                        let cw = (w - 44.0 - gap * 2.0) / 3.0;
                        ui.horizontal(|ui| {
                            ui.allocate_exact_size(vec2(22.0, 108.0), Sense::hover());
                            let looks = [
                                (LayoutMode::Library, "Spotify", Color32::from_rgb(0x1E, 0xD7, 0x60), Color32::from_rgb(0x12, 0x12, 0x12)),
                                (LayoutMode::Discovery, "YT Music", Color32::from_rgb(0xFF, 0x00, 0x33), Color32::from_rgb(0x03, 0x03, 0x03)),
                                (LayoutMode::Classic, "VLC", Color32::from_rgb(0xFF, 0x88, 0x00), Color32::from_rgb(0x18, 0x18, 0x18)),
                            ];
                            for (i, (mode, lbl, acc, bgp)) in looks.iter().enumerate() {
                                let sel = app.layout == *mode;
                                let (r, resp) = ui.allocate_exact_size(vec2(cw, 106.0), Sense::click());
                                let stroke = if sel {
                                    Stroke::new(2.0_f32, *acc)
                                } else {
                                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 22))
                                };
                                ui.painter().rect(r, CornerRadius::same(12), *bgp, stroke, StrokeKind::Inside);
                                // Mini layout glyph
                                let px = r.left() + 12.0;
                                let pw = r.width() - 24.0;
                                match mode {
                                    LayoutMode::Library => {
                                        ui.painter().rect_filled(Rect::from_min_size(pos2(px, r.top() + 14.0), vec2(pw * 0.28, 52.0)), CornerRadius::same(3), Color32::from_rgb(0x24, 0x24, 0x24));
                                        ui.painter().rect_filled(Rect::from_min_size(pos2(px + pw * 0.34, r.top() + 14.0), vec2(pw * 0.66, 52.0)), CornerRadius::same(3), Color32::from_rgb(0x1C, 0x34, 0x24));
                                    }
                                    LayoutMode::Discovery => {
                                        ui.painter().rect_filled(Rect::from_min_size(pos2(px, r.top() + 14.0), vec2(pw, 22.0)), CornerRadius::same(3), Color32::from_rgba_unmultiplied(0xFF, 0x00, 0x33, 45));
                                        for c in 0..3 {
                                            ui.painter().rect_filled(Rect::from_min_size(pos2(px + c as f32 * (pw / 3.0), r.top() + 42.0), vec2(pw / 3.0 - 4.0, 24.0)), CornerRadius::same(3), Color32::from_rgb(0x28, 0x28, 0x28));
                                        }
                                    }
                                    LayoutMode::Classic => {
                                        for row in 0..4 {
                                            ui.painter().rect_filled(Rect::from_min_size(pos2(px, r.top() + 16.0 + row as f32 * 13.0), vec2(pw, 8.0)), CornerRadius::same(2), Color32::from_rgb(0x2B, 0x2B, 0x2B));
                                        }
                                        ui.painter().rect_filled(Rect::from_min_size(pos2(px, r.top() + 66.0), vec2(pw, 3.0)), CornerRadius::ZERO, *acc);
                                    }
                                }
                                ui.painter().text(pos2(r.center().x, r.bottom() - 16.0), Align2::CENTER_CENTER, *lbl, if sel { font_bold(13.0) } else { font_medium(12.5) }, if sel { Color32::WHITE } else { p.text_secondary });
                                if resp.clicked() {
                                    app.switch_layout(*mode);
                                }
                                if i < 2 {
                                    ui.allocate_exact_size(vec2(gap, 1.0), Sense::hover());
                                }
                            }
                        });

                        vspace(ui, 22.0);
                        ui.horizontal(|ui| {
                            ui.allocate_exact_size(vec2(22.0, 1.0), Sense::hover());
                            ui.label(egui::RichText::new("Musik-Konten (1 Klick)").font(font_semibold(13.0)).color(p.text_secondary));
                        });
                        vspace(ui, 8.0);

                        // YouTube Music
                        let ytm_on = app.ytm_session.is_some();
                        let ytm_sub = if ytm_on {
                            format!("Verbunden · {} Playlists · {} Titel", app.yt_playlists.len(), app.yt_tracks.len() + app.ytm_home.quick_picks.len())
                        } else {
                            "Home, Quick Picks, Playlists & Suche".to_string()
                        };
                        match render_d_acct_row(ui, w, p, "YouTube Music", &ytm_sub, Color32::from_rgb(0xFF, 0x00, 0x33), ytm_on) {
                            Some(DesktopAcctAction::Connect) => app.start_youtube_one_click_login(),
                            Some(DesktopAcctAction::Sync) => app.sync_ytm_everything(),
                            Some(DesktopAcctAction::Disconnect) => app.disconnect_youtube_music(),
                            None => {}
                        }

                        // Spotify
                        let sp_on = !app.spotify_token.trim().is_empty();
                        let sp_sub = if sp_on {
                            format!("Verbunden · {} Playlists · {} Titel", app.spotify_playlists.len(), app.spotify_tracks.len())
                        } else {
                            "Playlists, Lieblingssongs, Suche & Connect".to_string()
                        };
                        match render_d_acct_row(ui, w, p, "Spotify", &sp_sub, Color32::from_rgb(0x1E, 0xD7, 0x60), sp_on) {
                            Some(DesktopAcctAction::Connect) => app.start_spotify_one_click_login(),
                            Some(DesktopAcctAction::Sync) => app.sync_spotify_library(),
                            Some(DesktopAcctAction::Disconnect) => app.disconnect_spotify(),
                            None => {}
                        }

                        // Local PC Music
                        let loc_sub = if !app.local_tracks.is_empty() {
                            format!("{} Titel auf diesem PC", app.local_tracks.len())
                        } else {
                            "FLAC, MP3, OGG, WAV aus dem Musik-Ordner".to_string()
                        };
                        match render_d_acct_row(ui, w, p, "PC-Musik", &loc_sub, Color32::from_rgb(0xFF, 0x88, 0x00), !app.local_tracks.is_empty()) {
                            Some(DesktopAcctAction::Connect | DesktopAcctAction::Sync) => app.scan_local_music(),
                            _ => {}
                        }

                        vspace(ui, 12.0);
                        let (adv_r, adv_resp) = ui.allocate_exact_size(vec2(w, 36.0), Sense::click());
                        ui.painter().text(
                            pos2(22.0, adv_r.center().y),
                            Align2::LEFT_CENTER,
                            if app.show_advanced_auth { "Erweitert ausblenden" } else { "Erweitert (Spotify OAuth Client ID)" },
                            font_medium(12.5),
                            p.text_secondary,
                        );
                        if adv_resp.clicked() {
                            app.show_advanced_auth = !app.show_advanced_auth;
                        }
                        if app.show_advanced_auth {
                            let redirect = app.oauth_redirect_uri();
                            ui.horizontal(|ui| {
                                ui.allocate_exact_size(vec2(22.0, 1.0), Sense::hover());
                                ui.vertical(|ui| {
                                    ui.label(egui::RichText::new(format!("Redirect URI: {redirect}")).font(font_mono(11.0)).color(p.text_secondary));
                                    vspace(ui, 6.0);
                                    if ui.add(TextEdit::singleline(&mut app.spotify_client_id).hint_text("Spotify OAuth Client ID").desired_width(w - 52.0)).changed() {
                                        app.persist_prefs();
                                    }
                                });
                            });
                        }
                        vspace(ui, 18.0);
                    });
            });
        });
}

fn render_d_acct_row(
    ui: &mut Ui,
    w: f32,
    p: LookPalette,
    name: &str,
    sub: &str,
    dot: Color32,
    connected: bool,
) -> Option<DesktopAcctAction> {
    let mut act = None;
    let (r, _) = ui.allocate_exact_size(vec2(w, 58.0), Sense::hover());
    ui.painter().circle_filled(pos2(32.0, r.center().y), 6.0, dot);
    paint_single_line_ellipsis(ui.painter(), pos2(50.0, r.top() + 11.0), w - 180.0, name, font_semibold(14.5), Color32::WHITE);
    paint_single_line_ellipsis(ui.painter(), pos2(50.0, r.top() + 32.0), w - 180.0, sub, font_regular(12.0), p.text_secondary);

    let box_r = Rect::from_min_max(pos2(w - 134.0, r.top() + 14.0), pos2(w - 20.0, r.bottom() - 14.0));
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(box_r), |ui| {
        ui.horizontal(|ui| {
            if !connected {
                if small_pill_button(ui, "Anmelden", Color32::WHITE, Color32::BLACK, None).clicked() {
                    act = Some(DesktopAcctAction::Connect);
                }
            } else {
                if circle_icon_button(ui, 30.0, p.surface_2, Icon::Refresh, 13.0, Color32::WHITE).clicked() {
                    act = Some(DesktopAcctAction::Sync);
                }
                ui.allocate_exact_size(vec2(6.0, 1.0), Sense::hover());
                if small_pill_button(ui, "Trennen", p.surface_2, p.text_secondary, None).clicked() {
                    act = Some(DesktopAcctAction::Disconnect);
                }
            }
        });
    });
    act
}

fn render_eq_modal(app: &mut NativeMusicPlayerApp, ctx: &egui::Context, p: LookPalette, screen: Rect) {
    egui::Area::new(Id::new("d_eq_scrim"))
        .order(Order::Foreground)
        .fixed_pos(screen.left_top())
        .show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(r, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(0, 0, 0, 170));
            if resp.clicked() {
                app.eq_modal_open = false;
            }
        });

    let mw = 460.0_f32.min(screen.width() - 40.0);
    let mh = 500.0_f32.min(screen.height() - 48.0);
    let rect = Rect::from_center_size(screen.center(), vec2(mw, mh));

    egui::Area::new(Id::new("d_eq_modal"))
        .order(Order::Tooltip)
        .fixed_pos(rect.left_top())
        .show(ctx, |ui| {
            ui.painter().rect_filled(rect, CornerRadius::same(16), p.sheet_bg);
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rect), |ui| {
                ScrollArea::vertical()
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        let w = rect.width();
                        vspace(ui, 18.0);
                        ui.horizontal(|ui| {
                            ui.allocate_exact_size(vec2(22.0, 1.0), Sense::hover());
                            ui.label(egui::RichText::new("10-Band Equalizer").font(font_bold(19.0)).color(Color32::WHITE));
                            ui.allocate_exact_size(vec2((w - 260.0).max(20.0), 1.0), Sense::hover());
                            if small_pill_button(ui, if app.eq_enabled { "Aktiv" } else { "Aus" }, if app.eq_enabled { p.accent } else { p.surface_2 }, if app.eq_enabled { p.on_accent } else { Color32::WHITE }, None).clicked() {
                                app.eq_enabled = !app.eq_enabled;
                                app.push_eq_to_audio();
                            }
                        });
                        vspace(ui, 12.0);
                        ui.horizontal(|ui| {
                            ui.allocate_exact_size(vec2(22.0, 1.0), Sense::hover());
                            if small_pill_button(ui, "Flat", p.surface_2, Color32::WHITE, None).clicked() {
                                app.apply_eq_preset([0.0; 10]);
                            }
                            ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                            if small_pill_button(ui, "Bass", p.surface_2, Color32::WHITE, None).clicked() {
                                app.apply_eq_preset([5.0, 4.0, 2.5, 1.0, 0.0, 0.0, 0.5, 1.0, 1.5, 1.0]);
                            }
                            ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                            if small_pill_button(ui, "Studio", p.surface_2, Color32::WHITE, None).clicked() {
                                app.apply_eq_preset([2.5, 1.5, 0.0, 0.0, 0.5, 1.5, 2.0, 2.5, 2.0, 1.5]);
                            }
                        });
                        vspace(ui, 10.0);
                        for (idx, &hz) in EQ_BAND_FREQUENCIES_HZ.iter().enumerate() {
                            let lbl = if hz >= 1000.0 { format!("{:.0} kHz", hz / 1000.0) } else { format!("{hz:.0} Hz") };
                            let frac = ((app.eq_gains_db[idx] - EQ_MIN_GAIN_DB) / (EQ_MAX_GAIN_DB - EQ_MIN_GAIN_DB)).clamp(0.0, 1.0);
                            ui.horizontal(|ui| {
                                ui.allocate_exact_size(vec2(22.0, 34.0), Sense::hover());
                                let (lr, _) = ui.allocate_exact_size(vec2(56.0, 34.0), Sense::hover());
                                ui.painter().text(lr.left_center(), Align2::LEFT_CENTER, lbl, font_mono(11.5), p.text_secondary);
                                let sw = (w - 154.0).max(120.0);
                                if let Some(nf) = interactive_scrubber(ui, sw, frac, p.accent, p.surface_3) {
                                    app.eq_gains_db[idx] = EQ_MIN_GAIN_DB + nf * (EQ_MAX_GAIN_DB - EQ_MIN_GAIN_DB);
                                    app.eq_enabled = true;
                                    app.push_eq_to_audio();
                                }
                                let (vr, _) = ui.allocate_exact_size(vec2(54.0, 34.0), Sense::hover());
                                ui.painter().text(vr.right_center(), Align2::RIGHT_CENTER, format!("{:+.1}", app.eq_gains_db[idx]), font_mono(11.0), Color32::WHITE);
                            });
                        }
                        vspace(ui, 16.0);
                    });
            });
        });
}

fn render_toast(app: &mut NativeMusicPlayerApp, ctx: &egui::Context, screen: Rect, bottom_offset: f32) {
    let Some((msg, at)) = &app.toast else {
        return;
    };
    if at.elapsed().as_secs_f32() > 4.0 {
        app.toast = None;
        return;
    }
    let msg = msg.clone();
    let tw = 360.0_f32.min(screen.width() - 40.0);
    let pos = pos2(screen.center().x - tw * 0.5, screen.bottom() - bottom_offset - 42.0);
    egui::Area::new(Id::new("d_toast"))
        .order(Order::Tooltip)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(tw, 40.0), Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::same(10), Color32::from_rgb(0x28, 0x28, 0x2C));
            paint_single_line_ellipsis(ui.painter(), pos2(r.left() + 14.0, r.top() + 12.0), tw - 28.0, &msg, font_medium(13.0), Color32::WHITE);
        });
    ctx.request_repaint_after(std::time::Duration::from_millis(250));
}
