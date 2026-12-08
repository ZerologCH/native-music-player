//! Three Familiar, Original ZeroLog Widescreen Desktop Layouts (`Library`, `Discovery`, `Classic`)
//! with Strict Provider Separation, First-Connect Disclosure, In-App Privacy Modal, and Neutral Naming.

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, Id, Order, Rect, ScrollArea, Sense, Stroke,
    StrokeKind, TextEdit, Ui,
};
use nmp_audio::{EQ_BAND_FREQUENCIES_HZ, EQ_MAX_GAIN_DB, EQ_MIN_GAIN_DB};
use nmp_core::{LayoutMode, ProviderId, Track};
use nmp_ui::format_duration_ms;

use crate::app::{ClassicSubTab, DesktopNavTab, NativeMusicPlayerApp};
use crate::connectors::{ActiveWorkspace, ConnectionState, PlaybackDomain};
use crate::theme::{
    blend_color, font_bold, font_medium, font_mono, font_mono_medium, font_regular, font_semibold,
    palette_for_look, LookPalette,
};
use crate::widgets::{
    circle_icon_button, filter_chip, interactive_scrubber, paint_cover_art, paint_icon,
    paint_liked_songs_art, paint_single_line_ellipsis, paint_two_line_text,
    paint_vertical_gradient_2, paint_vertical_gradient_3, pill_action_button, small_pill_button,
    vspace, ChipStyle, Icon,
};

pub fn render_desktop_shell(app: &mut NativeMusicPlayerApp, ctx: &egui::Context) {
    let p = palette_for_look(app.layout);
    let screen = ctx.screen_rect();

    if app.now_playing_open {
        render_desktop_now_playing(app, ctx, p, screen);
        if app.eq_modal_open {
            render_eq_modal(app, ctx, p, screen);
        }
        render_toast(app, ctx, screen, 28.0);
        return;
    }

    if app.should_show_welcome() {
        render_desktop_welcome(app, ctx, p, screen);
        if app.profile_modal_open {
            render_profile_modal(app, ctx, p, screen);
        }
        if app.privacy_modal_open {
            render_privacy_modal(app, ctx, p, screen);
        }
        render_toast(app, ctx, screen, 28.0);
        return;
    }

    let bottom_h = match app.layout {
        LayoutMode::Library => 84.0,
        LayoutMode::Discovery => 74.0,
        LayoutMode::Classic => 76.0,
    };

    render_desktop_bottom_bar(app, ctx, p, bottom_h);

    match app.layout {
        LayoutMode::Library => render_library_desktop(app, ctx, p),
        LayoutMode::Discovery => render_discovery_desktop(app, ctx, p),
        LayoutMode::Classic => render_classic_desktop(app, ctx, p),
    }

    if app.profile_modal_open {
        render_profile_modal(app, ctx, p, screen);
    }
    if app.privacy_modal_open {
        render_privacy_modal(app, ctx, p, screen);
    }
    if app.eq_modal_open {
        render_eq_modal(app, ctx, p, screen);
    }
    render_toast(app, ctx, screen, bottom_h + 16.0);
}

// ============================================================================
// 1. MINIMALIST WELCOME + FIRST-CONNECT DISCLOSURE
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

            let av_rect = Rect::from_center_size(pos2(screen.right() - 34.0, screen.top() + 34.0), vec2(34.0, 34.0));
            ui.painter().circle_filled(av_rect.center(), 17.0, p.accent);
            ui.painter().text(av_rect.center(), Align2::CENTER_CENTER, "Z", font_bold(15.0), p.on_accent);
            if ui.interact(av_rect, Id::new("welcome_avatar"), Sense::click()).clicked() {
                app.profile_modal_open = true;
            }

            let card_w = 450.0_f32.min(screen.width() - 48.0);
            let card_h = 490.0;
            let card_rect = Rect::from_center_size(screen.center(), vec2(card_w, card_h));

            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(card_rect), |ui| {
                ui.vertical(|ui| {
                    let (mark, _) = ui.allocate_exact_size(vec2(52.0, 52.0), Sense::hover());
                    ui.painter().circle_filled(mark.center(), 26.0, p.accent);
                    paint_icon(ui.painter(), mark.center(), 24.0, Icon::MusicNote, p.on_accent);

                    vspace(ui, 20.0);
                    ui.label(egui::RichText::new("ZeroLog Music").font(font_bold(34.0)).color(Color32::WHITE));
                    vspace(ui, 6.0);
                    ui.label(
                        egui::RichText::new(
                            "Freier nativer Rust-Musikplayer — lokal, schnell, null Electron, null Telemetrie.",
                        )
                        .font(font_regular(14.5))
                        .color(Color32::from_rgb(0xB3, 0xB3, 0xB3)),
                    );

                    vspace(ui, 26.0);

                    if pill_action_button(
                        ui,
                        card_w,
                        50.0,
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
                        card_w,
                        50.0,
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

                    vspace(ui, 16.0);
                    ui.label(
                        egui::RichText::new(
                            "Unabhängiger Open-Source-Player (MIT), nicht verbunden mit Spotify, Google/YouTube oder VideoLAN. Dienstbedingungen & Abos gelten unverändert.",
                        )
                        .font(font_regular(11.5))
                        .color(Color32::from_rgb(0x88, 0x88, 0x8E)),
                    );
                    vspace(ui, 10.0);
                    ui.horizontal(|ui| {
                        if small_pill_button(ui, "Datenschutz", p.surface_1, p.text_secondary, None).clicked() {
                            app.privacy_modal_open = true;
                        }
                        ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                        if small_pill_button(ui, "Spotify Terms", p.surface_1, p.text_secondary, None).clicked() {
                            let _ = webbrowser::open("https://developer.spotify.com/terms");
                        }
                        ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                        if small_pill_button(ui, "YouTube Terms", p.surface_1, p.text_secondary, None).clicked() {
                            let _ = webbrowser::open("https://www.youtube.com/t/terms");
                        }
                    });

                    vspace(ui, 14.0);
                    let (skip_r, skip_resp) = ui.allocate_exact_size(vec2(card_w, 34.0), Sense::click());
                    ui.painter().text(
                        skip_r.center(),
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
        });
}

fn render_desktop_workspace_pills(app: &mut NativeMusicPlayerApp, ui: &mut Ui, p: LookPalette, style: ChipStyle) {
    ui.horizontal(|ui| {
        for (ws, lbl) in [
            (ActiveWorkspace::LocalAndRadio, "Lokal & Radio"),
            (ActiveWorkspace::Spotify, "Spotify"),
            (ActiveWorkspace::YouTube, "YouTube"),
        ] {
            if filter_chip(ui, lbl, app.workspace == ws, style, p.accent).clicked() {
                app.switch_workspace(ws);
            }
            ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
        }
    });
}

// ============================================================================
// 2. LAYOUT A — LIBRARY DESKTOP (Bento Frame + Left Sidebar + Stage)
// ============================================================================

fn render_library_desktop(app: &mut NativeMusicPlayerApp, ctx: &egui::Context, p: LookPalette) {
    egui::TopBottomPanel::top("lib_desktop_top")
        .exact_height(58.0)
        .frame(egui::Frame::NONE.fill(Color32::BLACK))
        .show(ctx, |ui| {
            let rect = ui.max_rect();
            let cy = rect.center().y;

            let home_c = pos2(rect.left() + 34.0, cy);
            let home_r = Rect::from_center_size(home_c, vec2(40.0, 40.0));
            ui.painter().circle_filled(home_c, 20.0, Color32::from_rgb(0x1F, 0x1F, 0x1F));
            paint_icon(ui.painter(), home_c, 19.0, Icon::HomeFilled, Color32::WHITE);
            if ui.interact(home_r, Id::new("lib_top_home"), Sense::click()).clicked() {
                app.nav_tab = DesktopNavTab::Home;
                app.open_playlist_index = None;
            }

            let sw = (rect.width() * 0.42).clamp(240.0, 460.0);
            let sr = Rect::from_center_size(pos2(rect.center().x, cy), vec2(sw, 42.0));
            ui.painter().rect_filled(sr, CornerRadius::same(21), Color32::from_rgb(0x1F, 0x1F, 0x1F));
            paint_icon(ui.painter(), pos2(sr.left() + 20.0, cy), 17.0, Icon::Search, p.text_secondary);
            let er = Rect::from_min_max(pos2(sr.left() + 38.0, sr.top() + 7.0), pos2(sr.right() - 20.0, sr.bottom() - 7.0));
            let mut do_search = false;
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(er), |ui| {
                let r = ui.add(
                    TextEdit::singleline(&mut app.search_query)
                        .frame(false)
                        .font(font_regular(14.0))
                        .text_color(Color32::WHITE)
                        .hint_text(egui::RichText::new("Suchen im aktiven Dienst…").font(font_regular(14.0)).color(p.text_secondary))
                        .desired_width(er.width()),
                );
                if r.gained_focus() || r.changed() {
                    app.nav_tab = DesktopNavTab::Search;
                    app.open_playlist_index = None;
                }
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    do_search = true;
                }
            });
            if do_search {
                app.run_workspace_search();
            }

            let av_rect = Rect::from_center_size(pos2(rect.right() - 28.0, cy), vec2(34.0, 34.0));
            ui.painter().circle_filled(av_rect.center(), 17.0, p.accent);
            ui.painter().text(av_rect.center(), Align2::CENTER_CENTER, app.avatar_initial(), font_bold(14.0), Color32::BLACK);
            if ui.interact(av_rect, Id::new("lib_top_avatar"), Sense::click()).clicked() {
                app.profile_modal_open = true;
            }
        });

    egui::SidePanel::left("lib_desktop_sidebar")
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
                    ui.label(egui::RichText::new("Bibliothek").font(font_bold(15.0)).color(p.text_secondary));
                });
                vspace(ui, 10.0);
                ScrollArea::vertical()
                    .id_salt("lib_sb_scroll")
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        let w = card.width();
                        let tracks = app.workspace_tracks_cloned();
                        if !tracks.is_empty() {
                            let (r, resp) = ui.allocate_exact_size(vec2(w, 60.0), Sense::click());
                            let ar = Rect::from_min_size(pos2(r.left() + 10.0, r.top() + 6.0), vec2(48.0, 48.0));
                            paint_liked_songs_art(ui.painter(), ar, 4);
                            paint_single_line_ellipsis(ui.painter(), pos2(ar.right() + 10.0, r.top() + 13.0), w - 78.0, "Favoriten", font_semibold(14.0), Color32::WHITE);
                            paint_single_line_ellipsis(ui.painter(), pos2(ar.right() + 10.0, r.top() + 33.0), w - 78.0, &format!("{} Titel", tracks.len()), font_regular(12.0), p.text_secondary);
                            if resp.clicked() {
                                if let Some(first) = tracks.first().cloned() {
                                    app.play_track_isolated(first, tracks);
                                }
                            }
                        }
                        for (idx, pl) in app.workspace_playlists_cloned().iter().enumerate() {
                            let active = app.open_playlist_index == Some(idx);
                            let (r, resp) = ui.allocate_exact_size(vec2(w, 58.0), Sense::click());
                            if active || resp.hovered() {
                                ui.painter().rect_filled(r.shrink2(vec2(6.0, 2.0)), CornerRadius::same(6), p.surface_1);
                            }
                            let ar = Rect::from_min_size(pos2(r.left() + 10.0, r.top() + 5.0), vec2(48.0, 48.0));
                            let cover = app.playlist_cover_url(&pl.id.opaque_id);
                            let art = app.artwork.get_or_fetch(cover.as_deref(), app.rt.as_ref());
                            paint_cover_art(ui.painter(), ar, 4, art.as_ref(), &pl.name);
                            paint_single_line_ellipsis(ui.painter(), pos2(ar.right() + 10.0, r.top() + 12.0), w - 78.0, &pl.name, font_medium(14.0), if active { p.accent } else { Color32::WHITE });
                            paint_single_line_ellipsis(ui.painter(), pos2(ar.right() + 10.0, r.top() + 32.0), w - 78.0, "Playlist", font_regular(12.0), p.text_secondary);
                            if resp.clicked() {
                                app.open_playlist_by_index(idx);
                            }
                        }
                        if app.workspace == ActiveWorkspace::LocalAndRadio {
                            vspace(ui, 8.0);
                            for st in app.stations.clone().iter().take(4) {
                                let (r, resp) = ui.allocate_exact_size(vec2(w, 52.0), Sense::click());
                                if resp.hovered() {
                                    ui.painter().rect_filled(r.shrink2(vec2(6.0, 2.0)), CornerRadius::same(6), p.surface_1);
                                }
                                let ar = Rect::from_min_size(pos2(r.left() + 10.0, r.top() + 6.0), vec2(40.0, 40.0));
                                paint_cover_art(ui.painter(), ar, 4, None, &st.name);
                                paint_icon(ui.painter(), ar.center(), 16.0, Icon::Radio, Color32::WHITE);
                                paint_single_line_ellipsis(ui.painter(), pos2(ar.right() + 10.0, r.top() + 10.0), w - 70.0, &st.name, font_medium(13.0), Color32::WHITE);
                                paint_single_line_ellipsis(ui.painter(), pos2(ar.right() + 10.0, r.top() + 28.0), w - 70.0, "Live Radio", font_regular(11.5), p.text_secondary);
                                if resp.clicked() {
                                    app.play_radio_station(st.clone());
                                }
                            }
                        }
                    });
            });
        });

    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(Color32::BLACK))
        .show(ctx, |ui| {
            let outer = ui.max_rect();
            let stage = Rect::from_min_max(pos2(outer.left() + 4.0, outer.top()), pos2(outer.right() - 8.0, outer.bottom() - 8.0));
            ui.painter().rect_filled(stage, CornerRadius::same(8), p.bg);
            let dom = app.ambient_dominant_color();
            paint_vertical_gradient_2(ui.painter(), Rect::from_min_max(stage.left_top(), pos2(stage.right(), stage.top() + 220.0)), blend_color(p.bg, dom, 0.26), p.bg);

            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(stage), |ui| {
                if let Some(pl_idx) = app.open_playlist_index {
                    render_desktop_playlist_detail(app, ui, p, pl_idx);
                } else {
                    ScrollArea::vertical()
                        .id_salt("lib_stage_scroll")
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show(ui, |ui| {
                            let w = stage.width();
                            vspace(ui, 16.0);
                            ui.horizontal(|ui| {
                                ui.allocate_exact_size(vec2(24.0, 1.0), Sense::hover());
                                render_desktop_workspace_pills(app, ui, p, ChipStyle::Spotify);
                            });
                            vspace(ui, 18.0);
                            if app.nav_tab == DesktopNavTab::Search {
                                render_desktop_search_view(app, ui, p, w);
                            } else {
                                render_desktop_provider_banner(app, ui, p, w);
                                let shortcuts = app.build_shortcuts();
                                if !shortcuts.is_empty() {
                                    let cols = if w > 820.0 { 3 } else { 2 };
                                    let gap = 10.0;
                                    let tw = ((w - 48.0 - gap * (cols as f32 - 1.0)) / cols as f32).max(160.0);
                                    for row in shortcuts.chunks(cols) {
                                        ui.horizontal(|ui| {
                                            ui.allocate_exact_size(vec2(24.0, 56.0), Sense::hover());
                                            for (ci, item) in row.iter().enumerate() {
                                                let (rect, resp) = ui.allocate_exact_size(vec2(tw, 56.0), Sense::click());
                                                ui.painter().rect_filled(rect, CornerRadius::same(4), if resp.hovered() { p.surface_3 } else { p.surface_2 });
                                                let ar = Rect::from_min_size(rect.left_top(), vec2(56.0, 56.0));
                                                if item.is_liked_tile {
                                                    paint_liked_songs_art(ui.painter(), ar, 4);
                                                } else {
                                                    let art = app.artwork.get_or_fetch(item.cover_url.as_deref(), app.rt.as_ref());
                                                    paint_cover_art(ui.painter(), ar, 4, art.as_ref(), &item.title);
                                                }
                                                paint_two_line_text(ui.painter(), Rect::from_min_max(pos2(ar.right() + 12.0, rect.top() + 6.0), pos2(rect.right() - 10.0, rect.bottom() - 6.0)), &item.title, font_bold(13.5), Color32::WHITE);
                                                if resp.clicked() {
                                                    app.activate_shortcut(item);
                                                }
                                                if ci + 1 < row.len() {
                                                    ui.allocate_exact_size(vec2(gap, 56.0), Sense::hover());
                                                }
                                            }
                                        });
                                        vspace(ui, gap);
                                    }
                                    vspace(ui, 22.0);
                                }
                                render_desktop_playlists_carousel(app, ui, p, "Deine Playlists", 4);
                                render_desktop_tracks_carousel(app, ui, p, "Titel", 4);
                                if app.workspace == ActiveWorkspace::LocalAndRadio {
                                    render_desktop_radio_carousel(app, ui, p);
                                }
                            }
                            vspace(ui, 28.0);
                        });
                }
            });
        });
}

// ============================================================================
// 3. LAYOUT B — DISCOVERY DESKTOP (OLED Ambient Wash + Slim Rail + 4-Row Picks)
// ============================================================================

fn render_discovery_desktop(app: &mut NativeMusicPlayerApp, ctx: &egui::Context, p: LookPalette) {
    egui::TopBottomPanel::top("disc_desktop_top")
        .exact_height(62.0)
        .frame(egui::Frame::NONE.fill(p.bg))
        .show(ctx, |ui| {
            let rect = ui.max_rect();
            let cy = rect.center().y;
            let badge = Rect::from_center_size(pos2(rect.left() + 30.0, cy), vec2(26.0, 26.0));
            ui.painter().rect_filled(badge, CornerRadius::same(7), Color32::from_rgba_unmultiplied(255, 255, 255, 24));
            paint_icon(ui.painter(), badge.center(), 14.0, Icon::MusicNote, Color32::WHITE);
            ui.painter().text(pos2(badge.right() + 10.0, cy), Align2::LEFT_CENTER, "ZeroLog", font_bold(19.0), Color32::WHITE);

            let sw = (rect.width() * 0.42).clamp(240.0, 480.0);
            let sr = Rect::from_min_size(pos2(220.0, cy - 20.0), vec2(sw, 40.0));
            ui.painter().rect(sr, CornerRadius::same(8), Color32::from_rgba_unmultiplied(255, 255, 255, 22), Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 28)), StrokeKind::Inside);
            paint_icon(ui.painter(), pos2(sr.left() + 18.0, cy), 16.0, Icon::Search, p.text_secondary);
            let er = Rect::from_min_max(pos2(sr.left() + 36.0, sr.top() + 7.0), pos2(sr.right() - 16.0, sr.bottom() - 7.0));
            let mut do_search = false;
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(er), |ui| {
                let r = ui.add(
                    TextEdit::singleline(&mut app.search_query)
                        .frame(false)
                        .font(font_regular(14.0))
                        .text_color(Color32::WHITE)
                        .hint_text(egui::RichText::new("Suchen im aktiven Dienst…").font(font_regular(14.0)).color(p.text_secondary))
                        .desired_width(er.width()),
                );
                if r.gained_focus() || r.changed() {
                    app.nav_tab = DesktopNavTab::Search;
                    app.open_playlist_index = None;
                }
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    do_search = true;
                }
            });
            if do_search {
                app.run_workspace_search();
            }

            let av_r = Rect::from_center_size(pos2(rect.right() - 28.0, cy), vec2(32.0, 32.0));
            ui.painter().circle_filled(av_r.center(), 16.0, Color32::from_rgb(0x7E, 0x57, 0xC2));
            ui.painter().text(av_r.center(), Align2::CENTER_CENTER, app.avatar_initial(), font_bold(13.5), Color32::WHITE);
            if ui.interact(av_r, Id::new("disc_top_avatar"), Sense::click()).clicked() {
                app.profile_modal_open = true;
            }
        });

    egui::SidePanel::left("disc_desktop_rail")
        .exact_width(206.0)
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
                ui.painter().text(pos2(r.left() + 52.0, r.center().y), Align2::LEFT_CENTER, label, font_medium(14.5), if active { Color32::WHITE } else { p.text_secondary });
                if resp.clicked() {
                    app.nav_tab = tab;
                    app.open_playlist_index = None;
                }
            }
        });

    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(p.bg))
        .show(ctx, |ui| {
            let full = ui.max_rect();
            let dom = app.ambient_dominant_color();
            paint_vertical_gradient_3(ui.painter(), Rect::from_min_max(full.left_top(), pos2(full.right(), full.top() + 290.0)), blend_color(p.bg, dom, 0.34), blend_color(p.bg, dom, 0.12), 0.55, p.bg);

            if let Some(pl_idx) = app.open_playlist_index {
                render_desktop_playlist_detail(app, ui, p, pl_idx);
            } else {
                ScrollArea::vertical()
                    .id_salt("disc_stage_scroll")
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        let w = full.width();
                        vspace(ui, 14.0);
                        ui.horizontal(|ui| {
                            ui.allocate_exact_size(vec2(24.0, 1.0), Sense::hover());
                            render_desktop_workspace_pills(app, ui, p, ChipStyle::YtGlass);
                        });
                        vspace(ui, 20.0);
                        if app.nav_tab == DesktopNavTab::Search {
                            render_desktop_search_view(app, ui, p, w);
                        } else {
                            render_desktop_provider_banner(app, ui, p, w);
                            let tracks = app.workspace_tracks_cloned();
                            if !tracks.is_empty() {
                                render_desktop_tracks_carousel(app, ui, p, "Direkt abspielen", 8);
                            }
                            render_desktop_playlists_carousel(app, ui, p, "Deine Playlists", 8);
                            if app.workspace == ActiveWorkspace::LocalAndRadio {
                                render_desktop_radio_carousel(app, ui, p);
                            }
                        }
                        vspace(ui, 28.0);
                    });
            }
        });
}

// ============================================================================
// 4. LAYOUT C — CLASSIC DESKTOP (Dense Table + Mono Codec Badges + Amber Accent)
// ============================================================================

fn render_classic_desktop(app: &mut NativeMusicPlayerApp, ctx: &egui::Context, p: LookPalette) {
    egui::TopBottomPanel::top("cl_desktop_top")
        .exact_height(56.0)
        .frame(egui::Frame::NONE.fill(p.surface_1))
        .show(ctx, |ui| {
            let rect = ui.max_rect();
            let cy = rect.center().y;
            paint_icon(ui.painter(), pos2(26.0, cy), 20.0, Icon::Equalizer, p.accent);
            ui.painter().text(pos2(46.0, cy), Align2::LEFT_CENTER, "Classic", font_bold(18.0), Color32::WHITE);

            let tabs = [
                (ClassicSubTab::Tracks, "TITEL"),
                (ClassicSubTab::Playlists, "PLAYLISTS"),
                (ClassicSubTab::Radio, "RADIO"),
            ];
            let mut tx = 148.0;
            for (sub, lbl) in tabs {
                let active = app.classic_sub_tab == sub && app.nav_tab != DesktopNavTab::Search;
                let r = Rect::from_min_size(pos2(tx, rect.top()), vec2(88.0, rect.height()));
                ui.painter().text(r.center(), Align2::CENTER_CENTER, lbl, if active { font_bold(12.5) } else { font_medium(12.5) }, if active { p.accent } else { p.text_secondary });
                if active {
                    ui.painter().rect_filled(Rect::from_min_max(pos2(r.left() + 8.0, r.bottom() - 2.5), pos2(r.right() - 8.0, r.bottom())), CornerRadius::ZERO, p.accent);
                }
                if ui.interact(r, Id::new(("cl_d_tab", lbl)), Sense::click()).clicked() {
                    app.classic_sub_tab = sub;
                    app.nav_tab = DesktopNavTab::Home;
                    app.open_playlist_index = None;
                }
                tx += 92.0;
            }

            let shuf_r = Rect::from_center_size(pos2(rect.right() - 96.0, cy), vec2(96.0, 32.0));
            ui.painter().rect_filled(shuf_r, CornerRadius::same(16), p.accent);
            ui.painter().text(shuf_r.center(), Align2::CENTER_CENTER, "Shuffle", font_bold(12.5), p.on_accent);
            if ui.interact(shuf_r, Id::new("cl_d_shuf"), Sense::click()).clicked() {
                app.play_shuffle_workspace();
            }

            let av_r = Rect::from_center_size(pos2(rect.right() - 28.0, cy), vec2(30.0, 30.0));
            ui.painter().circle_filled(av_r.center(), 15.0, p.accent);
            ui.painter().text(av_r.center(), Align2::CENTER_CENTER, app.avatar_initial(), font_bold(13.0), p.on_accent);
            if ui.interact(av_r, Id::new("cl_d_avatar"), Sense::click()).clicked() {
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
                    .id_salt("cl_table_scroll")
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        vspace(ui, 12.0);
                        ui.horizontal(|ui| {
                            ui.allocate_exact_size(vec2(24.0, 1.0), Sense::hover());
                            render_desktop_workspace_pills(app, ui, p, ChipStyle::Spotify);
                        });
                        vspace(ui, 12.0);

                        match app.classic_sub_tab {
                            ClassicSubTab::Tracks => {
                                render_desktop_provider_banner(app, ui, p, w);
                                let tracks = app.workspace_tracks_cloned();
                                if !tracks.is_empty() {
                                    render_desktop_tracks_table(app, ui, p, w, &tracks, true);
                                }
                            }
                            ClassicSubTab::Playlists => {
                                render_desktop_provider_banner(app, ui, p, w);
                                render_desktop_playlists_carousel(app, ui, p, "Playlists", 4);
                            }
                            ClassicSubTab::Radio => {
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
                        }
                        vspace(ui, 24.0);
                    });
            }
        });
}

// ============================================================================
// 5. SHARED COMPONENTS + BOTTOM BAR + MODALS
// ============================================================================

fn render_desktop_provider_banner(app: &mut NativeMusicPlayerApp, ui: &mut Ui, p: LookPalette, w: f32) {
    let bw = (w - 48.0).max(280.0);
    match app.workspace {
        ActiveWorkspace::Spotify if !app.is_spotify_connected() => {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(24.0, 1.0), Sense::hover());
                let (r, _) = ui.allocate_exact_size(vec2(bw, 72.0), Sense::hover());
                ui.painter().rect_filled(r, CornerRadius::same(10), p.surface_1);
                let note = match &app.spotify_state {
                    ConnectionState::Unavailable(m) | ConnectionState::Denied(m) => m.as_str(),
                    ConnectionState::Cancelled => "Spotify-Anmeldung abgebrochen.",
                    _ => "Offizielles Spotify OAuth 2.0 PKCE — keine manuellen Keys nötig.",
                };
                ui.painter().text(pos2(r.left() + 18.0, r.center().y - 10.0), Align2::LEFT_CENTER, "Spotify verbinden", font_semibold(15.0), Color32::WHITE);
                paint_single_line_ellipsis(ui.painter(), pos2(r.left() + 18.0, r.center().y + 6.0), bw - 290.0, note, font_regular(12.0), p.text_secondary);
                let bx = Rect::from_min_max(pos2(r.right() - 260.0, r.top() + 20.0), pos2(r.right() - 16.0, r.bottom() - 20.0));
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(bx), |ui| {
                    ui.horizontal(|ui| {
                        if small_pill_button(ui, "Connect Spotify", Color32::from_rgb(0x1E, 0xD7, 0x60), Color32::BLACK, None).clicked() {
                            app.start_spotify_one_click_login();
                        }
                        ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                        if small_pill_button(ui, "Öffnen", p.surface_2, Color32::WHITE, None).clicked() {
                            let _ = webbrowser::open("https://open.spotify.com/");
                        }
                    });
                });
            });
            vspace(ui, 18.0);
        }
        ActiveWorkspace::YouTube if !app.is_youtube_connected() => {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(24.0, 1.0), Sense::hover());
                let (r, _) = ui.allocate_exact_size(vec2(bw, 72.0), Sense::hover());
                ui.painter().rect_filled(r, CornerRadius::same(10), p.surface_1);
                let note = match &app.youtube_state {
                    ConnectionState::Unavailable(m) | ConnectionState::Denied(m) => m.as_str(),
                    ConnectionState::Cancelled => "YouTube-Anmeldung abgebrochen.",
                    _ => "Offizielles Google OAuth 2.0 — keine Cookies, keine manuellen Keys.",
                };
                ui.painter().text(pos2(r.left() + 18.0, r.center().y - 10.0), Align2::LEFT_CENTER, "YouTube Music verbinden", font_semibold(15.0), Color32::WHITE);
                paint_single_line_ellipsis(ui.painter(), pos2(r.left() + 18.0, r.center().y + 6.0), bw - 310.0, note, font_regular(12.0), p.text_secondary);
                let bx = Rect::from_min_max(pos2(r.right() - 290.0, r.top() + 20.0), pos2(r.right() - 16.0, r.bottom() - 20.0));
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(bx), |ui| {
                    ui.horizontal(|ui| {
                        if small_pill_button(ui, "Connect YouTube Music", Color32::WHITE, Color32::BLACK, None).clicked() {
                            app.start_youtube_one_click_login();
                        }
                        ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                        if small_pill_button(ui, "Öffnen", p.surface_2, Color32::WHITE, None).clicked() {
                            let _ = webbrowser::open("https://music.youtube.com/");
                        }
                    });
                });
            });
            vspace(ui, 18.0);
        }
        ActiveWorkspace::LocalAndRadio if app.local_tracks.is_empty() => {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(24.0, 1.0), Sense::hover());
                if small_pill_button(ui, "PC-Musikordner scannen", p.surface_2, Color32::WHITE, None).clicked() {
                    app.scan_local_music();
                }
            });
            vspace(ui, 16.0);
        }
        _ => {}
    }
}

fn render_desktop_playlists_carousel(app: &mut NativeMusicPlayerApp, ui: &mut Ui, p: LookPalette, heading: &str, radius: u8) {
    let playlists = app.workspace_playlists_cloned();
    if playlists.is_empty() {
        return;
    }
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(24.0, 1.0), Sense::hover());
        ui.label(egui::RichText::new(heading).font(font_bold(22.0)).color(Color32::WHITE));
    });
    vspace(ui, 12.0);
    ScrollArea::horizontal()
        .id_salt(("d_pl_car", app.workspace as u8))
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
                        paint_single_line_ellipsis(ui.painter(), pos2(r.left(), ar.bottom() + 28.0), cw, pl.owner.as_deref().unwrap_or("Playlist"), font_regular(12.5), p.text_secondary);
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

fn render_desktop_tracks_carousel(app: &mut NativeMusicPlayerApp, ui: &mut Ui, p: LookPalette, heading: &str, radius: u8) {
    let tracks = app.workspace_tracks_cloned();
    if tracks.is_empty() {
        return;
    }
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(24.0, 1.0), Sense::hover());
        ui.label(egui::RichText::new(heading).font(font_bold(22.0)).color(Color32::WHITE));
    });
    vspace(ui, 12.0);
    ScrollArea::horizontal()
        .id_salt(("d_tr_car", app.workspace as u8))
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
                        app.play_track_isolated(track.clone(), tracks.clone());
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
    for chunk in [app.stations.clone()] {
        ScrollArea::horizontal()
            .id_salt("d_radio_car")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.allocate_exact_size(vec2(24.0, 1.0), Sense::hover());
                    for st in &chunk {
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
}

fn render_desktop_playlist_detail(app: &mut NativeMusicPlayerApp, ui: &mut Ui, p: LookPalette, pl_idx: usize) {
    let Some(pl) = app.workspace_playlists_cloned().get(pl_idx).cloned() else {
        app.open_playlist_index = None;
        return;
    };
    let w = ui.available_width();
    let tracks = app.active_playlist_tracks.clone();

    ScrollArea::vertical()
        .id_salt("d_pl_detail")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            let cover = app.playlist_cover_url(&pl.id.opaque_id);
            let dom = app
                .artwork
                .dominant_for(cover.as_deref())
                .unwrap_or_else(|| crate::theme::fallback_art_colors(&pl.name).0);
            paint_vertical_gradient_2(ui.painter(), Rect::from_min_size(ui.cursor().left_top(), vec2(w, 240.0)), blend_color(p.bg, dom, 0.45), p.bg);

            vspace(ui, 16.0);
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(16.0, 36.0), Sense::hover());
                if circle_icon_button(ui, 36.0, Color32::from_rgba_unmultiplied(0, 0, 0, 110), Icon::ChevronLeft, 18.0, Color32::WHITE).clicked() {
                    app.open_playlist_index = None;
                }
            });
            vspace(ui, 10.0);
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(24.0, 176.0), Sense::hover());
                let (ar, _) = ui.allocate_exact_size(vec2(176.0, 176.0), Sense::hover());
                let art = app.artwork.get_or_fetch(cover.as_deref(), app.rt.as_ref());
                paint_cover_art(ui.painter(), ar, 6, art.as_ref(), &pl.name);
                ui.allocate_exact_size(vec2(22.0, 1.0), Sense::hover());
                ui.vertical(|ui| {
                    vspace(ui, 30.0);
                    ui.label(egui::RichText::new(&pl.name).font(font_bold(30.0)).color(Color32::WHITE));
                    vspace(ui, 12.0);
                    if circle_icon_button(ui, 50.0, p.accent, Icon::Play, 22.0, p.on_accent).clicked() {
                        if let Some(first) = tracks.first().cloned() {
                            app.play_track_isolated(first, tracks.clone());
                        }
                    }
                });
            });
            vspace(ui, 18.0);
            render_desktop_tracks_table(app, ui, p, w, &tracks, app.layout == LayoutMode::Classic);
            vspace(ui, 24.0);
        });
}

fn render_desktop_tracks_table(app: &mut NativeMusicPlayerApp, ui: &mut Ui, p: LookPalette, w: f32, tracks: &[Track], dense: bool) {
    let row_h = if dense { 44.0 } else { 54.0 };
    let art_s = if dense { 32.0 } else { 40.0 };
    for (idx, track) in tracks.iter().enumerate() {
        let (r, resp) = ui.allocate_exact_size(vec2(w, row_h), Sense::click());
        if ui.is_rect_visible(r) {
            if resp.hovered() {
                ui.painter().rect_filled(r.shrink2(vec2(12.0, 1.0)), CornerRadius::same(4), p.surface_1);
            }
            let active = app.is_track_active(track);
            ui.painter().text(pos2(r.left() + 28.0, r.center().y), Align2::LEFT_CENTER, format!("{}", idx + 1), font_mono(12.0), if active { p.accent } else { p.text_muted });
            let ar = Rect::from_min_size(pos2(r.left() + 56.0, r.center().y - art_s * 0.5), vec2(art_s, art_s));
            let cover = crate::app::track_artwork_url(track);
            let art = app.artwork.get_or_fetch(cover.as_deref(), app.rt.as_ref());
            paint_cover_art(ui.painter(), ar, 3, art.as_ref(), &track.title);
            let tx = ar.right() + 12.0;
            let tw = (w - tx - 140.0).max(120.0);
            paint_single_line_ellipsis(ui.painter(), pos2(tx, r.top() + row_h * 0.16), tw, &track.title, font_medium(14.0), if active { p.accent } else { Color32::WHITE });
            paint_single_line_ellipsis(ui.painter(), pos2(tx, r.top() + row_h * 0.54), tw, &track.artist, font_regular(12.0), p.text_secondary);
            let dur = if track.duration_ms > 0 { format_duration_ms(track.duration_ms) } else { "--:--".to_string() };
            ui.painter().text(pos2(r.right() - 28.0, r.center().y), Align2::RIGHT_CENTER, dur, font_mono_medium(12.0), p.text_secondary);
            if dense {
                let badge = match track.id.provider {
                    ProviderId::YouTubeMusic => "YT",
                    ProviderId::Spotify => "SPOT",
                    ProviderId::Local => track.codec.as_deref().unwrap_or("PCM"),
                    _ => "AUDIO",
                };
                ui.painter().text(pos2(r.right() - 88.0, r.center().y), Align2::RIGHT_CENTER, badge, font_mono(10.5), p.accent);
            }
        }
        if resp.clicked() {
            app.play_track_isolated(track.clone(), tracks.to_vec());
        }
    }
}

fn render_desktop_search_view(app: &mut NativeMusicPlayerApp, ui: &mut Ui, p: LookPalette, w: f32) {
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(24.0, 1.0), Sense::hover());
        ui.label(egui::RichText::new("Suche").font(font_bold(24.0)).color(Color32::WHITE));
        if !app.search_query.trim().is_empty() {
            ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
            if small_pill_button(ui, "Suchen", p.accent, p.on_accent, None).clicked() {
                app.run_workspace_search();
            }
        }
    });
    vspace(ui, 16.0);
    let results = app.workspace_search_tracks();
    if !results.is_empty() {
        render_desktop_tracks_table(app, ui, p, w, &results, app.layout == LayoutMode::Classic);
    } else {
        render_desktop_provider_banner(app, ui, p, w);
    }
}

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

            if matches!(app.layout, LayoutMode::Discovery | LayoutMode::Classic) {
                let col = if app.layout == LayoutMode::Classic { p.accent } else { Color32::WHITE };
                ui.painter().rect_filled(Rect::from_min_max(rect.left_top(), pos2(rect.right(), rect.top() + 3.0)), CornerRadius::ZERO, Color32::from_rgba_unmultiplied(255, 255, 255, 35));
                ui.painter().rect_filled(Rect::from_min_max(rect.left_top(), pos2(rect.left() + rect.width() * frac, rect.top() + 3.0)), CornerRadius::ZERO, col);
            }

            let cy = rect.center().y;
            let title = app.active_title.clone().unwrap_or_else(|| "Bereit zur Wiedergabe".to_string());
            let sub = app.active_subtitle.clone().unwrap_or_else(|| "Wähle einen Titel oder Live-Radio".to_string());
            let cover = app.active_artwork_uri.clone();

            let ar = Rect::from_min_size(pos2(rect.left() + 16.0, cy - 26.0), vec2(52.0, 52.0));
            let art = app.artwork.get_or_fetch(cover.as_deref(), app.rt.as_ref());
            paint_cover_art(ui.painter(), ar, 4, art.as_ref(), &title);
            let ltw = (rect.width() * 0.24).clamp(110.0, 260.0);
            paint_single_line_ellipsis(ui.painter(), pos2(ar.right() + 12.0, cy - 16.0), ltw, &title, font_semibold(13.5), Color32::WHITE);
            paint_single_line_ellipsis(ui.painter(), pos2(ar.right() + 12.0, cy + 4.0), ltw, &sub, font_regular(12.0), p.text_secondary);
            if ui.interact(Rect::from_min_max(ar.left_top(), pos2(ar.right() + 12.0 + ltw, ar.bottom())), Id::new("d_bar_exp"), Sense::click()).clicked() && app.active_title.is_some() {
                app.now_playing_open = true;
            }

            let cx = rect.center().x;
            let by = if app.layout == LayoutMode::Library { cy - 12.0 } else { cy };
            let play_fill = if app.layout == LayoutMode::Classic { p.accent } else { Color32::WHITE };

            let prev_r = Rect::from_center_size(pos2(cx - 46.0, by), vec2(34.0, 34.0));
            paint_icon(ui.painter(), prev_r.center(), 17.0, Icon::Prev, Color32::WHITE);
            if ui.interact(prev_r, Id::new("d_prev"), Sense::click()).clicked() {
                app.prev_track();
            }

            let play_r = Rect::from_center_size(pos2(cx, by), vec2(36.0, 36.0));
            ui.painter().circle_filled(play_r.center(), 18.0, play_fill);
            paint_icon(ui.painter(), play_r.center(), 16.0, if playing { Icon::Pause } else { Icon::Play }, Color32::BLACK);
            if ui.interact(play_r, Id::new("d_play"), Sense::click()).clicked() {
                app.toggle_play_pause();
            }

            let next_r = Rect::from_center_size(pos2(cx + 46.0, by), vec2(34.0, 34.0));
            paint_icon(ui.painter(), next_r.center(), 17.0, Icon::Next, Color32::WHITE);
            if ui.interact(next_r, Id::new("d_next"), Sense::click()).clicked() {
                app.next_track();
            }

            if app.layout == LayoutMode::Library {
                let sw = (rect.width() * 0.36).clamp(180.0, 440.0);
                let sy = cy + 20.0;
                let s_rect = Rect::from_center_size(pos2(cx, sy), vec2(sw, 4.0));
                ui.painter().rect_filled(s_rect, CornerRadius::same(2), Color32::from_rgb(0x4D, 0x4D, 0x4D));
                ui.painter().rect_filled(Rect::from_min_max(s_rect.left_top(), pos2(s_rect.left() + sw * frac, s_rect.bottom())), CornerRadius::same(2), Color32::WHITE);
                ui.painter().text(pos2(s_rect.left() - 8.0, sy), Align2::RIGHT_CENTER, format_duration_ms(pos_ms), font_mono(10.5), p.text_secondary);
                ui.painter().text(pos2(s_rect.right() + 8.0, sy), Align2::LEFT_CENTER, if dur_ms > 0 { format_duration_ms(dur_ms) } else { "LIVE".to_string() }, font_mono(10.5), p.text_secondary);
                let resp = ui.interact(s_rect.expand2(vec2(0.0, 8.0)), Id::new("d_scrub"), Sense::click_and_drag());
                if (resp.clicked() || resp.dragged()) && dur_ms > 0 {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        let f = ((pos.x - s_rect.left()) / sw).clamp(0.0, 1.0);
                        app.seek_to_ms((f * dur_ms as f32) as u64);
                    }
                }
            }

            if app.is_local_dsp_allowed() {
                let eq_r = Rect::from_center_size(pos2(rect.right() - 148.0, cy), vec2(34.0, 34.0));
                paint_icon(ui.painter(), eq_r.center(), 17.0, Icon::Equalizer, if app.eq_enabled { p.accent } else { p.text_secondary });
                if ui.interact(eq_r, Id::new("d_eq_btn"), Sense::click()).clicked() {
                    app.eq_modal_open = true;
                }
            }

            let vol_r = Rect::from_min_size(pos2(rect.right() - 118.0, cy - 2.0), vec2(96.0, 4.0));
            ui.painter().rect_filled(vol_r, CornerRadius::same(2), Color32::from_rgb(0x4D, 0x4D, 0x4D));
            ui.painter().rect_filled(Rect::from_min_max(vol_r.left_top(), pos2(vol_r.left() + vol_r.width() * app.volume, vol_r.bottom())), CornerRadius::same(2), Color32::WHITE);
            let vr = ui.interact(vol_r.expand2(vec2(0.0, 10.0)), Id::new("d_vol"), Sense::click_and_drag());
            if vr.clicked() || vr.dragged() {
                if let Some(pos) = vr.interact_pointer_pos() {
                    app.set_volume(((pos.x - vol_r.left()) / vol_r.width()).clamp(0.0, 1.0));
                }
            }
        });
}

fn render_desktop_now_playing(app: &mut NativeMusicPlayerApp, ctx: &egui::Context, p: LookPalette, screen: Rect) {
    let title = app.active_title.clone().unwrap_or_else(|| "Nichts aktiv".to_string());
    let sub = app.active_subtitle.clone().unwrap_or_default();
    let cover = app.active_artwork_uri.clone();
    let ext = app.active_external_url.clone();
    let (playing, pos_ms, dur_ms) = app.playback_progress();
    let dom = app.ambient_dominant_color();

    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(p.bg))
        .show(ctx, |ui| {
            paint_vertical_gradient_3(ui.painter(), ui.max_rect(), blend_color(p.bg, dom, 0.48), blend_color(p.bg, dom, 0.20), 0.56, p.bg);
            let close_r = Rect::from_center_size(pos2(36.0, 34.0), vec2(40.0, 40.0));
            paint_icon(ui.painter(), close_r.center(), 20.0, Icon::ChevronDown, Color32::WHITE);
            if ui.interact(close_r, Id::new("d_np_close"), Sense::click()).clicked() {
                app.now_playing_open = false;
            }

            let bw = 420.0_f32.min(screen.width() - 64.0);
            let art_s = 290.0_f32.min(screen.height() * 0.42);
            let cr = Rect::from_center_size(screen.center(), vec2(bw, art_s + 240.0));

            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(cr), |ui| {
                ui.vertical_centered(|ui| {
                    let (ar, _) = ui.allocate_exact_size(vec2(art_s, art_s), Sense::hover());
                    let art = app.artwork.get_or_fetch(cover.as_deref(), app.rt.as_ref());
                    paint_cover_art(ui.painter(), ar, 10, art.as_ref(), &title);
                    vspace(ui, 20.0);
                    ui.label(egui::RichText::new(&title).font(font_bold(24.0)).color(Color32::WHITE));
                    vspace(ui, 4.0);
                    ui.label(egui::RichText::new(&sub).font(font_regular(15.0)).color(Color32::from_rgba_unmultiplied(255, 255, 255, 185)));
                    if let Some(u) = ext {
                        vspace(ui, 8.0);
                        let lbl = match app.active_domain {
                            PlaybackDomain::Spotify => "In Spotify öffnen",
                            PlaybackDomain::YouTube => "Auf YouTube öffnen",
                            PlaybackDomain::Local => "Quelle öffnen",
                        };
                        if small_pill_button(ui, lbl, Color32::from_rgba_unmultiplied(255, 255, 255, 24), Color32::WHITE, None).clicked() {
                            let _ = webbrowser::open(&u);
                        }
                    }
                    vspace(ui, 12.0);
                    let frac = if dur_ms > 0 { (pos_ms as f32 / dur_ms as f32).clamp(0.0, 1.0) } else { 0.0 };
                    if let Some(nf) = interactive_scrubber(ui, bw, frac, Color32::WHITE, Color32::from_rgba_unmultiplied(255, 255, 255, 55)) {
                        if dur_ms > 0 {
                            app.seek_to_ms((nf * dur_ms as f32) as u64);
                        }
                    }
                    vspace(ui, 10.0);
                    ui.horizontal(|ui| {
                        ui.allocate_exact_size(vec2(((bw - 220.0) * 0.5).max(0.0), 60.0), Sense::hover());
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
                            ui.label(egui::RichText::new("Layout & Konten").font(font_bold(20.0)).color(Color32::WHITE));
                            ui.allocate_exact_size(vec2((w - 220.0).max(20.0), 1.0), Sense::hover());
                            if circle_icon_button(ui, 32.0, p.surface_2, Icon::Close, 13.0, p.text_secondary).clicked() {
                                app.profile_modal_open = false;
                            }
                        });
                        vspace(ui, 16.0);

                        // Neutral Theme Names (Library / Discovery / Classic — Ctrl+1/2/3)
                        let gap = 12.0;
                        let cw = (w - 44.0 - gap * 2.0) / 3.0;
                        ui.horizontal(|ui| {
                            ui.allocate_exact_size(vec2(22.0, 96.0), Sense::hover());
                            let themes = [
                                (LayoutMode::Library, "Library", Color32::from_rgb(0x1E, 0xD7, 0x60), Color32::from_rgb(0x12, 0x12, 0x12)),
                                (LayoutMode::Discovery, "Discovery", Color32::from_rgb(0xE0, 0x48, 0x7A), Color32::from_rgb(0x03, 0x03, 0x03)),
                                (LayoutMode::Classic, "Classic", Color32::from_rgb(0xFF, 0x88, 0x00), Color32::from_rgb(0x18, 0x18, 0x18)),
                            ];
                            for (i, (mode, lbl, acc, bgp)) in themes.iter().enumerate() {
                                let sel = app.layout == *mode;
                                let (r, resp) = ui.allocate_exact_size(vec2(cw, 94.0), Sense::click());
                                let stroke = if sel { Stroke::new(2.0_f32, *acc) } else { Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 22)) };
                                ui.painter().rect(r, CornerRadius::same(12), *bgp, stroke, StrokeKind::Inside);
                                ui.painter().text(r.center(), Align2::CENTER_CENTER, *lbl, if sel { font_bold(14.0) } else { font_medium(13.5) }, if sel { Color32::WHITE } else { p.text_secondary });
                                if resp.clicked() {
                                    app.switch_layout(*mode);
                                }
                                if i < 2 {
                                    ui.allocate_exact_size(vec2(gap, 1.0), Sense::hover());
                                }
                            }
                        });

                        vspace(ui, 20.0);
                        let yt_sub = if app.is_youtube_connected() {
                            format!("Verbunden · {} Playlists", app.yt_playlists.len())
                        } else {
                            "Offizielles Google OAuth / YouTube Music".to_string()
                        };
                        match render_d_acct_row(ui, w, p, "YouTube Music", &yt_sub, Color32::from_rgb(0xFF, 0x00, 0x33), app.is_youtube_connected()) {
                            Some(DesktopAcctAction::Connect) => app.start_youtube_one_click_login(),
                            Some(DesktopAcctAction::Sync) => app.sync_youtube_library(),
                            Some(DesktopAcctAction::Disconnect) => app.disconnect_youtube(),
                            None => {}
                        }

                        let sp_sub = if app.is_spotify_connected() {
                            format!("Verbunden · {} Playlists", app.spotify_playlists.len())
                        } else {
                            "Offizielles Spotify OAuth 2.0 PKCE".to_string()
                        };
                        match render_d_acct_row(ui, w, p, "Spotify", &sp_sub, Color32::from_rgb(0x1E, 0xD7, 0x60), app.is_spotify_connected()) {
                            Some(DesktopAcctAction::Connect) => app.start_spotify_one_click_login(),
                            Some(DesktopAcctAction::Sync) => app.sync_spotify_library(),
                            Some(DesktopAcctAction::Disconnect) => app.disconnect_spotify(),
                            None => {}
                        }

                        let loc_sub = format!("{} Titel auf diesem PC", app.local_tracks.len());
                        match render_d_acct_row(ui, w, p, "PC-Musik", &loc_sub, Color32::from_rgb(0xFF, 0x88, 0x00), !app.local_tracks.is_empty()) {
                            Some(DesktopAcctAction::Connect | DesktopAcctAction::Sync) => app.scan_local_music(),
                            _ => {}
                        }

                        vspace(ui, 12.0);
                        let (pr_r, pr_resp) = ui.allocate_exact_size(vec2(w, 42.0), Sense::click());
                        ui.painter().text(pos2(22.0, pr_r.center().y), Align2::LEFT_CENTER, "Datenschutz, Lizenzen & Drittanbieter", font_medium(13.5), p.text_secondary);
                        if pr_resp.clicked() {
                            app.profile_modal_open = false;
                            app.privacy_modal_open = true;
                        }
                        vspace(ui, 16.0);
                    });
            });
        });
}

fn render_privacy_modal(app: &mut NativeMusicPlayerApp, ctx: &egui::Context, p: LookPalette, screen: Rect) {
    egui::Area::new(Id::new("d_priv_scrim"))
        .order(Order::Foreground)
        .fixed_pos(screen.left_top())
        .show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(r, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(0, 0, 0, 175));
            if resp.clicked() {
                app.privacy_modal_open = false;
            }
        });

    let mw = 500.0_f32.min(screen.width() - 40.0);
    let mh = 420.0_f32.min(screen.height() - 48.0);
    let rect = Rect::from_center_size(screen.center(), vec2(mw, mh));

    egui::Area::new(Id::new("d_priv_modal"))
        .order(Order::Tooltip)
        .fixed_pos(rect.left_top())
        .show(ctx, |ui| {
            ui.painter().rect_filled(rect, CornerRadius::same(16), p.sheet_bg);
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rect), |ui| {
                let w = rect.width();
                vspace(ui, 20.0);
                ui.horizontal(|ui| {
                    ui.allocate_exact_size(vec2(22.0, 1.0), Sense::hover());
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new("Datenschutz & Drittanbieter").font(font_bold(20.0)).color(Color32::WHITE));
                        vspace(ui, 12.0);
                        ui.allocate_ui(vec2(w - 44.0, 250.0), |ui| {
                            ui.label(
                                egui::RichText::new(
                                    "• Keine ZeroLog-Telemetrie, kein ZeroLog-Konto, keine eigenen Server.\n\
                                     • OAuth-Tokens werden ausschliesslich im OS-Schlüsselbund (Windows Credential Manager / Linux Secret Service) gespeichert — niemals im Klartext.\n\
                                     • Beim Trennen werden lokale Tokens & Metadaten sofort gelöscht.\n\
                                     • Spotify- und YouTube-Daten bleiben strikt getrennt (separate Ansichten, Suchen & Warteschlangen).\n\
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
                                let _ = webbrowser::open("https://www.spotify.com/account/apps/");
                            }
                            ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                            if small_pill_button(ui, "Google Rechte widerrufen", p.surface_2, Color32::WHITE, None).clicked() {
                                let _ = webbrowser::open("https://myaccount.google.com/permissions");
                            }
                        });
                    });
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
                if small_pill_button(ui, "Verbinden", Color32::WHITE, Color32::BLACK, None).clicked() {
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
                        let allowed = app.is_local_dsp_allowed();
                        vspace(ui, 18.0);
                        ui.horizontal(|ui| {
                            ui.allocate_exact_size(vec2(22.0, 1.0), Sense::hover());
                            ui.label(egui::RichText::new("10-Band Equalizer").font(font_bold(19.0)).color(Color32::WHITE));
                            ui.allocate_exact_size(vec2((w - 260.0).max(20.0), 1.0), Sense::hover());
                            if allowed
                                && small_pill_button(ui, if app.eq_enabled { "Aktiv" } else { "Aus" }, if app.eq_enabled { p.accent } else { p.surface_2 }, if app.eq_enabled { p.on_accent } else { Color32::WHITE }, None).clicked()
                            {
                                app.eq_enabled = !app.eq_enabled;
                                app.push_eq_to_audio();
                            }
                        });
                        if !allowed {
                            vspace(ui, 10.0);
                            ui.horizontal(|ui| {
                                ui.allocate_exact_size(vec2(22.0, 1.0), Sense::hover());
                                ui.label(egui::RichText::new("Deaktiviert für Drittanbieter-Streams (nur lokale Dateien & Radio).").font(font_regular(12.5)).color(p.text_secondary));
                            });
                        } else {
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
