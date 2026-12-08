//! Three Familiar, Original ZeroLog Mobile Layouts (`Library`, `Discovery`, `Classic`)
//! with Strict Provider Separation, Visible-Only YouTube Player, First-Connect Disclosure,
//! and In-App Privacy & Accounts Sheet.

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, Id, Order, Rect, ScrollArea, Sense, Stroke,
    StrokeKind, TextEdit, Ui,
};
use nmp_audio::{EQ_BAND_FREQUENCIES_HZ, EQ_MAX_GAIN_DB, EQ_MIN_GAIN_DB};
use nmp_core::{LayoutMode, ProviderId, RepeatMode, Track};
use nmp_ui::format_duration_ms;

use crate::connectors::{ActiveWorkspace, ConnectionState, PlaybackDomain};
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
use crate::{open_external_url, ClassicSubTab, MobileMusicApp, MobileNavTab};

pub fn render_mobile_shell(app: &mut MobileMusicApp, ctx: &egui::Context) {
    let p = palette_for_look(app.layout);
    let screen = ctx.screen_rect();
    let top_inset = app.top_inset_dp.clamp(24.0, 56.0);
    let bottom_inset = app.bottom_inset_dp.clamp(12.0, 44.0);

    if app.now_playing_open {
        render_now_playing_sheet(app, ctx, p, screen, top_inset, bottom_inset);
        if app.eq_sheet_open {
            render_eq_bottom_sheet(app, ctx, p, screen, bottom_inset);
        }
        render_snackbar(app, ctx, screen, bottom_inset + 24.0);
        return;
    }

    // Compliance: YouTube embedded player MUST NEVER run hidden when Now Playing is closed
    app.sync_yt_video_surface(false, Rect::NOTHING, ctx.pixels_per_point());

    if app.should_show_welcome() {
        render_welcome_screen(app, ctx, p, screen, top_inset, bottom_inset);
        if app.profile_sheet_open {
            render_profile_sheet(app, ctx, p, screen, bottom_inset);
        }
        if app.privacy_sheet_open {
            render_privacy_sheet(app, ctx, p, screen, bottom_inset);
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

    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(p.bg))
        .show(ctx, |ui| {
            let content_rect = ui.max_rect();

            if app.layout == LayoutMode::Discovery {
                let dom = app.ambient_dominant_color();
                let top_col = blend_color(p.bg, dom, 0.34);
                let mid_col = blend_color(p.bg, dom, 0.12);
                let wash_rect = Rect::from_min_max(
                    content_rect.left_top(),
                    pos2(content_rect.right(), content_rect.top() + 260.0 + top_inset),
                );
                paint_vertical_gradient_3(ui.painter(), wash_rect, top_col, mid_col, 0.55, p.bg);
            }

            if let Some(pl_idx) = app.open_playlist_index {
                render_playlist_detail(app, ui, p, pl_idx, top_inset, bottom_reserved);
            } else {
                match app.layout {
                    LayoutMode::Library => {
                        render_library_layout(app, ui, p, top_inset, bottom_reserved)
                    }
                    LayoutMode::Discovery => {
                        render_discovery_layout(app, ui, p, top_inset, bottom_reserved)
                    }
                    LayoutMode::Classic => {
                        render_classic_layout(app, ui, p, top_inset, bottom_reserved)
                    }
                }
            }
        });

    if app.layout == LayoutMode::Classic
        && app.open_playlist_index.is_none()
        && app.nav_tab == MobileNavTab::Home
    {
        let fab_size = 56.0;
        let fab_rect = Rect::from_min_size(
            pos2(
                screen.right() - 16.0 - fab_size,
                screen.bottom() - bottom_reserved - 16.0 - fab_size,
            ),
            vec2(fab_size, fab_size),
        );
        egui::Area::new(Id::new("classic_shuffle_fab"))
            .order(Order::Middle)
            .fixed_pos(fab_rect.left_top())
            .show(ctx, |ui| {
                let local_rect = Rect::from_min_size(ui.min_rect().left_top(), vec2(fab_size, fab_size));
                if rounded_fab(ui, local_rect, 16, p.accent, Icon::Shuffle, p.on_accent).clicked() {
                    app.play_shuffle_workspace();
                }
            });
    }

    render_bottom_chrome(app, ctx, p, screen, nav_h, mini_h, bottom_inset);

    if app.profile_sheet_open {
        render_profile_sheet(app, ctx, p, screen, bottom_inset);
    }
    if app.privacy_sheet_open {
        render_privacy_sheet(app, ctx, p, screen, bottom_inset);
    }
    if app.eq_sheet_open {
        render_eq_bottom_sheet(app, ctx, p, screen, bottom_inset);
    }
    render_snackbar(app, ctx, screen, bottom_reserved + 12.0);
}

// ============================================================================
// 1. MINIMALIST WELCOME + FIRST-CONNECT DISCLOSURE (Plan §1 & §6)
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
                    vspace(ui, top_inset + 20.0);

                    ui.horizontal(|ui| {
                        ui.allocate_exact_size(vec2(screen.width() - side - 36.0, 36.0), Sense::hover());
                        if avatar_button(ui, 32.0, "Z", p.accent, false).clicked() {
                            app.profile_sheet_open = true;
                        }
                    });

                    vspace(ui, (screen.height() * 0.08).clamp(24.0, 76.0));

                    ui.horizontal(|ui| {
                        ui.allocate_exact_size(vec2(side, 1.0), Sense::hover());
                        ui.vertical(|ui| {
                            let (mark_rect, _) = ui.allocate_exact_size(vec2(52.0, 52.0), Sense::hover());
                            ui.painter().circle_filled(mark_rect.center(), 26.0, p.accent);
                            paint_icon(ui.painter(), mark_rect.center(), 24.0, Icon::MusicNote, p.on_accent);

                            vspace(ui, 20.0);
                            ui.label(
                                egui::RichText::new("ZeroLog Music")
                                    .font(font_bold(30.0))
                                    .color(Color32::WHITE),
                            );
                            vspace(ui, 6.0);
                            ui.allocate_ui(vec2(btn_w, 42.0), |ui| {
                                ui.label(
                                    egui::RichText::new(
                                        "Freier nativer Musikplayer. Verbinde optional dein eigenes Konto oder starte direkt lokal.",
                                    )
                                    .font(font_regular(14.5))
                                    .color(Color32::from_rgb(0xB3, 0xB3, 0xB3)),
                                );
                            });

                            vspace(ui, 26.0);

                            if pill_action_button(
                                ui,
                                btn_w,
                                52.0,
                                "Connect YouTube Music",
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
                                btn_w,
                                52.0,
                                "Connect Spotify",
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

                            vspace(ui, 16.0);

                            // Concise first-connect compliance disclosure (Plan §6)
                            ui.allocate_ui(vec2(btn_w, 72.0), |ui| {
                                ui.label(
                                    egui::RichText::new(
                                        "Unabhängiger Open-Source-Player (MIT), nicht verbunden mit Spotify, Google/YouTube oder VideoLAN. Es gelten die jeweiligen Dienstbedingungen & Abos.",
                                    )
                                    .font(font_regular(11.5))
                                    .color(Color32::from_rgb(0x88, 0x88, 0x8E)),
                                );
                            });

                            ui.horizontal(|ui| {
                                if small_pill_button(ui, "Datenschutz", p.surface_1, p.text_secondary, None).clicked() {
                                    app.privacy_sheet_open = true;
                                }
                                ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                                if small_pill_button(ui, "Spotify Terms", p.surface_1, p.text_secondary, None).clicked() {
                                    open_external_url("https://developer.spotify.com/terms");
                                }
                                ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                                if small_pill_button(ui, "YouTube Terms", p.surface_1, p.text_secondary, None).clicked() {
                                    open_external_url("https://www.youtube.com/t/terms");
                                }
                            });

                            vspace(ui, 18.0);
                            let (skip_rect, skip_resp) =
                                ui.allocate_exact_size(vec2(btn_w, 36.0), Sense::click());
                            ui.painter().text(
                                skip_rect.center(),
                                Align2::CENTER_CENTER,
                                "Ohne Konto starten (Lokal & Live Radio)",
                                font_medium(13.5),
                                Color32::from_rgb(0x9E, 0x9E, 0x9E),
                            );
                            if skip_resp.clicked() {
                                app.dismiss_welcome = true;
                                app.persist_prefs();
                            }
                        });
                    });

                    vspace(ui, bottom_inset + 24.0);
                });
        });
}

// ============================================================================
// 2. STRICT SOURCE WORKSPACE SWITCHER (Zero Mixed Provider Catalogues!)
// ============================================================================

fn render_workspace_switcher(app: &mut MobileMusicApp, ui: &mut Ui, p: LookPalette, style: ChipStyle) {
    ScrollArea::horizontal()
        .id_salt(("ws_switcher", app.layout as u8))
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                for (ws, label) in [
                    (ActiveWorkspace::LocalAndRadio, "Lokal & Radio"),
                    (ActiveWorkspace::Spotify, "Spotify"),
                    (ActiveWorkspace::YouTube, "YouTube"),
                ] {
                    if filter_chip(ui, label, app.workspace == ws, style, p.accent).clicked() {
                        app.switch_workspace(ws);
                    }
                    ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                }
                ui.allocate_exact_size(vec2(12.0, 1.0), Sense::hover());
            });
        });
}

// ============================================================================
// 3. LAYOUT A — LIBRARY (Charcoal, 2x4 Grid, Carousels, Floating Mini-Player)
// ============================================================================

fn render_library_layout(
    app: &mut MobileMusicApp,
    ui: &mut Ui,
    p: LookPalette,
    top_inset: f32,
    bottom_reserved: f32,
) {
    let w = ui.available_width();
    ScrollArea::vertical()
        .id_salt("lib_main_scroll")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            vspace(ui, top_inset + 8.0);
            match app.nav_tab {
                MobileNavTab::Home => render_library_home(app, ui, p, w),
                MobileNavTab::Search => render_search_tab(app, ui, p, w, true),
                MobileNavTab::Library => render_library_tab(app, ui, p, w),
            }
            vspace(ui, bottom_reserved + 20.0);
        });
}

fn render_library_home(app: &mut MobileMusicApp, ui: &mut Ui, p: LookPalette, w: f32) {
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(16.0, 44.0), Sense::hover());
        if avatar_button(ui, 34.0, app.avatar_initial(), p.accent, app.has_any_cloud_account()).clicked() {
            app.profile_sheet_open = true;
        }
        ui.allocate_exact_size(vec2(10.0, 1.0), Sense::hover());
        render_workspace_switcher(app, ui, p, ChipStyle::Spotify);
    });

    vspace(ui, 16.0);
    render_provider_status_or_connect(app, ui, p, w);

    let shortcuts = app.build_shortcuts();
    if !shortcuts.is_empty() {
        let gap = 8.0;
        let tile_w = ((w - 32.0 - gap) * 0.5).max(120.0);
        let tile_h = 56.0;
        for pair in shortcuts.chunks(2) {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(16.0, tile_h), Sense::hover());
                for (col_idx, item) in pair.iter().enumerate() {
                    let (rect, resp) = ui.allocate_exact_size(vec2(tile_w, tile_h), Sense::click());
                    if ui.is_rect_visible(rect) {
                        let fill = if resp.is_pointer_button_down_on() { p.surface_3 } else { p.surface_2 };
                        ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
                        let art_rect = Rect::from_min_size(rect.left_top(), vec2(tile_h, tile_h));
                        if item.is_liked_tile {
                            paint_liked_songs_art(ui.painter(), art_rect, 4);
                        } else {
                            let art = app.artwork.get_or_fetch(item.cover_url.as_deref(), app.rt.as_ref());
                            paint_cover_art(ui.painter(), art_rect, 4, art.as_ref(), &item.title);
                        }
                        let text_rect = Rect::from_min_max(
                            pos2(art_rect.right() + 8.0, rect.top() + 6.0),
                            pos2(rect.right() - 8.0, rect.bottom() - 6.0),
                        );
                        paint_two_line_text(ui.painter(), text_rect, &item.title, font_bold(12.5), p.text_primary);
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

    render_playlists_carousel(app, ui, p, 4);
    render_tracks_carousel(app, ui, p, 4);
    if app.workspace == ActiveWorkspace::LocalAndRadio {
        render_radio_carousel(app, ui, p);
    }
}

// ============================================================================
// 4. LAYOUT B — DISCOVERY (AMOLED Ambient Wash, Glass Chips, Speed Dial, 4-Row Picks)
// ============================================================================

fn render_discovery_layout(
    app: &mut MobileMusicApp,
    ui: &mut Ui,
    p: LookPalette,
    top_inset: f32,
    bottom_reserved: f32,
) {
    let w = ui.available_width();
    ScrollArea::vertical()
        .id_salt("disc_main_scroll")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            vspace(ui, top_inset + 8.0);
            match app.nav_tab {
                MobileNavTab::Home => render_discovery_home(app, ui, p, w),
                MobileNavTab::Search => render_search_tab(app, ui, p, w, false),
                MobileNavTab::Library => render_library_tab(app, ui, p, w),
            }
            vspace(ui, bottom_reserved + 20.0);
        });
}

fn render_discovery_home(app: &mut MobileMusicApp, ui: &mut Ui, p: LookPalette, w: f32) {
    // Original ZeroLog Discovery Header (no imitation YouTube red play logo!)
    let (hdr_rect, _) = ui.allocate_exact_size(vec2(w, 48.0), Sense::hover());
    {
        let painter = ui.painter();
        let badge = Rect::from_center_size(pos2(hdr_rect.left() + 28.0, hdr_rect.center().y), vec2(26.0, 26.0));
        painter.rect_filled(badge, CornerRadius::same(7), Color32::from_rgba_unmultiplied(255, 255, 255, 26));
        paint_icon(painter, badge.center(), 14.0, Icon::MusicNote, Color32::WHITE);
        painter.text(
            pos2(badge.right() + 10.0, hdr_rect.center().y),
            Align2::LEFT_CENTER,
            "ZeroLog",
            font_bold(19.0),
            Color32::WHITE,
        );
    }
    let search_hit = Rect::from_center_size(pos2(hdr_rect.right() - 72.0, hdr_rect.center().y), vec2(40.0, 40.0));
    paint_icon(ui.painter(), search_hit.center(), 20.0, Icon::Search, Color32::WHITE);
    if ui.interact(search_hit, Id::new("disc_hdr_search"), Sense::click()).clicked() {
        app.nav_tab = MobileNavTab::Search;
    }
    let avatar_rect = Rect::from_center_size(pos2(hdr_rect.right() - 30.0, hdr_rect.center().y), vec2(30.0, 30.0));
    ui.painter().circle_filled(avatar_rect.center(), 15.0, Color32::from_rgb(0x7E, 0x57, 0xC2));
    ui.painter().text(avatar_rect.center(), Align2::CENTER_CENTER, app.avatar_initial(), font_bold(13.0), Color32::WHITE);
    if ui.interact(avatar_rect.expand(6.0), Id::new("disc_hdr_avatar"), Sense::click()).clicked() {
        app.profile_sheet_open = true;
    }

    vspace(ui, 10.0);
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
        render_workspace_switcher(app, ui, p, ChipStyle::YtGlass);
    });

    vspace(ui, 16.0);
    render_provider_status_or_connect(app, ui, p, w);

    let tracks = app.workspace_tracks_cloned();
    if !tracks.is_empty() {
        // 3x3 Speed Dial Grid
        render_section_heading(ui, p, "Schnellauswahl", Some("KURZWAHL"));
        vspace(ui, 10.0);
        let gap = 8.0;
        let tile = ((w - 32.0 - gap * 2.0) / 3.0).max(86.0);
        for row in tracks.chunks(3).take(3) {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(16.0, tile), Sense::hover());
                for (ci, track) in row.iter().enumerate() {
                    let (rect, resp) = ui.allocate_exact_size(vec2(tile, tile), Sense::click());
                    if ui.is_rect_visible(rect) {
                        let cover = crate::track_artwork_url(track);
                        let art = app.artwork.get_or_fetch(cover.as_deref(), app.rt.as_ref());
                        paint_cover_art(ui.painter(), rect, 6, art.as_ref(), &track.title);
                        let scrim = Rect::from_min_max(pos2(rect.left(), rect.bottom() - tile * 0.48), rect.right_bottom());
                        paint_vertical_gradient_2(ui.painter(), scrim, Color32::TRANSPARENT, Color32::from_rgba_unmultiplied(0, 0, 0, 210));
                        paint_single_line_ellipsis(ui.painter(), pos2(rect.left() + 6.0, rect.bottom() - 20.0), tile - 12.0, &track.title, font_semibold(11.5), Color32::WHITE);
                    }
                    if resp.clicked() {
                        app.play_track_isolated(track.clone(), tracks.clone());
                    }
                    if ci < 2 {
                        ui.allocate_exact_size(vec2(gap, tile), Sense::hover());
                    }
                }
            });
            vspace(ui, gap);
        }
        vspace(ui, 18.0);

        // 4-Row Horizontally-Paged Picks Shelf
        render_section_heading(ui, p, "Direkt abspielen", Some("AUSWAHL"));
        vspace(ui, 10.0);
        let col_w = (w * 0.84).clamp(260.0, 360.0);
        ScrollArea::horizontal()
            .id_salt("disc_4row_shelf")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
                    for col_tracks in tracks.chunks(4).take(4) {
                        ui.allocate_ui(vec2(col_w, 4.0 * 60.0), |ui| {
                            ui.vertical(|ui| {
                                for track in col_tracks {
                                    render_compact_track_row(app, ui, p, col_w, 58.0, 48.0, track, &tracks, false);
                                }
                            });
                        });
                        ui.allocate_exact_size(vec2(12.0, 1.0), Sense::hover());
                    }
                });
            });
        vspace(ui, 20.0);
    }

    render_playlists_carousel(app, ui, p, 8);
    if app.workspace == ActiveWorkspace::LocalAndRadio {
        render_radio_carousel(app, ui, p);
    }
}

// ============================================================================
// 5. LAYOUT C — CLASSIC (Dense Flat Table + Mono Codec Badges + Amber FAB)
// ============================================================================

fn render_classic_layout(
    app: &mut MobileMusicApp,
    ui: &mut Ui,
    p: LookPalette,
    top_inset: f32,
    bottom_reserved: f32,
) {
    let w = ui.available_width();

    // Original ZeroLog Classic Toolbar (geometric Equalizer mark — zero VLC cone imitation!)
    let (hdr_rect, _) = ui.allocate_exact_size(vec2(w, top_inset + 52.0), Sense::hover());
    ui.painter().rect_filled(hdr_rect, CornerRadius::ZERO, p.surface_1);
    let bar_cy = hdr_rect.bottom() - 26.0;
    paint_icon(ui.painter(), pos2(28.0, bar_cy), 20.0, Icon::Equalizer, p.accent);
    ui.painter().text(pos2(48.0, bar_cy), Align2::LEFT_CENTER, "Classic", font_bold(19.0), p.text_primary);

    let search_hit = Rect::from_center_size(pos2(w - 68.0, bar_cy), vec2(40.0, 40.0));
    paint_icon(ui.painter(), search_hit.center(), 19.0, Icon::Search, p.text_primary);
    if ui.interact(search_hit, Id::new("cl_hdr_search"), Sense::click()).clicked() {
        app.nav_tab = MobileNavTab::Search;
    }
    let avatar_hit = Rect::from_center_size(pos2(w - 28.0, bar_cy), vec2(30.0, 30.0));
    ui.painter().circle_filled(avatar_hit.center(), 14.0, p.accent);
    ui.painter().text(avatar_hit.center(), Align2::CENTER_CENTER, app.avatar_initial(), font_bold(12.5), p.on_accent);
    if ui.interact(avatar_hit.expand(6.0), Id::new("cl_hdr_avatar"), Sense::click()).clicked() {
        app.profile_sheet_open = true;
    }

    if app.nav_tab != MobileNavTab::Search {
        let (tab_rect, _) = ui.allocate_exact_size(vec2(w, 42.0), Sense::hover());
        ui.painter().rect_filled(tab_rect, CornerRadius::ZERO, p.surface_1);
        let tabs = [
            (ClassicSubTab::Tracks, "TITEL"),
            (ClassicSubTab::Playlists, "PLAYLISTS"),
            (ClassicSubTab::Radio, "RADIO"),
        ];
        let seg_w = w / tabs.len() as f32;
        for (i, (sub, label)) in tabs.iter().enumerate() {
            let r = Rect::from_min_size(pos2(tab_rect.left() + seg_w * i as f32, tab_rect.top()), vec2(seg_w, 42.0));
            let active = app.classic_sub_tab == *sub;
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                *label,
                if active { font_bold(12.5) } else { font_medium(12.5) },
                if active { p.accent } else { p.text_secondary },
            );
            if active {
                let ind = Rect::from_min_max(pos2(r.left() + 12.0, r.bottom() - 2.5), pos2(r.right() - 12.0, r.bottom()));
                ui.painter().rect_filled(ind, CornerRadius::ZERO, p.accent);
            }
            if ui.interact(r, Id::new(("cl_sub", i)), Sense::click()).clicked() {
                app.classic_sub_tab = *sub;
                app.nav_tab = MobileNavTab::Home;
            }
        }
    }

    ScrollArea::vertical()
        .id_salt("cl_main_scroll")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            vspace(ui, 10.0);
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
                render_workspace_switcher(app, ui, p, ChipStyle::Spotify);
            });
            vspace(ui, 10.0);

            if app.nav_tab == MobileNavTab::Search {
                render_search_tab(app, ui, p, w, false);
            } else {
                match app.classic_sub_tab {
                    ClassicSubTab::Tracks => {
                        render_provider_status_or_connect(app, ui, p, w);
                        let tracks = app.workspace_tracks_cloned();
                        for track in &tracks {
                            render_compact_track_row(app, ui, p, w, 58.0, 42.0, track, &tracks, true);
                        }
                    }
                    ClassicSubTab::Playlists => render_library_tab(app, ui, p, w),
                    ClassicSubTab::Radio => {
                        for st in app.stations.clone() {
                            let (rect, resp) = ui.allocate_exact_size(vec2(w, 58.0), Sense::click());
                            if ui.is_rect_visible(rect) {
                                let art_r = Rect::from_min_size(pos2(rect.left() + 16.0, rect.top() + 8.0), vec2(42.0, 42.0));
                                paint_cover_art(ui.painter(), art_r, 3, None, &st.name);
                                paint_icon(ui.painter(), art_r.center(), 18.0, Icon::Radio, Color32::WHITE);
                                paint_single_line_ellipsis(ui.painter(), pos2(art_r.right() + 12.0, rect.top() + 11.0), w - 150.0, &st.name, font_medium(14.5), p.text_primary);
                                paint_single_line_ellipsis(ui.painter(), pos2(art_r.right() + 12.0, rect.top() + 31.0), w - 150.0, &st.genre, font_regular(12.0), p.text_secondary);
                                ui.painter().text(pos2(rect.right() - 16.0, rect.center().y), Align2::RIGHT_CENTER, &st.bitrate, font_mono(11.0), p.accent);
                            }
                            if resp.clicked() {
                                app.play_radio_station(st);
                            }
                        }
                    }
                }
            }
            vspace(ui, bottom_reserved + 84.0);
        });
}

// ============================================================================
// 6. SHARED PER-PROVIDER COMPONENTS
// ============================================================================

fn render_provider_status_or_connect(app: &mut MobileMusicApp, ui: &mut Ui, p: LookPalette, w: f32) {
    let cw = (w - 32.0).max(200.0);
    match app.workspace {
        ActiveWorkspace::Spotify if !app.is_spotify_connected() => {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
                let (r, _) = ui.allocate_exact_size(vec2(cw, 96.0), Sense::hover());
                ui.painter().rect_filled(r, CornerRadius::same(12), p.surface_1);
                let note = match &app.spotify_state {
                    ConnectionState::Unavailable(m) | ConnectionState::Denied(m) => m.as_str(),
                    ConnectionState::Cancelled => "Anmeldung abgebrochen. Erneut verbinden oder Spotify öffnen.",
                    _ => "Verbinde dein Spotify-Konto per offiziellem OAuth 2.0 PKCE.",
                };
                paint_single_line_ellipsis(ui.painter(), pos2(r.left() + 14.0, r.top() + 14.0), cw - 28.0, "Spotify", font_bold(15.0), Color32::WHITE);
                paint_single_line_ellipsis(ui.painter(), pos2(r.left() + 14.0, r.top() + 34.0), cw - 28.0, note, font_regular(12.0), p.text_secondary);
                let bx = Rect::from_min_max(pos2(r.left() + 14.0, r.top() + 56.0), pos2(r.right() - 14.0, r.bottom() - 8.0));
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(bx), |ui| {
                    ui.horizontal(|ui| {
                        if small_pill_button(ui, "Connect Spotify", Color32::from_rgb(0x1E, 0xD7, 0x60), Color32::BLACK, None).clicked() {
                            app.start_spotify_one_click_login();
                        }
                        ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                        if small_pill_button(ui, "Spotify öffnen", p.surface_2, Color32::WHITE, None).clicked() {
                            open_external_url("https://open.spotify.com/");
                        }
                    });
                });
            });
            vspace(ui, 16.0);
        }
        ActiveWorkspace::YouTube if !app.is_youtube_connected() => {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
                let (r, _) = ui.allocate_exact_size(vec2(cw, 96.0), Sense::hover());
                ui.painter().rect_filled(r, CornerRadius::same(12), p.surface_1);
                let note = match &app.youtube_state {
                    ConnectionState::Unavailable(m) | ConnectionState::Denied(m) => m.as_str(),
                    ConnectionState::Cancelled => "Anmeldung abgebrochen. Erneut verbinden oder YouTube Music öffnen.",
                    _ => "Verbinde dein YouTube-Konto per offiziellem Google OAuth 2.0.",
                };
                paint_single_line_ellipsis(ui.painter(), pos2(r.left() + 14.0, r.top() + 14.0), cw - 28.0, "YouTube Music", font_bold(15.0), Color32::WHITE);
                paint_single_line_ellipsis(ui.painter(), pos2(r.left() + 14.0, r.top() + 34.0), cw - 28.0, note, font_regular(12.0), p.text_secondary);
                let bx = Rect::from_min_max(pos2(r.left() + 14.0, r.top() + 56.0), pos2(r.right() - 14.0, r.bottom() - 8.0));
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(bx), |ui| {
                    ui.horizontal(|ui| {
                        if small_pill_button(ui, "Connect YouTube Music", Color32::WHITE, Color32::BLACK, None).clicked() {
                            app.start_youtube_one_click_login();
                        }
                        ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                        if small_pill_button(ui, "Öffnen", p.surface_2, Color32::WHITE, None).clicked() {
                            open_external_url("https://music.youtube.com/");
                        }
                    });
                });
            });
            vspace(ui, 16.0);
        }
        ActiveWorkspace::LocalAndRadio if app.local_tracks.is_empty() => {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
                if small_pill_button(ui, "Gerätemusik scannen", p.surface_2, Color32::WHITE, None).clicked() {
                    app.request_and_scan_local();
                }
            });
            vspace(ui, 14.0);
        }
        _ => {}
    }
}

fn render_playlists_carousel(app: &mut MobileMusicApp, ui: &mut Ui, p: LookPalette, radius: u8) {
    let playlists = app.workspace_playlists_cloned();
    if playlists.is_empty() {
        return;
    }
    render_section_heading(ui, p, "Deine Playlists", None);
    vspace(ui, 10.0);
    ScrollArea::horizontal()
        .id_salt(("pl_car", app.workspace as u8))
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
                for (idx, pl) in playlists.iter().enumerate() {
                    let cw = 148.0;
                    let ch = 198.0;
                    let (rect, resp) = ui.allocate_exact_size(vec2(cw, ch), Sense::click());
                    if ui.is_rect_visible(rect) {
                        let ar = Rect::from_min_size(rect.left_top(), vec2(cw, cw));
                        let cover = app.playlist_cover_url(&pl.id.opaque_id);
                        let art = app.artwork.get_or_fetch(cover.as_deref(), app.rt.as_ref());
                        paint_cover_art(ui.painter(), ar, radius, art.as_ref(), &pl.name);
                        paint_single_line_ellipsis(ui.painter(), pos2(rect.left(), ar.bottom() + 8.0), cw, &pl.name, font_semibold(13.5), p.text_primary);
                        paint_single_line_ellipsis(ui.painter(), pos2(rect.left(), ar.bottom() + 27.0), cw, pl.owner.as_deref().unwrap_or("Playlist"), font_regular(12.0), p.text_secondary);
                    }
                    if resp.clicked() {
                        app.open_playlist_by_index(idx);
                    }
                    ui.allocate_exact_size(vec2(12.0, 1.0), Sense::hover());
                }
            });
        });
    vspace(ui, 20.0);
}

fn render_tracks_carousel(app: &mut MobileMusicApp, ui: &mut Ui, p: LookPalette, radius: u8) {
    let tracks = app.workspace_tracks_cloned();
    if tracks.is_empty() {
        return;
    }
    let heading = match app.workspace {
        ActiveWorkspace::LocalAndRadio => "Auf diesem Gerät",
        ActiveWorkspace::Spotify => "Spotify · Bibliothek",
        ActiveWorkspace::YouTube => "YouTube · Favoriten",
    };
    render_section_heading(ui, p, heading, None);
    vspace(ui, 10.0);
    ScrollArea::horizontal()
        .id_salt(("tr_car", app.workspace as u8))
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
                for track in tracks.iter().take(18) {
                    let cw = 148.0;
                    let ch = 198.0;
                    let (rect, resp) = ui.allocate_exact_size(vec2(cw, ch), Sense::click());
                    if ui.is_rect_visible(rect) {
                        let ar = Rect::from_min_size(rect.left_top(), vec2(cw, cw));
                        let cover = crate::track_artwork_url(track);
                        let art = app.artwork.get_or_fetch(cover.as_deref(), app.rt.as_ref());
                        paint_cover_art(ui.painter(), ar, radius, art.as_ref(), &track.title);
                        let active = app.is_track_active(track);
                        paint_single_line_ellipsis(ui.painter(), pos2(rect.left(), ar.bottom() + 8.0), cw, &track.title, font_semibold(13.5), if active { p.accent } else { p.text_primary });
                        paint_single_line_ellipsis(ui.painter(), pos2(rect.left(), ar.bottom() + 27.0), cw, &track.artist, font_regular(12.0), p.text_secondary);
                    }
                    if resp.clicked() {
                        app.play_track_isolated(track.clone(), tracks.clone());
                    }
                    ui.allocate_exact_size(vec2(12.0, 1.0), Sense::hover());
                }
            });
        });
    vspace(ui, 20.0);
}

fn render_radio_carousel(app: &mut MobileMusicApp, ui: &mut Ui, p: LookPalette) {
    render_section_heading(ui, p, "Live Radio", None);
    vspace(ui, 10.0);
    let stations = app.stations.clone();
    ScrollArea::horizontal()
        .id_salt("radio_car_shared")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
                for st in &stations {
                    let cw = 136.0;
                    let ch = 184.0;
                    let (rect, resp) = ui.allocate_exact_size(vec2(cw, ch), Sense::click());
                    if ui.is_rect_visible(rect) {
                        let ar = Rect::from_min_size(rect.left_top(), vec2(cw, cw));
                        paint_cover_art(ui.painter(), ar, 6, None, &st.name);
                        paint_icon(ui.painter(), ar.center(), 34.0, Icon::Radio, Color32::from_rgba_unmultiplied(255, 255, 255, 210));
                        paint_single_line_ellipsis(ui.painter(), pos2(rect.left(), ar.bottom() + 8.0), cw, &st.name, font_semibold(13.0), p.text_primary);
                        paint_single_line_ellipsis(ui.painter(), pos2(rect.left(), ar.bottom() + 26.0), cw, &st.genre, font_regular(11.5), p.text_secondary);
                    }
                    if resp.clicked() {
                        app.play_radio_station(st.clone());
                    }
                    ui.allocate_exact_size(vec2(12.0, 1.0), Sense::hover());
                }
            });
        });
}

fn render_search_tab(app: &mut MobileMusicApp, ui: &mut Ui, p: LookPalette, w: f32, light_box: bool) {
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
        ui.label(egui::RichText::new("Suche").font(font_bold(24.0)).color(p.text_primary));
    });
    vspace(ui, 10.0);
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
        render_workspace_switcher(app, ui, p, ChipStyle::Spotify);
    });
    vspace(ui, 12.0);

    let bar_w = (w - 32.0).max(160.0);
    let mut trigger = false;
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(16.0, 44.0), Sense::hover());
        let (bar_rect, _) = ui.allocate_exact_size(vec2(bar_w, 44.0), Sense::hover());
        let bg = if light_box { Color32::WHITE } else { p.surface_2 };
        let fg = if light_box { Color32::from_rgb(0x12, 0x12, 0x12) } else { Color32::WHITE };
        let hint = if light_box { Color32::from_rgb(0x55, 0x55, 0x55) } else { p.text_secondary };
        ui.painter().rect_filled(bar_rect, CornerRadius::same(if light_box { 6 } else { 22 }), bg);
        paint_icon(ui.painter(), pos2(bar_rect.left() + 22.0, bar_rect.center().y), 17.0, Icon::Search, fg);
        let er = Rect::from_min_max(pos2(bar_rect.left() + 42.0, bar_rect.top() + 7.0), pos2(bar_rect.right() - 38.0, bar_rect.bottom() - 7.0));
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(er), |ui| {
            let r = ui.add(
                TextEdit::singleline(&mut app.search_query)
                    .frame(false)
                    .font(font_medium(15.0))
                    .text_color(fg)
                    .hint_text(egui::RichText::new("Suchen im aktiven Dienst…").font(font_medium(15.0)).color(hint))
                    .desired_width(er.width()),
            );
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                trigger = true;
            }
        });
    });

    if !app.search_query.trim().is_empty() {
        vspace(ui, 10.0);
        ui.horizontal(|ui| {
            ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
            if small_pill_button(ui, "Suchen", p.accent, p.on_accent, None).clicked() {
                trigger = true;
            }
        });
    }
    if trigger {
        app.run_workspace_search();
    }

    vspace(ui, 14.0);
    let results = app.workspace_search_tracks();
    for track in &results {
        render_compact_track_row(app, ui, p, w, 60.0, 48.0, track, &results, app.layout == LayoutMode::Classic);
    }
}

fn render_library_tab(app: &mut MobileMusicApp, ui: &mut Ui, p: LookPalette, w: f32) {
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(16.0, 44.0), Sense::hover());
        ui.label(egui::RichText::new("Bibliothek").font(font_bold(22.0)).color(p.text_primary));
    });
    vspace(ui, 8.0);
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
        render_workspace_switcher(app, ui, p, ChipStyle::Spotify);
    });
    vspace(ui, 12.0);
    render_provider_status_or_connect(app, ui, p, w);

    for (idx, pl) in app.workspace_playlists_cloned().iter().enumerate() {
        let (rect, resp) = ui.allocate_exact_size(vec2(w, 68.0), Sense::click());
        if ui.is_rect_visible(rect) {
            let art_r = Rect::from_min_size(pos2(rect.left() + 16.0, rect.top() + 8.0), vec2(52.0, 52.0));
            let cover = app.playlist_cover_url(&pl.id.opaque_id);
            let art = app.artwork.get_or_fetch(cover.as_deref(), app.rt.as_ref());
            paint_cover_art(ui.painter(), art_r, 4, art.as_ref(), &pl.name);
            paint_single_line_ellipsis(ui.painter(), pos2(art_r.right() + 12.0, rect.top() + 16.0), w - 110.0, &pl.name, font_semibold(15.0), p.text_primary);
            paint_single_line_ellipsis(ui.painter(), pos2(art_r.right() + 12.0, rect.top() + 38.0), w - 110.0, pl.owner.as_deref().unwrap_or("Playlist"), font_regular(12.5), p.text_secondary);
        }
        if resp.clicked() {
            app.open_playlist_by_index(idx);
        }
    }
}

fn render_playlist_detail(
    app: &mut MobileMusicApp,
    ui: &mut Ui,
    p: LookPalette,
    pl_idx: usize,
    top_inset: f32,
    bottom_reserved: f32,
) {
    let Some(pl) = app.workspace_playlists_cloned().get(pl_idx).cloned() else {
        app.open_playlist_index = None;
        return;
    };
    let w = ui.available_width();
    let tracks = app.active_playlist_tracks.clone();

    ScrollArea::vertical()
        .id_salt("playlist_detail_scroll")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            let hero_rect = Rect::from_min_size(ui.cursor().left_top(), vec2(w, top_inset + 290.0));
            let cover = app.playlist_cover_url(&pl.id.opaque_id);
            let dom = app
                .artwork
                .dominant_for(cover.as_deref())
                .unwrap_or_else(|| crate::theme::fallback_art_colors(&pl.name).0);
            paint_vertical_gradient_3(ui.painter(), hero_rect, blend_color(p.bg, dom, 0.50), blend_color(p.bg, dom, 0.20), 0.60, p.bg);

            vspace(ui, top_inset + 8.0);
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(8.0, 44.0), Sense::hover());
                if circle_icon_button(ui, 44.0, Color32::TRANSPARENT, Icon::ChevronLeft, 22.0, Color32::WHITE).clicked() {
                    app.open_playlist_index = None;
                }
            });

            let art_size = 196.0;
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(((w - art_size) * 0.5).max(16.0), art_size), Sense::hover());
                let (art_rect, _) = ui.allocate_exact_size(vec2(art_size, art_size), Sense::hover());
                let art = app.artwork.get_or_fetch(cover.as_deref(), app.rt.as_ref());
                paint_cover_art(ui.painter(), art_rect, 6, art.as_ref(), &pl.name);
            });
            vspace(ui, 16.0);
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(16.0, 52.0), Sense::hover());
                ui.allocate_ui(vec2((w - 104.0).max(140.0), 52.0), |ui| {
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(&pl.name).font(font_bold(21.0)).color(p.text_primary));
                        ui.label(egui::RichText::new(format!("{} Titel", tracks.len())).font(font_regular(13.0)).color(p.text_secondary));
                    });
                });
                if circle_icon_button(ui, 50.0, p.accent, Icon::Play, 20.0, p.on_accent).clicked() {
                    if let Some(first) = tracks.first().cloned() {
                        app.play_track_isolated(first, tracks.clone());
                    }
                }
            });
            vspace(ui, 10.0);
            for track in &tracks {
                render_compact_track_row(app, ui, p, w, 60.0, 48.0, track, &tracks, app.layout == LayoutMode::Classic);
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
        let cover = crate::track_artwork_url(track);
        let art = app.artwork.get_or_fetch(cover.as_deref(), app.rt.as_ref());
        paint_cover_art(painter, art_rect, if show_mono_meta { 3 } else { 4 }, art.as_ref(), &track.title);

        let is_active = app.is_track_active(track);
        let title_col = if is_active { p.accent } else { p.text_primary };
        let right_reserve = if show_mono_meta { 96.0 } else { 36.0 };
        let text_x = art_rect.right() + 12.0;
        let text_w = (rect.right() - text_x - right_reserve).max(80.0);

        paint_single_line_ellipsis(painter, pos2(text_x, rect.top() + row_h * 0.19), text_w, &track.title, font_medium(14.5), title_col);
        paint_single_line_ellipsis(painter, pos2(text_x, rect.top() + row_h * 0.54), text_w, &track.artist, font_regular(12.5), p.text_secondary);

        if show_mono_meta {
            let dur = if track.duration_ms > 0 { format_duration_ms(track.duration_ms) } else { "--:--".to_string() };
            painter.text(pos2(rect.right() - 16.0, rect.top() + row_h * 0.34), Align2::RIGHT_CENTER, dur, font_mono_medium(11.5), p.text_secondary);
            let badge = match track.id.provider {
                ProviderId::YouTubeMusic => "YT",
                ProviderId::Spotify => "SPOT",
                ProviderId::Local => track.codec.as_deref().unwrap_or("PCM"),
                _ => "AUDIO",
            };
            painter.text(pos2(rect.right() - 16.0, rect.top() + row_h * 0.68), Align2::RIGHT_CENTER, badge, font_mono(9.5), p.text_muted);
        }
    }
    if resp.clicked() {
        app.play_track_isolated(track.clone(), queue_context.to_vec());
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
// 7. BOTTOM CHROME + NOW PLAYING (Visible-Only Official YouTube Player >= 220dp)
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
    let bar_rect = Rect::from_min_max(pos2(screen.left(), screen.bottom() - total_h), screen.right_bottom());

    egui::Area::new(Id::new("mobile_bottom_chrome"))
        .order(Order::Foreground)
        .fixed_pos(bar_rect.left_top())
        .show(ctx, |ui| {
            let (full, _) = ui.allocate_exact_size(bar_rect.size(), Sense::hover());
            let painter = ui.painter();

            match app.layout {
                LayoutMode::Library => paint_vertical_gradient_2(
                    painter,
                    full,
                    Color32::from_rgba_unmultiplied(0x12, 0x12, 0x12, 0),
                    Color32::from_rgba_unmultiplied(0x0A, 0x0A, 0x0A, 248),
                ),
                LayoutMode::Discovery | LayoutMode::Classic => {
                    let nr = Rect::from_min_max(pos2(full.left(), full.bottom() - nav_h), full.right_bottom());
                    painter.rect_filled(nr, CornerRadius::ZERO, p.nav_bg);
                }
            }

            if mini_h > 0.0 {
                let (playing, pos_ms, dur_ms) = app.playback_progress();
                let frac = if dur_ms > 0 { (pos_ms as f32 / dur_ms as f32).clamp(0.0, 1.0) } else if playing { 1.0 } else { 0.0 };
                let title = app.active_title.clone().unwrap_or_default();
                let sub = app.active_subtitle.clone().unwrap_or_default();
                let cover = app.active_artwork_uri.clone();

                let (mp_rect, mp_r, mp_fill) = match app.layout {
                    LayoutMode::Library => (
                        Rect::from_min_max(pos2(full.left() + 8.0, full.top() + 4.0), pos2(full.right() - 8.0, full.top() + 60.0)),
                        8u8,
                        blend_color(Color32::from_rgb(0x1C, 0x1C, 0x1E), app.ambient_dominant_color(), 0.34),
                    ),
                    _ => (
                        Rect::from_min_max(full.left_top(), pos2(full.right(), full.top() + mini_h)),
                        0u8,
                        p.mini_bg_default,
                    ),
                };

                painter.rect_filled(mp_rect, CornerRadius::same(mp_r), mp_fill);
                let art_s = if mp_r > 0 { 40.0 } else { 44.0 };
                let ar = Rect::from_min_size(pos2(mp_rect.left() + 10.0, mp_rect.center().y - art_s * 0.5), vec2(art_s, art_s));
                let art = app.artwork.get_or_fetch(cover.as_deref(), app.rt.as_ref());
                paint_cover_art(painter, ar, 4, art.as_ref(), &title);

                let tx = ar.right() + 10.0;
                let tw = (mp_rect.right() - tx - 60.0).max(80.0);
                paint_single_line_ellipsis(painter, pos2(tx, mp_rect.top() + 11.0), tw, &title, font_semibold(13.5), Color32::WHITE);
                paint_single_line_ellipsis(painter, pos2(tx, mp_rect.top() + 30.0), tw, &sub, font_regular(12.0), Color32::from_rgba_unmultiplied(255, 255, 255, 185));

                let body_hit = Rect::from_min_max(mp_rect.left_top(), pos2(mp_rect.right() - 56.0, mp_rect.bottom()));
                if ui.interact(body_hit, Id::new("mini_expand"), Sense::click()).clicked() {
                    app.now_playing_open = true;
                }
                let play_r = Rect::from_center_size(pos2(mp_rect.right() - 26.0, mp_rect.center().y), vec2(44.0, 44.0));
                paint_icon(painter, play_r.center(), 20.0, if playing { Icon::Pause } else { Icon::Play }, Color32::WHITE);
                if ui.interact(play_r, Id::new("mini_play"), Sense::click()).clicked() {
                    app.toggle_play_pause();
                }

                let py = if app.layout == LayoutMode::Classic { mp_rect.top() } else { mp_rect.bottom() - 2.5 };
                let pcol = if app.layout == LayoutMode::Classic { p.accent } else { Color32::WHITE };
                painter.rect_filled(Rect::from_min_max(pos2(mp_rect.left() + 8.0, py), pos2(mp_rect.left() + 8.0 + (mp_rect.width() - 16.0) * frac, py + 2.5)), CornerRadius::same(1), pcol);
            }

            let nav_top = full.bottom() - nav_h;
            let nav_row_h = nav_h - bottom_inset;
            let tabs = [
                (MobileNavTab::Home, "Start", Icon::Home, Icon::HomeFilled),
                (MobileNavTab::Search, "Suche", Icon::Search, Icon::Search),
                (MobileNavTab::Library, "Bibliothek", Icon::Library, Icon::LibraryFilled),
            ];
            let col_w = full.width() / 3.0;
            for (i, (tab, label, ii, ia)) in tabs.iter().enumerate() {
                let r = Rect::from_min_size(pos2(full.left() + col_w * i as f32, nav_top), vec2(col_w, nav_row_h));
                let sel = app.nav_tab == *tab && app.open_playlist_index.is_none();
                let col = if sel { if app.layout == LayoutMode::Classic { p.accent } else { Color32::WHITE } } else { p.text_secondary };
                paint_icon(painter, pos2(r.center().x, r.top() + 20.0), 21.0, if sel { *ia } else { *ii }, col);
                painter.text(pos2(r.center().x, r.top() + 42.0), Align2::CENTER_CENTER, *label, font_medium(10.5), col);
                let resp = ui.interact(r, Id::new(("nav_tab", i)), Sense::click());
                if resp.clicked() {
                    app.nav_tab = *tab;
                    app.open_playlist_index = None;
                }
                if i == 0 && resp.secondary_clicked() {
                    app.profile_sheet_open = true;
                }
            }
        });
}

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
    let ext_url = app.active_external_url.clone();
    let (playing, pos_ms, dur_ms) = app.playback_progress();
    let dom = app.ambient_dominant_color();
    let is_yt = app.active_domain == PlaybackDomain::YouTube && app.active_yt_video_id.is_some();

    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(p.bg))
        .show(ctx, |ui| {
            let full = ui.max_rect();
            paint_vertical_gradient_3(ui.painter(), full, blend_color(p.bg, dom, 0.48), blend_color(p.bg, dom, 0.20), 0.56, p.bg);

            ScrollArea::vertical()
                .id_salt("np_scroll")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    vspace(ui, top_inset + 8.0);
                    let (top_r, _) = ui.allocate_exact_size(vec2(w, 44.0), Sense::hover());
                    let down_hit = Rect::from_center_size(pos2(28.0, top_r.center().y), vec2(44.0, 44.0));
                    paint_icon(ui.painter(), down_hit.center(), 20.0, Icon::ChevronDown, Color32::WHITE);
                    if ui.interact(down_hit, Id::new("np_close"), Sense::click()).clicked() {
                        app.now_playing_open = false;
                    }

                    let domain_lbl = match app.active_domain {
                        PlaybackDomain::Local => "ZEROLOG AUDIO ENGINE",
                        PlaybackDomain::Spotify => "SPOTIFY",
                        PlaybackDomain::YouTube => "YOUTUBE (OFFIZIELLER PLAYER)",
                    };
                    ui.painter().text(top_r.center(), Align2::CENTER_CENTER, domain_lbl, font_semibold(11.0), Color32::from_rgba_unmultiplied(255, 255, 255, 200));

                    if app.is_local_dsp_allowed() {
                        let eq_hit = Rect::from_center_size(pos2(w - 28.0, top_r.center().y), vec2(44.0, 44.0));
                        paint_icon(ui.painter(), eq_hit.center(), 19.0, Icon::Equalizer, if app.eq_enabled { p.accent } else { Color32::WHITE });
                        if ui.interact(eq_hit, Id::new("np_eq_btn"), Sense::click()).clicked() {
                            app.eq_sheet_open = true;
                        }
                    }

                    vspace(ui, 16.0);

                    // Visible YouTube player (>= 240x240 dp) OR album art for Local/Spotify
                    let side = 24.0;
                    let art_size = (w - side * 2.0).clamp(240.0, 356.0);
                    let mut art_rect_screen = Rect::NOTHING;
                    ui.horizontal(|ui| {
                        ui.allocate_exact_size(vec2(((w - art_size) * 0.5).max(16.0), art_size), Sense::hover());
                        let (art_r, _) = ui.allocate_exact_size(vec2(art_size, art_size), Sense::hover());
                        art_rect_screen = art_r;
                        if is_yt {
                            ui.painter().rect_filled(art_r, CornerRadius::same(8), Color32::BLACK);
                        } else {
                            let art = app.artwork.get_or_fetch(cover_url.as_deref(), app.rt.as_ref());
                            paint_cover_art(ui.painter(), art_r, 8, art.as_ref(), &title);
                        }
                    });
                    // Compliance: YouTube embedded player is ALWAYS visible (>=240dp) when playing!
                    app.sync_yt_video_surface(is_yt, art_rect_screen, ctx.pixels_per_point());

                    vspace(ui, 22.0);
                    ui.horizontal(|ui| {
                        ui.allocate_exact_size(vec2(side, 52.0), Sense::hover());
                        let tw = (w - side * 2.0).max(160.0);
                        let (tr, _) = ui.allocate_exact_size(vec2(tw, 52.0), Sense::hover());
                        paint_single_line_ellipsis(ui.painter(), pos2(tr.left(), tr.top() + 2.0), tw, &title, font_bold(22.0), Color32::WHITE);
                        paint_single_line_ellipsis(ui.painter(), pos2(tr.left(), tr.top() + 30.0), tw, &subtitle, font_regular(15.0), Color32::from_rgba_unmultiplied(255, 255, 255, 190));
                    });

                    // Required attribution & honest official-service handoff link (Plan §4 & §5)
                    if let Some(u) = ext_url {
                        vspace(ui, 6.0);
                        ui.horizontal(|ui| {
                            ui.allocate_exact_size(vec2(side, 1.0), Sense::hover());
                            let lbl = match app.active_domain {
                                PlaybackDomain::Spotify => "In Spotify öffnen",
                                PlaybackDomain::YouTube => "Audio-Only in YouTube Music öffnen",
                                PlaybackDomain::Local => "Quelle öffnen",
                            };
                            if small_pill_button(ui, lbl, Color32::from_rgba_unmultiplied(255, 255, 255, 24), Color32::WHITE, None).clicked() {
                                open_external_url(&u);
                            }
                        });
                    }

                    vspace(ui, 12.0);
                    let scrub_w = (w - side * 2.0).max(200.0);
                    let frac = if dur_ms > 0 { (pos_ms as f32 / dur_ms as f32).clamp(0.0, 1.0) } else { 0.0 };
                    ui.horizontal(|ui| {
                        ui.allocate_exact_size(vec2(side, 36.0), Sense::hover());
                        if let Some(nf) = interactive_scrubber(ui, scrub_w, frac, Color32::WHITE, Color32::from_rgba_unmultiplied(255, 255, 255, 52)) {
                            if dur_ms > 0 {
                                app.seek_to_ms((nf * dur_ms as f32) as u64);
                            }
                        }
                    });
                    let (ts_rect, _) = ui.allocate_exact_size(vec2(w, 16.0), Sense::hover());
                    ui.painter().text(pos2(side, ts_rect.center().y), Align2::LEFT_CENTER, format_duration_ms(pos_ms), font_mono(11.0), Color32::from_rgba_unmultiplied(255, 255, 255, 175));
                    ui.painter().text(pos2(w - side, ts_rect.center().y), Align2::RIGHT_CENTER, if dur_ms > 0 { format_duration_ms(dur_ms) } else { "LIVE".to_string() }, font_mono(11.0), Color32::from_rgba_unmultiplied(255, 255, 255, 175));

                    vspace(ui, 16.0);
                    let play_d = 64.0;
                    let total_ctrl_w = 44.0 + 48.0 + play_d + 48.0 + 44.0 + 4.0 * 14.0;
                    ui.horizontal(|ui| {
                        ui.allocate_exact_size(vec2(((w - total_ctrl_w) * 0.5).max(12.0), play_d), Sense::hover());
                        if circle_icon_button(ui, 44.0, Color32::TRANSPARENT, Icon::Shuffle, 20.0, if app.shuffle { p.accent } else { Color32::WHITE }).clicked() {
                            app.toggle_shuffle();
                        }
                        ui.allocate_exact_size(vec2(14.0, 1.0), Sense::hover());
                        if circle_icon_button(ui, 48.0, Color32::TRANSPARENT, Icon::Prev, 26.0, Color32::WHITE).clicked() {
                            app.prev_track();
                        }
                        ui.allocate_exact_size(vec2(14.0, 1.0), Sense::hover());
                        if circle_icon_button(ui, play_d, Color32::WHITE, if playing { Icon::Pause } else { Icon::Play }, 28.0, Color32::BLACK).clicked() {
                            app.toggle_play_pause();
                        }
                        ui.allocate_exact_size(vec2(14.0, 1.0), Sense::hover());
                        if circle_icon_button(ui, 48.0, Color32::TRANSPARENT, Icon::Next, 26.0, Color32::WHITE).clicked() {
                            app.next_track();
                        }
                        ui.allocate_exact_size(vec2(14.0, 1.0), Sense::hover());
                        if circle_icon_button(ui, 44.0, Color32::TRANSPARENT, Icon::Repeat, 20.0, if app.repeat_mode != RepeatMode::Off { p.accent } else { Color32::WHITE }).clicked() {
                            app.cycle_repeat();
                        }
                    });
                    vspace(ui, bottom_inset + 24.0);
                });
        });
}

// ============================================================================
// 8. PROFILE SHEET (Neutral Theme Names: Library / Discovery / Classic) + PRIVACY SHEET
// ============================================================================

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum AccountAction {
    Connect,
    Sync,
    Disconnect,
}

fn render_profile_sheet(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    p: LookPalette,
    screen: Rect,
    bottom_inset: f32,
) {
    egui::Area::new(Id::new("profile_scrim"))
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
    let sheet_rect = Rect::from_min_max(pos2(screen.left(), screen.bottom() - sheet_h), screen.right_bottom());

    egui::Area::new(Id::new("profile_sheet"))
        .order(Order::Tooltip)
        .fixed_pos(sheet_rect.left_top())
        .show(ctx, |ui| {
            ui.painter().rect_filled(sheet_rect, CornerRadius { nw: 20, ne: 20, sw: 0, se: 0 }, p.sheet_bg);
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(sheet_rect), |ui| {
                ScrollArea::vertical()
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        let w = sheet_rect.width();
                        let (hr, _) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
                        ui.painter().rect_filled(Rect::from_center_size(hr.center(), vec2(36.0, 4.0)), CornerRadius::same(2), Color32::from_rgba_unmultiplied(255, 255, 255, 65));

                        ui.horizontal(|ui| {
                            ui.allocate_exact_size(vec2(20.0, 32.0), Sense::hover());
                            ui.label(egui::RichText::new("Layout & Konten").font(font_bold(19.0)).color(Color32::WHITE));
                        });
                        vspace(ui, 12.0);

                        // Neutral ZeroLog Theme Names (Plan §5: Library, Discovery, Classic)
                        let gap = 10.0;
                        let cw = ((w - 40.0 - gap * 2.0) / 3.0).max(90.0);
                        ui.horizontal(|ui| {
                            ui.allocate_exact_size(vec2(20.0, 96.0), Sense::hover());
                            let themes = [
                                (LayoutMode::Library, "Library", Color32::from_rgb(0x1E, 0xD7, 0x60), Color32::from_rgb(0x12, 0x12, 0x12)),
                                (LayoutMode::Discovery, "Discovery", Color32::from_rgb(0xE0, 0x48, 0x7A), Color32::from_rgb(0x03, 0x03, 0x03)),
                                (LayoutMode::Classic, "Classic", Color32::from_rgb(0xFF, 0x88, 0x00), Color32::from_rgb(0x18, 0x18, 0x18)),
                            ];
                            for (i, (mode, label, acc, bgp)) in themes.iter().enumerate() {
                                let sel = app.layout == *mode;
                                let (r, resp) = ui.allocate_exact_size(vec2(cw, 94.0), Sense::click());
                                let stroke = if sel {
                                    Stroke::new(2.0_f32, *acc)
                                } else {
                                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 22))
                                };
                                ui.painter().rect(r, CornerRadius::same(12), *bgp, stroke, StrokeKind::Inside);
                                ui.painter().text(r.center(), Align2::CENTER_CENTER, *label, if sel { font_bold(14.0) } else { font_medium(13.5) }, if sel { Color32::WHITE } else { p.text_secondary });
                                if resp.clicked() {
                                    app.switch_layout(*mode);
                                }
                                if i < 2 {
                                    ui.allocate_exact_size(vec2(gap, 1.0), Sense::hover());
                                }
                            }
                        });

                        vspace(ui, 20.0);
                        ui.horizontal(|ui| {
                            ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                            ui.label(egui::RichText::new("Konten").font(font_semibold(13.0)).color(p.text_secondary));
                        });
                        vspace(ui, 6.0);

                        let yt_sub = if app.is_youtube_connected() {
                            format!("Verbunden · {} Playlists", app.yt_playlists.len())
                        } else {
                            "Offizielles Google OAuth / YouTube Music".to_string()
                        };
                        match render_account_row(ui, w, p, "YouTube Music", &yt_sub, Color32::from_rgb(0xFF, 0x00, 0x33), app.is_youtube_connected()) {
                            Some(AccountAction::Connect) => app.start_youtube_one_click_login(),
                            Some(AccountAction::Sync) => app.sync_youtube_library(),
                            Some(AccountAction::Disconnect) => app.disconnect_youtube(),
                            None => {}
                        }

                        let sp_sub = if app.is_spotify_connected() {
                            format!("Verbunden · {} Playlists", app.spotify_playlists.len())
                        } else {
                            "Offizielles Spotify OAuth 2.0 PKCE".to_string()
                        };
                        match render_account_row(ui, w, p, "Spotify", &sp_sub, Color32::from_rgb(0x1E, 0xD7, 0x60), app.is_spotify_connected()) {
                            Some(AccountAction::Connect) => app.start_spotify_one_click_login(),
                            Some(AccountAction::Sync) => app.sync_spotify_library(),
                            Some(AccountAction::Disconnect) => app.disconnect_spotify(),
                            None => {}
                        }

                        let loc_sub = format!("{} Titel auf diesem Gerät", app.local_tracks.len());
                        match render_account_row(ui, w, p, "Gerätemusik", &loc_sub, Color32::from_rgb(0xFF, 0x88, 0x00), !app.local_tracks.is_empty()) {
                            Some(AccountAction::Connect | AccountAction::Sync) => app.request_and_scan_local(),
                            _ => {}
                        }

                        vspace(ui, 12.0);
                        let (eq_r, eq_resp) = ui.allocate_exact_size(vec2(w, 46.0), Sense::click());
                        paint_icon(ui.painter(), pos2(32.0, eq_r.center().y), 18.0, Icon::Equalizer, p.accent);
                        ui.painter().text(pos2(56.0, eq_r.center().y), Align2::LEFT_CENTER, "10-Band Equalizer (Lokal & Radio)", font_medium(14.0), Color32::WHITE);
                        if eq_resp.clicked() {
                            app.profile_sheet_open = false;
                            app.eq_sheet_open = true;
                        }

                        let (pr_r, pr_resp) = ui.allocate_exact_size(vec2(w, 46.0), Sense::click());
                        ui.painter().text(pos2(24.0, pr_r.center().y), Align2::LEFT_CENTER, "Datenschutz, Lizenzen & Drittanbieter", font_medium(14.0), p.text_secondary);
                        paint_icon(ui.painter(), pos2(w - 28.0, pr_r.center().y), 14.0, Icon::ChevronRight, p.text_secondary);
                        if pr_resp.clicked() {
                            app.profile_sheet_open = false;
                            app.privacy_sheet_open = true;
                        }

                        vspace(ui, bottom_inset + 20.0);
                    });
            });
        });
}

fn render_privacy_sheet(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    p: LookPalette,
    screen: Rect,
    bottom_inset: f32,
) {
    egui::Area::new(Id::new("privacy_scrim"))
        .order(Order::Foreground)
        .fixed_pos(screen.left_top())
        .show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(r, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(0, 0, 0, 175));
            if resp.clicked() {
                app.privacy_sheet_open = false;
            }
        });

    let h = (screen.height() * 0.72).clamp(400.0, 580.0);
    let rect = Rect::from_min_max(pos2(screen.left(), screen.bottom() - h), screen.right_bottom());

    egui::Area::new(Id::new("privacy_sheet"))
        .order(Order::Tooltip)
        .fixed_pos(rect.left_top())
        .show(ctx, |ui| {
            ui.painter().rect_filled(rect, CornerRadius { nw: 20, ne: 20, sw: 0, se: 0 }, p.sheet_bg);
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rect), |ui| {
                ScrollArea::vertical()
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        let w = rect.width();
                        vspace(ui, 18.0);
                        ui.horizontal(|ui| {
                            ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                            ui.vertical(|ui| {
                                ui.label(egui::RichText::new("Datenschutz & Drittanbieter").font(font_bold(19.0)).color(Color32::WHITE));
                                vspace(ui, 12.0);
                                ui.allocate_ui(vec2(w - 40.0, 260.0), |ui| {
                                    ui.label(
                                        egui::RichText::new(
                                            "• Keine ZeroLog-Telemetrie, kein ZeroLog-Konto, kein Tracking.\n\
                                             • OAuth-Tokens werden ausschliesslich im Android Keystore (AES-256-GCM) gespeichert — niemals im Klartext.\n\
                                             • Beim Trennen werden lokale Tokens & Metadaten sofort gelöscht.\n\
                                             • Drittanbieter (Spotify, Google/YouTube) erheben gemäss ihren eigenen Richtlinien Daten, wenn du dein Konto verbindest.\n\
                                             • Kontakt für Rechteinhaber, Compliance & Sicherheit: info@zerolog.ch\n\
                                             • Lizenz: MIT (ZeroLog-Code); Schriften: Figtree & JetBrains Mono (SIL OFL 1.1).",
                                        )
                                        .font(font_regular(13.0))
                                        .color(p.text_secondary),
                                    );
                                });
                                vspace(ui, 14.0);
                                ui.horizontal(|ui| {
                                    if small_pill_button(ui, "Spotify Rechte widerrufen", p.surface_2, Color32::WHITE, None).clicked() {
                                        open_external_url("https://www.spotify.com/account/apps/");
                                    }
                                    ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                                    if small_pill_button(ui, "Google Rechte widerrufen", p.surface_2, Color32::WHITE, None).clicked() {
                                        open_external_url("https://myaccount.google.com/permissions");
                                    }
                                });
                            });
                        });
                        vspace(ui, bottom_inset + 24.0);
                    });
            });
        });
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
                if small_pill_button(ui, "Verbinden", Color32::WHITE, Color32::BLACK, None).clicked() {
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
                        let allowed = app.is_local_dsp_allowed();
                        vspace(ui, 16.0);
                        ui.horizontal(|ui| {
                            ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                            ui.label(egui::RichText::new("10-Band Equalizer").font(font_bold(18.0)).color(Color32::WHITE));
                            ui.allocate_exact_size(vec2((w - 250.0).max(16.0), 1.0), Sense::hover());
                            if allowed
                                && small_pill_button(
                                    ui,
                                    if app.eq_enabled { "Aktiv" } else { "Aus" },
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
                        if !allowed {
                            vspace(ui, 8.0);
                            ui.horizontal(|ui| {
                                ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                                ui.label(egui::RichText::new("Deaktiviert für Drittanbieter-Streams (nur lokale Dateien & Radio).").font(font_regular(12.5)).color(p.text_secondary));
                            });
                        } else {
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
                                if small_pill_button(ui, "Studio", p.surface_2, Color32::WHITE, None).clicked() {
                                    app.apply_eq_preset([2.5, 1.5, 0.0, 0.0, 0.5, 1.5, 2.0, 2.5, 2.0, 1.5]);
                                }
                            });
                            vspace(ui, 12.0);
                            for (idx, &hz) in EQ_BAND_FREQUENCIES_HZ.iter().enumerate() {
                                let lbl = if hz >= 1000.0 { format!("{:.0} kHz", hz / 1000.0) } else { format!("{hz:.0} Hz") };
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
                                    ui.painter().text(vr.right_center(), Align2::RIGHT_CENTER, format!("{:+.1}", app.eq_gains_db[idx]), font_mono(11.0), Color32::WHITE);
                                });
                            }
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
            paint_single_line_ellipsis(ui.painter(), pos2(r.left() + 14.0, r.top() + 13.0), bar_w - 28.0, &msg, font_medium(13.0), Color32::WHITE);
        });
    ctx.request_repaint_after(std::time::Duration::from_millis(250));
}
