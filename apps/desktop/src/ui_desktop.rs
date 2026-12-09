//! ZeroLog Swiss Console (Concept A) Widescreen Desktop Shell (`Library`, `Discovery`, `Classic`).
//!
//! - 100% WCAG AA/AAA Concept A tokens (Dark, Light, High-Contrast; Alpine Mint-Teal,
//!   Alpine Cobalt, Warm Copper-Gold; zero third-party brand color overlap).
//! - O(visible) `ScrollArea::show_rows` virtualization for 100,000+ track libraries with
//!   zero per-frame `Vec<Track>` or `Vec<Playlist>` cloning.
//! - Compile-time edition isolation: zero commercial provider strings or UI controls leak
//!   outside their authorized edition features.
//! - Full Council-required surfaces: Queue Drawer (`Q`), Settings Modal (`Ctrl+,`),
//!   Loading/Error/Expired/Approval-Pending inline banners, wired Library tabs, Classic
//!   Search bar, complete Now Playing view with Local-only EQ presets, and AccessKit labels.

use std::sync::Arc;

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, Id, Order, Rect, ScrollArea,
    Sense, Stroke, StrokeKind, TextEdit, Ui, WidgetInfo, WidgetType,
};
use music_power::{MemoryPressureLevel, PerformanceProfile};
use nmp_audio::{EQ_BAND_FREQUENCIES_HZ, EQ_MAX_GAIN_DB, EQ_MIN_GAIN_DB};
use nmp_core::{LayoutMode, ProviderId, RepeatMode, Track};
use nmp_ui::format_duration_ms;

use crate::app::{
    current_edition_name, track_artwork_url, ClassicSubTab, DesktopNavTab, NativeMusicPlayerApp,
    RetryAction, EQ_PRESET_BASS, EQ_PRESET_FLAT, EQ_PRESET_STUDIO,
};
use crate::connectors::{ActiveWorkspace, PlaybackDomain};
use crate::offline_ui;
use crate::theme::{
    accent_for_layout, blend_color, font_bold, font_medium, font_mono, font_mono_medium,
    font_regular, font_semibold, LookPalette, ThemeMode, MAX_FONT_SCALE, MIN_FONT_SCALE,
};
use crate::transfer_ui;
use crate::widgets::{
    circle_icon_button, filter_chip, interactive_scrubber, paint_cover_art,
    paint_cover_art_with_icon, paint_favorites_emblem, paint_focus_ring, paint_icon,
    paint_single_line_ellipsis, paint_two_line_text, paint_vertical_gradient_2,
    paint_vertical_gradient_3, pill_action_button, small_pill_button, vspace, ChipStyle, Icon,
};

/// Logical width below which fixed sidebars collapse into a compact top strip
/// (ensures zero horizontal clipping at `1024x600 @ 200%` -> `512x300 dp` logical!).
pub const COMPACT_WIDTH_BREAKPOINT: f32 = 760.0;

#[cfg(any(
    feature = "provider-youtube",
    feature = "provider-spotify-gated",
    feature = "provider-spotify-live"
))]
use crate::connectors::ConnectionState;

pub fn render_desktop_shell(app: &mut NativeMusicPlayerApp, ctx: &egui::Context) {
    let p = app.palette();
    let screen = ctx.screen_rect();

    if app.now_playing_open {
        if app.queue_drawer_open {
            render_queue_drawer(app, ctx, p);
        }
        render_desktop_now_playing(app, ctx, p, screen);
        render_local_perf_hud_pill(app, ctx, p, screen);
        render_active_modals(app, ctx, p, screen);
        render_toast(app, ctx, p, screen, 28.0);
        return;
    }

    if app.should_show_welcome() {
        render_desktop_welcome(app, ctx, p, screen);
        render_local_perf_hud_pill(app, ctx, p, screen);
        render_active_modals(app, ctx, p, screen);
        render_toast(app, ctx, p, screen, 28.0);
        return;
    }

    let compact = screen.width() < COMPACT_WIDTH_BREAKPOINT;
    let bottom_h = if compact {
        64.0
    } else {
        match app.layout {
            LayoutMode::Library => 84.0,
            LayoutMode::Discovery => 76.0,
            LayoutMode::Classic => 76.0,
        }
    };

    render_desktop_bottom_bar(app, ctx, p, bottom_h);

    if app.queue_drawer_open {
        render_queue_drawer(app, ctx, p);
    }

    match app.layout {
        LayoutMode::Library => render_library_desktop(app, ctx, p),
        LayoutMode::Discovery => render_discovery_desktop(app, ctx, p),
        LayoutMode::Classic => render_classic_desktop(app, ctx, p),
    }

    render_local_perf_hud_pill(app, ctx, p, screen);
    render_active_modals(app, ctx, p, screen);
    render_toast(app, ctx, p, screen, bottom_h + 16.0);
}

fn render_active_modals(
    app: &mut NativeMusicPlayerApp,
    ctx: &egui::Context,
    p: LookPalette,
    screen: Rect,
) {
    if app.profile_modal_open {
        render_profile_modal(app, ctx, p, screen);
    }
    if app.privacy_modal_open {
        render_privacy_modal(app, ctx, p, screen);
    }
    if app.eq_modal_open {
        render_eq_modal(app, ctx, p, screen);
    }
    if app.settings_modal_open {
        render_settings_modal(app, ctx, p, screen);
    }
}

// ============================================================================
// 1. MINIMALIST WELCOME + FIRST-CONNECT DISCLOSURE (Edition-Isolated)
// ============================================================================

fn render_desktop_welcome(
    app: &mut NativeMusicPlayerApp,
    ctx: &egui::Context,
    p: LookPalette,
    screen: Rect,
) {
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(p.bg))
        .show(ctx, |ui| {
            let full = ui.max_rect();
            paint_vertical_gradient_3(
                ui.painter(),
                full,
                blend_color(p.bg, p.accent, 0.14),
                p.bg,
                0.45,
                p.bg,
            );

            // Top-right Settings & Profile quick actions
            let set_r = Rect::from_center_size(
                pos2(screen.right() - 78.0, screen.top() + 34.0),
                vec2(34.0, 34.0),
            );
            let set_resp = ui.interact(set_r, Id::new("welcome_settings"), Sense::click());
            set_resp.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, true, "Einstellungen öffnen (Ctrl+,)")
            });
            ui.painter().circle_filled(
                set_r.center(),
                17.0,
                if set_resp.hovered() {
                    p.surface_3
                } else {
                    p.surface_2
                },
            );
            paint_icon(ui.painter(), set_r.center(), 16.0, Icon::Settings, p.text_primary);
            if set_resp.has_focus() {
                paint_focus_ring(ui.painter(), set_r, 17, p.focus_ring);
            }
            if set_resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Einstellungen (Ctrl+,)")
                .clicked()
            {
                app.settings_modal_open = true;
            }

            let av_rect = Rect::from_center_size(
                pos2(screen.right() - 34.0, screen.top() + 34.0),
                vec2(34.0, 34.0),
            );
            let av_resp = ui.interact(av_rect, Id::new("welcome_avatar"), Sense::click());
            av_resp.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, true, "Layout & Konten öffnen")
            });
            ui.painter().circle_filled(av_rect.center(), 17.0, p.accent);
            ui.painter().text(
                av_rect.center(),
                Align2::CENTER_CENTER,
                "Z",
                font_bold(15.0),
                p.on_accent,
            );
            if av_resp.has_focus() {
                paint_focus_ring(ui.painter(), av_rect, 17, p.focus_ring);
            }
            if av_resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Layout & Konten")
                .clicked()
            {
                app.profile_modal_open = true;
            }

            let card_w = 480.0_f32.min(screen.width() - 48.0);
            let card_h = 540.0_f32.min(screen.height() - 96.0);
            let card_rect = Rect::from_center_size(screen.center(), vec2(card_w, card_h));

            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(card_rect), |ui| {
                ScrollArea::vertical().show(ui, |ui| {
                    ui.vertical(|ui| {
                        let (mark, _) = ui.allocate_exact_size(vec2(52.0, 52.0), Sense::hover());
                        paint_favorites_emblem(ui.painter(), mark, 12);

                        vspace(ui, 18.0);
                        ui.label(
                            egui::RichText::new("ZeroLog Music")
                                .font(font_bold(32.0))
                                .color(p.text_primary),
                        );
                        vspace(ui, 6.0);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(format!(
                                    "Freier nativer Rust-Musikplayer ({}) — lokal, schnell, null Electron, null Telemetrie.",
                                    current_edition_name()
                                ))
                                .font(font_regular(14.0))
                                .color(p.text_secondary),
                            )
                            .wrap(),
                        );

                        vspace(ui, 22.0);

                        #[cfg(feature = "provider-youtube")]
                        {
                            if pill_action_button(
                                ui,
                                card_w,
                                46.0,
                                "YouTube Music verbinden (Offizielles OAuth)",
                                p.surface_2,
                                p.text_primary,
                                Some(Stroke::new(1.0_f32, p.border)),
                                p.focus_ring,
                            )
                            .clicked()
                            {
                                app.start_youtube_one_click_login();
                            }
                            vspace(ui, 10.0);
                        }

                        #[cfg(any(
                            feature = "provider-spotify-gated",
                            feature = "provider-spotify-live"
                        ))]
                        {
                            #[cfg(feature = "provider-spotify-live")]
                            let sp_label = "Spotify verbinden (Offizielles OAuth / Connect)";
                            #[cfg(not(feature = "provider-spotify-live"))]
                            let sp_label = "Spotify — Approval Pending / Im Browser öffnen";

                            if pill_action_button(
                                ui,
                                card_w,
                                46.0,
                                sp_label,
                                p.surface_2,
                                p.text_primary,
                                Some(Stroke::new(1.0_f32, p.border)),
                                p.focus_ring,
                            )
                            .clicked()
                            {
                                app.start_spotify_one_click_login();
                            }
                            vspace(ui, 10.0);
                        }

                        if pill_action_button(
                            ui,
                            card_w,
                            48.0,
                            "Musik auf diesem PC scannen",
                            p.accent,
                            p.on_accent,
                            None,
                            p.focus_ring,
                        )
                        .clicked()
                        {
                            app.dismiss_welcome = true;
                            app.scan_local_music();
                        }

                        vspace(ui, 10.0);
                        if pill_action_button(
                            ui,
                            card_w,
                            42.0,
                            "Import & Export (Offline JSON / CSV / M3U8)",
                            p.surface_2,
                            p.text_primary,
                            Some(Stroke::new(1.0_f32, p.border)),
                            p.focus_ring,
                        )
                        .clicked()
                        {
                            app.open_transfer_workbench();
                        }

                        #[cfg(feature = "synthetic-mock")]
                        {
                            vspace(ui, 10.0);
                            if pill_action_button(
                                ui,
                                card_w,
                                44.0,
                                "Offline Demo-Bibliothek laden (Synthetic Mock)",
                                p.surface_2,
                                p.text_primary,
                                Some(Stroke::new(1.0_f32, p.border)),
                                p.focus_ring,
                            )
                            .clicked()
                            {
                                app.load_synthetic_mock_library();
                            }
                        }

                        vspace(ui, 16.0);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(
                                    "Unabhängiger Open-Source-Player (MIT). Keine ZeroLog-Server, keine Telemetrie, keine Klartext-Tokens.",
                                )
                                .font(font_regular(11.5))
                                .color(p.text_muted),
                            )
                            .wrap(),
                        );
                        vspace(ui, 10.0);
                        ui.horizontal_wrapped(|ui| {
                            if small_pill_button(
                                ui,
                                "Datenschutz",
                                p.surface_1,
                                p.text_secondary,
                                Some(Stroke::new(1.0_f32, p.border)),
                                p.focus_ring,
                            )
                            .clicked()
                            {
                                app.privacy_modal_open = true;
                            }
                            #[cfg(any(
                                feature = "provider-spotify-gated",
                                feature = "provider-spotify-live"
                            ))]
                            {
                                ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                                if small_pill_button(
                                    ui,
                                    "Spotify Terms",
                                    p.surface_1,
                                    p.text_secondary,
                                    Some(Stroke::new(1.0_f32, p.border)),
                                    p.focus_ring,
                                )
                                .clicked()
                                {
                                    app.open_external_url(
                                        "https://www.spotify.com/legal/end-user-agreement/",
                                    );
                                }
                            }
                            #[cfg(feature = "provider-youtube")]
                            {
                                ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                                if small_pill_button(
                                    ui,
                                    "YouTube Terms",
                                    p.surface_1,
                                    p.text_secondary,
                                    Some(Stroke::new(1.0_f32, p.border)),
                                    p.focus_ring,
                                )
                                .clicked()
                                {
                                    app.open_external_url("https://www.youtube.com/t/terms");
                                }
                            }
                        });

                        vspace(ui, 14.0);
                        let (skip_r, skip_resp) =
                            ui.allocate_exact_size(vec2(card_w, 34.0), Sense::click());
                        skip_resp.widget_info(|| {
                            WidgetInfo::labeled(
                                WidgetType::Button,
                                true,
                                "Ohne Konto starten (Lokal & Live Radio)",
                            )
                        });
                        if skip_resp.hovered() {
                            ui.painter().rect_filled(skip_r, CornerRadius::same(8), p.surface_2);
                        }
                        ui.painter().text(
                            skip_r.center(),
                            Align2::CENTER_CENTER,
                            "Ohne Konto starten (Lokal & Live Radio)",
                            font_medium(13.5),
                            p.text_secondary,
                        );
                        if skip_resp.has_focus() {
                            paint_focus_ring(ui.painter(), skip_r, 8, p.focus_ring);
                        }
                        if skip_resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            app.dismiss_welcome = true;
                            app.persist_prefs();
                        }
                    });
                });
            });
        });
}

fn render_desktop_workspace_pills(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    p: LookPalette,
    style: ChipStyle,
) {
    ui.horizontal(|ui| {
        if filter_chip(
            ui,
            "Lokal & Radio",
            app.workspace == ActiveWorkspace::LocalAndRadio,
            style,
            &p,
        )
        .clicked()
        {
            app.switch_workspace(ActiveWorkspace::LocalAndRadio);
        }

        #[cfg(any(
            feature = "provider-spotify-gated",
            feature = "provider-spotify-live"
        ))]
        {
            ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
            if filter_chip(
                ui,
                "Spotify",
                app.workspace == ActiveWorkspace::Spotify,
                style,
                &p,
            )
            .clicked()
            {
                app.switch_workspace(ActiveWorkspace::Spotify);
            }
        }

        #[cfg(feature = "provider-youtube")]
        {
            ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
            if filter_chip(
                ui,
                "YouTube",
                app.workspace == ActiveWorkspace::YouTube,
                style,
                &p,
            )
            .clicked()
            {
                app.switch_workspace(ActiveWorkspace::YouTube);
            }
        }
    });
}

fn render_loading_badge(app: &NativeMusicPlayerApp, ui: &mut Ui, p: LookPalette, right_x: f32, cy: f32) {
    if !app.loading_busy {
        return;
    }
    let pill = Rect::from_center_size(pos2(right_x - 42.0, cy), vec2(78.0, 26.0));
    ui.painter().rect(
        pill,
        CornerRadius::same(13),
        p.surface_2,
        Stroke::new(1.0_f32, p.accent),
        StrokeKind::Inside,
    );
    ui.painter()
        .circle_filled(pos2(pill.left() + 14.0, cy), 4.0, p.accent);
    ui.painter().text(
        pos2(pill.left() + 24.0, cy),
        Align2::LEFT_CENTER,
        "Lädt…",
        font_medium(12.0),
        p.text_primary,
    );
}

fn render_top_right_utility_buttons(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    p: LookPalette,
    rect: Rect,
    id_prefix: &str,
) {
    let cy = rect.center().y;
    let dl_pill_w =
        offline_ui::render_active_downloads_pill(app, ui, p, rect.right() - 174.0, cy);
    render_loading_badge(app, ui, p, rect.right() - 174.0 - dl_pill_w, cy);

    // Queue Drawer toggle button (Q)
    let q_r = Rect::from_center_size(pos2(rect.right() - 148.0, cy), vec2(32.0, 32.0));
    let q_resp = ui.interact(q_r, Id::new((id_prefix, "queue")), Sense::click());
    q_resp.widget_info(|| {
        WidgetInfo::selected(
            WidgetType::Button,
            true,
            app.queue_drawer_open,
            "Warteschlange umschalten (Q)",
        )
    });
    if app.queue_drawer_open || q_resp.hovered() {
        ui.painter().circle_filled(
            q_r.center(),
            16.0,
            if app.queue_drawer_open {
                blend_color(p.surface_2, p.accent, 0.25)
            } else {
                p.surface_3
            },
        );
    }
    paint_icon(
        ui.painter(),
        q_r.center(),
        16.0,
        Icon::Queue,
        if app.queue_drawer_open {
            p.accent_text
        } else {
            p.text_secondary
        },
    );
    if q_resp.has_focus() {
        paint_focus_ring(ui.painter(), q_r, 16, p.focus_ring);
    }
    if q_resp
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("Warteschlange (Q)")
        .clicked()
    {
        app.queue_drawer_open = !app.queue_drawer_open;
    }

    // Settings Modal button (Ctrl+,)
    let s_r = Rect::from_center_size(pos2(rect.right() - 108.0, cy), vec2(32.0, 32.0));
    let s_resp = ui.interact(s_r, Id::new((id_prefix, "settings")), Sense::click());
    s_resp.widget_info(|| {
        WidgetInfo::labeled(WidgetType::Button, true, "Einstellungen öffnen (Ctrl+,)")
    });
    if app.settings_modal_open || s_resp.hovered() {
        ui.painter().circle_filled(s_r.center(), 16.0, p.surface_3);
    }
    paint_icon(
        ui.painter(),
        s_r.center(),
        16.0,
        Icon::Settings,
        if app.settings_modal_open {
            p.accent_text
        } else {
            p.text_secondary
        },
    );
    if s_resp.has_focus() {
        paint_focus_ring(ui.painter(), s_r, 16, p.focus_ring);
    }
    if s_resp
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("Einstellungen (Ctrl+,)")
        .clicked()
    {
        app.settings_modal_open = true;
    }

    // Profile / Layout Switcher Avatar
    let av_r = Rect::from_center_size(pos2(rect.right() - 68.0, cy), vec2(32.0, 32.0));
    let av_resp = ui.interact(av_r, Id::new((id_prefix, "avatar")), Sense::click());
    av_resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Layout & Konten öffnen"));
    ui.painter().circle_filled(av_r.center(), 16.0, p.accent);
    ui.painter().text(
        av_r.center(),
        Align2::CENTER_CENTER,
        app.avatar_initial(),
        font_bold(13.5),
        p.on_accent,
    );
    if av_resp.has_focus() {
        paint_focus_ring(ui.painter(), av_r, 16, p.focus_ring);
    }
    if av_resp
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("Layout & Konten (Ctrl+1/2/3)")
        .clicked()
    {
        app.profile_modal_open = true;
    }

    // Explicit Quit button (Ctrl+Q) — bypasses close-to-background
    let quit_r = Rect::from_center_size(pos2(rect.right() - 28.0, cy), vec2(32.0, 32.0));
    let quit_resp = ui.interact(quit_r, Id::new((id_prefix, "quit")), Sense::click());
    quit_resp.widget_info(|| {
        WidgetInfo::labeled(WidgetType::Button, true, "Quit ZeroLog Music (Ctrl+Q)")
    });
    if quit_resp.hovered() {
        ui.painter().circle_filled(quit_r.center(), 16.0, p.danger_bg);
    }
    paint_icon(
        ui.painter(),
        quit_r.center(),
        14.0,
        Icon::Close,
        if quit_resp.hovered() {
            p.danger
        } else {
            p.text_secondary
        },
    );
    if quit_resp.has_focus() {
        paint_focus_ring(ui.painter(), quit_r, 16, p.focus_ring);
    }
    if quit_resp
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("Quit ZeroLog Music (Ctrl+Q)")
        .clicked()
    {
        app.request_force_quit(ui.ctx());
    }
}

fn render_inline_search_box(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    p: LookPalette,
    sr: Rect,
    radius: u8,
    id_salt: &str,
) {
    let cy = sr.center().y;
    ui.painter().rect(
        sr,
        CornerRadius::same(radius),
        p.surface_2,
        Stroke::new(1.0_f32, p.border),
        StrokeKind::Inside,
    );
    paint_icon(
        ui.painter(),
        pos2(sr.left() + 18.0, cy),
        16.0,
        Icon::Search,
        p.text_secondary,
    );

    let clear_space = if app.search_query.is_empty() { 14.0 } else { 36.0 };
    let er = Rect::from_min_max(
        pos2(sr.left() + 36.0, sr.top() + 6.0),
        pos2(sr.right() - clear_space, sr.bottom() - 6.0),
    );
    let mut do_search = false;
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(er), |ui| {
        let r = ui.add(
            TextEdit::singleline(&mut app.search_query)
                .id_salt(id_salt)
                .frame(false)
                .font(font_regular(14.0))
                .text_color(p.text_primary)
                .hint_text(
                    egui::RichText::new("Suchen im aktiven Dienst… (Ctrl+F)")
                        .font(font_regular(13.5))
                        .color(p.text_muted),
                )
                .desired_width(er.width()),
        );
        if app.focus_search_requested {
            r.request_focus();
            app.focus_search_requested = false;
        }
        if r.has_focus() {
            paint_focus_ring(ui.painter(), sr, radius, p.focus_ring);
        }
        if r.changed() {
            app.nav_tab = DesktopNavTab::Search;
            app.open_playlist_index = None;
        }
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            do_search = true;
        }
    });

    if !app.search_query.is_empty() {
        let clr_r = Rect::from_center_size(pos2(sr.right() - 18.0, cy), vec2(24.0, 24.0));
        let clr_resp = ui.interact(clr_r, Id::new((id_salt, "clear")), Sense::click());
        clr_resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Suche leeren"));
        paint_icon(
            ui.painter(),
            clr_r.center(),
            12.0,
            Icon::Close,
            if clr_resp.hovered() {
                p.text_primary
            } else {
                p.text_muted
            },
        );
        if clr_resp
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("Suche leeren")
            .clicked()
        {
            app.search_query.clear();
        }
    }

    if do_search {
        app.run_workspace_search();
    }
}

// ============================================================================
// 2. LAYOUT A — LIBRARY DESKTOP (Swiss Console Frame + Left Sidebar + Stage)
// ============================================================================

fn render_library_desktop(app: &mut NativeMusicPlayerApp, ctx: &egui::Context, p: LookPalette) {
    let compact = ctx.screen_rect().width() < COMPACT_WIDTH_BREAKPOINT;

    egui::TopBottomPanel::top("lib_desktop_top")
        .exact_height(if compact { 48.0 } else { 58.0 })
        .frame(egui::Frame::NONE.fill(p.nav_bg).stroke(Stroke::new(1.0_f32, p.divider)))
        .show(ctx, |ui| {
            let rect = ui.max_rect();
            let cy = rect.center().y;

            // Home button
            let home_active = app.nav_tab == DesktopNavTab::Home && app.open_playlist_index.is_none();
            let home_r = Rect::from_center_size(pos2(rect.left() + 26.0, cy), vec2(34.0, 34.0));
            let home_resp = ui.interact(home_r, Id::new("lib_top_home"), Sense::click());
            home_resp.widget_info(|| {
                WidgetInfo::selected(WidgetType::Button, true, home_active, "Startseite")
            });
            ui.painter().circle_filled(
                home_r.center(),
                17.0,
                if home_active {
                    blend_color(p.surface_2, p.accent, 0.22)
                } else if home_resp.hovered() {
                    p.surface_3
                } else {
                    p.surface_2
                },
            );
            paint_icon(
                ui.painter(),
                home_r.center(),
                17.0,
                if home_active { Icon::HomeFilled } else { Icon::Home },
                if home_active { p.accent_text } else { p.text_primary },
            );
            if home_resp.has_focus() {
                paint_focus_ring(ui.painter(), home_r, 17, p.focus_ring);
            }
            if home_resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Startseite")
                .clicked()
            {
                app.nav_tab = DesktopNavTab::Home;
                app.open_playlist_index = None;
            }

            // Library nav button (wires DesktopNavTab::Library cleanly in Library layout!)
            let lib_active = app.nav_tab == DesktopNavTab::Library && app.open_playlist_index.is_none();
            let lib_r = Rect::from_center_size(pos2(rect.left() + 68.0, cy), vec2(34.0, 34.0));
            let lib_resp = ui.interact(lib_r, Id::new("lib_top_library"), Sense::click());
            lib_resp.widget_info(|| {
                WidgetInfo::selected(WidgetType::Button, true, lib_active, "Bibliothek")
            });
            ui.painter().circle_filled(
                lib_r.center(),
                17.0,
                if lib_active {
                    blend_color(p.surface_2, p.accent, 0.22)
                } else if lib_resp.hovered() {
                    p.surface_3
                } else {
                    p.surface_2
                },
            );
            paint_icon(
                ui.painter(),
                lib_r.center(),
                17.0,
                if lib_active {
                    Icon::LibraryFilled
                } else {
                    Icon::Library
                },
                if lib_active { p.accent_text } else { p.text_primary },
            );
            if lib_resp.has_focus() {
                paint_focus_ring(ui.painter(), lib_r, 17, p.focus_ring);
            }
            if lib_resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Vollständige Bibliothek")
                .clicked()
            {
                app.nav_tab = DesktopNavTab::Library;
                app.open_playlist_index = None;
            }

            // First-class Native Downloads button (`DesktopNavTab::Downloads`)
            let dl_active =
                app.nav_tab == DesktopNavTab::Downloads && app.open_playlist_index.is_none();
            let dl_r = Rect::from_center_size(pos2(rect.left() + 110.0, cy), vec2(34.0, 34.0));
            let dl_resp = ui.interact(dl_r, Id::new("lib_top_downloads"), Sense::click());
            dl_resp.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::Button,
                    true,
                    dl_active,
                    "Downloads (Ctrl+Shift+D)",
                )
            });
            ui.painter().circle_filled(
                dl_r.center(),
                17.0,
                if dl_active {
                    blend_color(p.surface_2, p.accent, 0.22)
                } else if dl_resp.hovered() {
                    p.surface_3
                } else {
                    p.surface_2
                },
            );
            offline_ui::paint_download_glyph(
                ui.painter(),
                dl_r.center(),
                16.0,
                if dl_active { p.accent_text } else { p.text_primary },
            );
            if dl_resp.has_focus() {
                paint_focus_ring(ui.painter(), dl_r, 17, p.focus_ring);
            }
            if dl_resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Downloads (Ctrl+Shift+D)")
                .clicked()
            {
                app.open_downloads_workspace();
            }

            // First-class Import & Export button (`DesktopNavTab::Transfer`)
            let tr_active = app.nav_tab == DesktopNavTab::Transfer && app.open_playlist_index.is_none();
            let tr_r = Rect::from_center_size(pos2(rect.left() + 152.0, cy), vec2(34.0, 34.0));
            let tr_resp = ui.interact(tr_r, Id::new("lib_top_transfer"), Sense::click());
            tr_resp.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::Button,
                    true,
                    tr_active,
                    "Import & Export (Ctrl+Shift+T)",
                )
            });
            ui.painter().circle_filled(
                tr_r.center(),
                17.0,
                if tr_active {
                    blend_color(p.surface_2, p.accent, 0.22)
                } else if tr_resp.hovered() {
                    p.surface_3
                } else {
                    p.surface_2
                },
            );
            paint_icon(
                ui.painter(),
                tr_r.center(),
                16.0,
                Icon::Folder,
                if tr_active { p.accent_text } else { p.text_primary },
            );
            if tr_resp.has_focus() {
                paint_focus_ring(ui.painter(), tr_r, 17, p.focus_ring);
            }
            if tr_resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Import & Export (Ctrl+Shift+T)")
                .clicked()
            {
                app.open_transfer_workbench();
            }

            let left_bound = rect.left() + 178.0;
            let right_bound = (rect.right() - 174.0).max(left_bound + 120.0);
            let avail_sw = (right_bound - left_bound).max(120.0);
            let sw = if compact {
                avail_sw
            } else {
                (rect.width() * 0.40).clamp(200.0, 440.0).min(avail_sw)
            };
            let sx = if compact {
                left_bound
            } else {
                (rect.center().x - sw * 0.5).clamp(left_bound, (right_bound - sw).max(left_bound))
            };
            let sr = Rect::from_min_size(pos2(sx, cy - 17.0), vec2(sw, 34.0));
            render_inline_search_box(app, ui, p, sr, 17, "lib_search_input");

            render_top_right_utility_buttons(app, ui, p, rect, "lib");
        });

    if compact {
        // Responsive compact top strip for `1024x600 @ 200%` (`512x300 dp` logical)
        egui::TopBottomPanel::top("lib_compact_strip")
            .exact_height(36.0)
            .frame(egui::Frame::NONE.fill(p.surface_1).stroke(Stroke::new(1.0_f32, p.divider)))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.allocate_exact_size(vec2(10.0, 1.0), Sense::hover());
                    for (tab, lbl) in [
                        (DesktopNavTab::Home, "Start"),
                        (DesktopNavTab::Library, "Bibliothek"),
                        (DesktopNavTab::Downloads, "Downloads"),
                        (DesktopNavTab::Transfer, "Import & Export"),
                    ] {
                        let active = app.nav_tab == tab && app.open_playlist_index.is_none();
                        if filter_chip(ui, lbl, active, ChipStyle::SolidPill, &p).clicked() {
                            match tab {
                                DesktopNavTab::Downloads => app.open_downloads_workspace(),
                                DesktopNavTab::Transfer => app.open_transfer_workbench(),
                                _ => {
                                    app.nav_tab = tab;
                                    app.open_playlist_index = None;
                                }
                            }
                        }
                        ui.allocate_exact_size(vec2(6.0, 1.0), Sense::hover());
                    }
                });
            });
    } else {
    egui::SidePanel::left("lib_desktop_sidebar")
        .exact_width(268.0)
        .resizable(false)
        .frame(egui::Frame::NONE.fill(p.bg))
        .show(ctx, |ui| {
            let outer = ui.max_rect();
            let card = Rect::from_min_max(
                pos2(outer.left() + 8.0, outer.top() + 8.0),
                pos2(outer.right() - 4.0, outer.bottom() - 8.0),
            );
            ui.painter().rect(
                card,
                CornerRadius::same(10),
                p.surface_1,
                Stroke::new(1.0_f32, p.border),
                StrokeKind::Inside,
            );
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(card.shrink(2.0)), |ui| {
                let w = ui.available_width();
                vspace(ui, 12.0);
                // Clickable Sidebar header -> switches to full Library view
                let (hdr_r, hdr_resp) = ui.allocate_exact_size(vec2(w, 34.0), Sense::click());
                hdr_resp.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Button, true, "Bibliothek anzeigen")
                });
                if hdr_resp.hovered() {
                    ui.painter().rect_filled(
                        hdr_r.shrink2(vec2(8.0, 2.0)),
                        CornerRadius::same(6),
                        p.surface_2,
                    );
                }
                paint_icon(
                    ui.painter(),
                    pos2(hdr_r.left() + 22.0, hdr_r.center().y),
                    16.0,
                    Icon::LibraryFilled,
                    p.accent_text,
                );
                ui.painter().text(
                    pos2(hdr_r.left() + 40.0, hdr_r.center().y),
                    Align2::LEFT_CENTER,
                    "Bibliothek",
                    font_bold(15.0),
                    p.text_primary,
                );
                if hdr_resp.has_focus() {
                    paint_focus_ring(ui.painter(), hdr_r.shrink2(vec2(8.0, 2.0)), 6, p.focus_ring);
                }
                if hdr_resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    app.nav_tab = DesktopNavTab::Library;
                    app.open_playlist_index = None;
                }

                // First-class Sidebar destination: Native Downloads Workspace
                let dl_sel =
                    app.nav_tab == DesktopNavTab::Downloads && app.open_playlist_index.is_none();
                let (dl_r, dl_resp) = ui.allocate_exact_size(vec2(w, 34.0), Sense::click());
                dl_resp.widget_info(|| {
                    WidgetInfo::selected(
                        WidgetType::SelectableLabel,
                        true,
                        dl_sel,
                        "Downloads öffnen (Ctrl+Shift+D)",
                    )
                });
                if dl_sel || dl_resp.hovered() {
                    ui.painter().rect_filled(
                        dl_r.shrink2(vec2(8.0, 2.0)),
                        CornerRadius::same(6),
                        if dl_sel {
                            blend_color(p.surface_2, p.accent, 0.20)
                        } else {
                            p.surface_2
                        },
                    );
                }
                offline_ui::paint_download_glyph(
                    ui.painter(),
                    pos2(dl_r.left() + 22.0, dl_r.center().y),
                    15.0,
                    if dl_sel { p.accent_text } else { p.text_secondary },
                );
                ui.painter().text(
                    pos2(dl_r.left() + 40.0, dl_r.center().y),
                    Align2::LEFT_CENTER,
                    "Downloads",
                    if dl_sel { font_semibold(13.5) } else { font_medium(13.5) },
                    if dl_sel { p.text_primary } else { p.text_secondary },
                );
                if dl_resp.has_focus() {
                    paint_focus_ring(ui.painter(), dl_r.shrink2(vec2(8.0, 2.0)), 6, p.focus_ring);
                }
                if dl_resp
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text("Native Downloads Workspace (Ctrl+Shift+D)")
                    .clicked()
                {
                    app.open_downloads_workspace();
                }

                // First-class Sidebar destination: Import & Export Workbench
                let tr_sel = app.nav_tab == DesktopNavTab::Transfer && app.open_playlist_index.is_none();
                let (tr_r, tr_resp) = ui.allocate_exact_size(vec2(w, 34.0), Sense::click());
                tr_resp.widget_info(|| {
                    WidgetInfo::selected(
                        WidgetType::SelectableLabel,
                        true,
                        tr_sel,
                        "Import & Export öffnen (Ctrl+Shift+T)",
                    )
                });
                if tr_sel || tr_resp.hovered() {
                    ui.painter().rect_filled(
                        tr_r.shrink2(vec2(8.0, 2.0)),
                        CornerRadius::same(6),
                        if tr_sel {
                            blend_color(p.surface_2, p.accent, 0.20)
                        } else {
                            p.surface_2
                        },
                    );
                }
                paint_icon(
                    ui.painter(),
                    pos2(tr_r.left() + 22.0, tr_r.center().y),
                    15.0,
                    Icon::Folder,
                    if tr_sel { p.accent_text } else { p.text_secondary },
                );
                ui.painter().text(
                    pos2(tr_r.left() + 40.0, tr_r.center().y),
                    Align2::LEFT_CENTER,
                    "Import & Export",
                    if tr_sel { font_semibold(13.5) } else { font_medium(13.5) },
                    if tr_sel { p.text_primary } else { p.text_secondary },
                );
                if tr_resp.has_focus() {
                    paint_focus_ring(ui.painter(), tr_r.shrink2(vec2(8.0, 2.0)), 6, p.focus_ring);
                }
                if tr_resp
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text("Import & Export Workbench (Ctrl+Shift+T)")
                    .clicked()
                {
                    app.open_transfer_workbench();
                }
                vspace(ui, 6.0);

                // Favorites quick item (zero-clone track count, supports SQLite-paged 100k libraries)
                let total_ws_tracks = app.workspace_track_count();
                if total_ws_tracks > 0 {
                    let (r, resp) = ui.allocate_exact_size(vec2(w, 58.0), Sense::click());
                    resp.widget_info(|| {
                        WidgetInfo::labeled(
                            WidgetType::Button,
                            true,
                            format!("Favoriten, {total_ws_tracks} Titel"),
                        )
                    });
                    if resp.hovered() {
                        ui.painter().rect_filled(
                            r.shrink2(vec2(6.0, 2.0)),
                            CornerRadius::same(6),
                            p.surface_2,
                        );
                    }
                    let ar = Rect::from_min_size(pos2(r.left() + 10.0, r.top() + 5.0), vec2(48.0, 48.0));
                    paint_favorites_emblem(ui.painter(), ar, 6);
                    paint_single_line_ellipsis(
                        ui.painter(),
                        pos2(ar.right() + 10.0, r.top() + 12.0),
                        w - 78.0,
                        "Favoriten",
                        font_semibold(14.0),
                        p.text_primary,
                    );
                    paint_single_line_ellipsis(
                        ui.painter(),
                        pos2(ar.right() + 10.0, r.top() + 32.0),
                        w - 78.0,
                        &format!("{total_ws_tracks} Titel"),
                        font_regular(12.0),
                        p.text_secondary,
                    );
                    if resp.has_focus() {
                        paint_focus_ring(ui.painter(), r.shrink2(vec2(6.0, 2.0)), 6, p.focus_ring);
                    }
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        if app.is_local_paged() {
                            app.play_paged_local_row(0, false);
                        } else {
                            let tracks = app.workspace_tracks_arc();
                            app.play_from_arc(tracks, 0);
                        }
                    }
                }

                // Virtualized playlists or radio stations list
                let playlists = app.workspace_playlists_arc();
                let prov = app.active_workspace_provider();
                if !playlists.is_empty() {
                    ScrollArea::vertical()
                        .id_salt("lib_sb_pl_scroll")
                        .auto_shrink([false, false])
                        .show_rows(ui, 58.0, playlists.len(), |ui, range| {
                            for idx in range {
                                let pl = &playlists[idx];
                                let active = app.open_playlist_index == Some(idx);
                                let (r, resp) = ui.allocate_exact_size(vec2(w, 58.0), Sense::click());
                                resp.widget_info(|| {
                                    WidgetInfo::labeled(WidgetType::Button, true, &pl.name)
                                });
                                if active || resp.hovered() {
                                    ui.painter().rect_filled(
                                        r.shrink2(vec2(6.0, 2.0)),
                                        CornerRadius::same(6),
                                        p.surface_2,
                                    );
                                }
                                let ar = Rect::from_min_size(
                                    pos2(r.left() + 10.0, r.top() + 5.0),
                                    vec2(48.0, 48.0),
                                );
                                let cover = app.playlist_cover_url(prov, &pl.id.opaque_id).map(ToString::to_string);
                                let art = app.resolve_artwork(prov, cover.as_deref(), ctx);
                                paint_cover_art(ui.painter(), ar, 5, art.as_ref(), &pl.name);
                                paint_single_line_ellipsis(
                                    ui.painter(),
                                    pos2(ar.right() + 10.0, r.top() + 12.0),
                                    w - 78.0,
                                    &pl.name,
                                    font_medium(13.5),
                                    if active { p.accent_text } else { p.text_primary },
                                );
                                paint_single_line_ellipsis(
                                    ui.painter(),
                                    pos2(ar.right() + 10.0, r.top() + 32.0),
                                    w - 78.0,
                                    "Playlist",
                                    font_regular(12.0),
                                    p.text_secondary,
                                );
                                if resp.has_focus() {
                                    paint_focus_ring(ui.painter(), r.shrink2(vec2(6.0, 2.0)), 6, p.focus_ring);
                                }
                                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                    app.open_playlist_by_index(idx);
                                }
                            }
                        });
                } else if app.workspace == ActiveWorkspace::LocalAndRadio {
                    let stations = Arc::clone(&app.stations);
                    ScrollArea::vertical()
                        .id_salt("lib_sb_radio_scroll")
                        .auto_shrink([false, false])
                        .show_rows(ui, 52.0, stations.len(), |ui, range| {
                            for idx in range {
                                let st = &stations[idx];
                                let (r, resp) = ui.allocate_exact_size(vec2(w, 52.0), Sense::click());
                                resp.widget_info(|| {
                                    WidgetInfo::labeled(
                                        WidgetType::Button,
                                        true,
                                        format!("Live Radio: {}", st.name),
                                    )
                                });
                                if resp.hovered() {
                                    ui.painter().rect_filled(
                                        r.shrink2(vec2(6.0, 2.0)),
                                        CornerRadius::same(6),
                                        p.surface_2,
                                    );
                                }
                                let ar = Rect::from_min_size(
                                    pos2(r.left() + 10.0, r.top() + 6.0),
                                    vec2(40.0, 40.0),
                                );
                                // Single-pass Radio icon (fixes double-painted Radio + MusicNote!)
                                paint_cover_art_with_icon(
                                    ui.painter(),
                                    ar,
                                    5,
                                    None,
                                    &st.name,
                                    Icon::Radio,
                                );
                                paint_single_line_ellipsis(
                                    ui.painter(),
                                    pos2(ar.right() + 10.0, r.top() + 9.0),
                                    w - 70.0,
                                    &st.name,
                                    font_medium(13.0),
                                    p.text_primary,
                                );
                                paint_single_line_ellipsis(
                                    ui.painter(),
                                    pos2(ar.right() + 10.0, r.top() + 27.0),
                                    w - 70.0,
                                    "Live Radio",
                                    font_regular(11.5),
                                    p.text_secondary,
                                );
                                if resp.has_focus() {
                                    paint_focus_ring(ui.painter(), r.shrink2(vec2(6.0, 2.0)), 6, p.focus_ring);
                                }
                                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                    app.play_radio_station(st.clone());
                                }
                            }
                        });
                }
            });
        });
    }

    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(p.bg))
        .show(ctx, |ui| {
            let outer = ui.max_rect();
            let stage = Rect::from_min_max(
                pos2(outer.left() + 4.0, outer.top() + 8.0),
                pos2(outer.right() - 8.0, outer.bottom() - 8.0),
            );
            ui.painter().rect(
                stage,
                CornerRadius::same(10),
                p.surface_1,
                Stroke::new(1.0_f32, p.border),
                StrokeKind::Inside,
            );
            let dom = app.ambient_dominant_color();
            paint_vertical_gradient_2(
                ui.painter(),
                Rect::from_min_max(stage.left_top(), pos2(stage.right(), stage.top() + 180.0)),
                blend_color(p.surface_1, dom, 0.16),
                p.surface_1,
            );

            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(stage.shrink(2.0)), |ui| {
                let w = ui.available_width();
                if let Some(pl_idx) = app.open_playlist_index {
                    render_desktop_playlist_detail(app, ui, ctx, p, pl_idx);
                } else {
                    vspace(ui, 14.0);
                    ui.horizontal(|ui| {
                        ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                        render_desktop_workspace_pills(app, ui, p, ChipStyle::SolidPill);
                    });
                    vspace(ui, 12.0);
                    render_inline_error_banner(app, ui, p, w);

                    match app.nav_tab {
                        DesktopNavTab::Downloads => {
                            offline_ui::render_downloads_workspace(app, ui, ctx, p, w);
                        }
                        DesktopNavTab::Transfer => {
                            transfer_ui::render_transfer_workbench(app, ui, ctx, p, w);
                        }
                        DesktopNavTab::Search => {
                            render_desktop_search_view(app, ui, ctx, p, w);
                        }
                        DesktopNavTab::Library => {
                            render_desktop_library_view(app, ui, ctx, p, w);
                        }
                        DesktopNavTab::Home => {
                            ScrollArea::vertical()
                                .id_salt("lib_stage_home_scroll")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    render_desktop_provider_banner(app, ui, p, w);
                                    let shortcuts = app.build_shortcuts();
                                    if !shortcuts.is_empty() {
                                        let cols = if w > 820.0 { 3 } else { 2 };
                                        let gap = 10.0;
                                        let tw = ((w - 40.0 - gap * (cols as f32 - 1.0))
                                            / cols as f32)
                                            .max(150.0);
                                        let prov = app.active_workspace_provider();
                                        for row in shortcuts.chunks(cols) {
                                            ui.horizontal(|ui| {
                                                ui.allocate_exact_size(
                                                    vec2(20.0, 56.0),
                                                    Sense::hover(),
                                                );
                                                for (ci, item) in row.iter().enumerate() {
                                                    let (rect, resp) = ui.allocate_exact_size(
                                                        vec2(tw, 56.0),
                                                        Sense::click(),
                                                    );
                                                    resp.widget_info(|| {
                                                        WidgetInfo::labeled(
                                                            WidgetType::Button,
                                                            true,
                                                            &item.title,
                                                        )
                                                    });
                                                    ui.painter().rect(
                                                        rect,
                                                        CornerRadius::same(6),
                                                        if resp.hovered() {
                                                            p.surface_3
                                                        } else {
                                                            p.surface_2
                                                        },
                                                        Stroke::new(1.0_f32, p.border),
                                                        StrokeKind::Inside,
                                                    );
                                                    let ar = Rect::from_min_size(
                                                        rect.left_top(),
                                                        vec2(56.0, 56.0),
                                                    );
                                                    if item.is_liked_tile {
                                                        paint_favorites_emblem(ui.painter(), ar, 6);
                                                    } else {
                                                        let art = app.resolve_artwork(
                                                            prov,
                                                            item.cover_url.as_deref(),
                                                            ctx,
                                                        );
                                                        paint_cover_art(
                                                            ui.painter(),
                                                            ar,
                                                            6,
                                                            art.as_ref(),
                                                            &item.title,
                                                        );
                                                    }
                                                    paint_two_line_text(
                                                        ui.painter(),
                                                        Rect::from_min_max(
                                                            pos2(ar.right() + 12.0, rect.top() + 6.0),
                                                            pos2(rect.right() - 10.0, rect.bottom() - 6.0),
                                                        ),
                                                        &item.title,
                                                        font_semibold(13.5),
                                                        p.text_primary,
                                                    );
                                                    if resp.has_focus() {
                                                        paint_focus_ring(
                                                            ui.painter(),
                                                            rect,
                                                            6,
                                                            p.focus_ring,
                                                        );
                                                    }
                                                    if resp
                                                        .on_hover_cursor(CursorIcon::PointingHand)
                                                        .clicked()
                                                    {
                                                        app.activate_shortcut(item);
                                                    }
                                                    if ci + 1 < row.len() {
                                                        ui.allocate_exact_size(
                                                            vec2(gap, 56.0),
                                                            Sense::hover(),
                                                        );
                                                    }
                                                }
                                            });
                                            vspace(ui, gap);
                                        }
                                        vspace(ui, 18.0);
                                    }
                                    render_desktop_playlists_carousel(
                                        app,
                                        ui,
                                        ctx,
                                        p,
                                        "Deine Playlists",
                                        6,
                                    );
                                    render_desktop_tracks_carousel(app, ui, ctx, p, "Titel", 6);
                                    if app.workspace == ActiveWorkspace::LocalAndRadio {
                                        render_desktop_radio_carousel(app, ui, p);
                                    }
                                    vspace(ui, 24.0);
                                });
                        }
                    }
                }
            });
        });
}

// ============================================================================
// 3. LAYOUT B — DISCOVERY DESKTOP (Ambient Wash + Slim Rail + Alpine Cobalt)
// ============================================================================

fn render_discovery_desktop(app: &mut NativeMusicPlayerApp, ctx: &egui::Context, p: LookPalette) {
    let compact = ctx.screen_rect().width() < COMPACT_WIDTH_BREAKPOINT;

    egui::TopBottomPanel::top("disc_desktop_top")
        .exact_height(if compact { 48.0 } else { 60.0 })
        .frame(egui::Frame::NONE.fill(p.nav_bg).stroke(Stroke::new(1.0_f32, p.divider)))
        .show(ctx, |ui| {
            let rect = ui.max_rect();
            let cy = rect.center().y;
            let badge = Rect::from_center_size(pos2(rect.left() + 26.0, cy), vec2(28.0, 28.0));
            paint_favorites_emblem(ui.painter(), badge, 7);
            if !compact {
                ui.painter().text(
                    pos2(badge.right() + 10.0, cy),
                    Align2::LEFT_CENTER,
                    "ZeroLog",
                    font_bold(18.5),
                    p.text_primary,
                );
            }

            let left_x = if compact { badge.right() + 12.0 } else { 214.0 };
            let right_x = (rect.right() - 174.0).max(left_x + 120.0);
            let avail_sw = (right_x - left_x).max(120.0);
            let sw = if compact {
                avail_sw
            } else {
                (rect.width() * 0.40).clamp(200.0, 460.0).min(avail_sw)
            };
            let sr = Rect::from_min_size(pos2(left_x, cy - 17.0), vec2(sw, 34.0));
            render_inline_search_box(app, ui, p, sr, 9, "disc_search_input");

            render_top_right_utility_buttons(app, ui, p, rect, "disc");
        });

    let nav_items = [
        (DesktopNavTab::Home, "Start", Icon::HomeFilled),
        (DesktopNavTab::Search, "Suche", Icon::Explore),
        (DesktopNavTab::Library, "Mediathek", Icon::LibraryFilled),
        (DesktopNavTab::Downloads, "Downloads", Icon::Folder),
        (DesktopNavTab::Transfer, "Import & Export", Icon::Folder),
    ];

    if compact {
        egui::TopBottomPanel::top("disc_compact_strip")
            .exact_height(36.0)
            .frame(egui::Frame::NONE.fill(p.surface_1).stroke(Stroke::new(1.0_f32, p.divider)))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.allocate_exact_size(vec2(10.0, 1.0), Sense::hover());
                    for (tab, label, _) in nav_items {
                        let active = app.nav_tab == tab && app.open_playlist_index.is_none();
                        if filter_chip(ui, label, active, ChipStyle::OutlinedSurface, &p).clicked() {
                            match tab {
                                DesktopNavTab::Downloads => app.open_downloads_workspace(),
                                DesktopNavTab::Transfer => app.open_transfer_workbench(),
                                _ => {
                                    app.nav_tab = tab;
                                    app.open_playlist_index = None;
                                }
                            }
                        }
                        ui.allocate_exact_size(vec2(5.0, 1.0), Sense::hover());
                    }
                });
            });
    } else {
        egui::SidePanel::left("disc_desktop_rail")
            .exact_width(206.0)
            .resizable(false)
            .frame(egui::Frame::NONE.fill(p.surface_1).stroke(Stroke::new(1.0_f32, p.divider)))
            .show(ctx, |ui| {
                let w = ui.available_width();
                vspace(ui, 10.0);
                for (tab, label, icon) in nav_items {
                    let active = app.nav_tab == tab && app.open_playlist_index.is_none();
                    let (r, resp) = ui.allocate_exact_size(vec2(w, 44.0), Sense::click());
                    resp.widget_info(|| {
                        WidgetInfo::selected(WidgetType::SelectableLabel, true, active, label)
                    });
                    if active || resp.hovered() {
                        ui.painter().rect_filled(
                            r.shrink2(vec2(10.0, 2.0)),
                            CornerRadius::same(8),
                            if active {
                                blend_color(p.surface_2, p.accent, 0.22)
                            } else {
                                p.surface_2
                            },
                        );
                    }
                    if tab == DesktopNavTab::Downloads {
                        offline_ui::paint_download_glyph(
                            ui.painter(),
                            pos2(r.left() + 28.0, r.center().y),
                            18.0,
                            if active { p.accent_text } else { p.text_secondary },
                        );
                    } else {
                        paint_icon(
                            ui.painter(),
                            pos2(r.left() + 28.0, r.center().y),
                            18.0,
                            icon,
                            if active { p.accent_text } else { p.text_secondary },
                        );
                    }
                    ui.painter().text(
                        pos2(r.left() + 52.0, r.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        if active { font_semibold(14.0) } else { font_medium(14.0) },
                        if active { p.text_primary } else { p.text_secondary },
                    );
                    if resp.has_focus() {
                        paint_focus_ring(ui.painter(), r.shrink2(vec2(10.0, 2.0)), 8, p.focus_ring);
                    }
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        match tab {
                            DesktopNavTab::Downloads => app.open_downloads_workspace(),
                            DesktopNavTab::Transfer => app.open_transfer_workbench(),
                            _ => {
                                app.nav_tab = tab;
                                app.open_playlist_index = None;
                            }
                        }
                    }
                }
            });
    }

    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(p.bg))
        .show(ctx, |ui| {
            let full = ui.max_rect();
            let dom = app.ambient_dominant_color();
            paint_vertical_gradient_3(
                ui.painter(),
                Rect::from_min_max(full.left_top(), pos2(full.right(), full.top() + 240.0)),
                blend_color(p.bg, dom, 0.22),
                blend_color(p.bg, dom, 0.08),
                0.55,
                p.bg,
            );

            let w = ui.available_width();
            if let Some(pl_idx) = app.open_playlist_index {
                render_desktop_playlist_detail(app, ui, ctx, p, pl_idx);
            } else {
                vspace(ui, 14.0);
                ui.horizontal(|ui| {
                    ui.allocate_exact_size(vec2(24.0, 1.0), Sense::hover());
                    render_desktop_workspace_pills(app, ui, p, ChipStyle::OutlinedSurface);
                });
                vspace(ui, 12.0);
                render_inline_error_banner(app, ui, p, w);

                match app.nav_tab {
                    DesktopNavTab::Downloads => {
                        offline_ui::render_downloads_workspace(app, ui, ctx, p, w);
                    }
                    DesktopNavTab::Transfer => {
                        transfer_ui::render_transfer_workbench(app, ui, ctx, p, w);
                    }
                    DesktopNavTab::Search => {
                        render_desktop_search_view(app, ui, ctx, p, w);
                    }
                    DesktopNavTab::Library => {
                        render_desktop_library_view(app, ui, ctx, p, w);
                    }
                    DesktopNavTab::Home => {
                        ScrollArea::vertical()
                            .id_salt("disc_stage_home_scroll")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                render_desktop_provider_banner(app, ui, p, w);
                                if app.workspace_track_count() > 0 {
                                    render_desktop_tracks_carousel(
                                        app,
                                        ui,
                                        ctx,
                                        p,
                                        "Direkt abspielen",
                                        8,
                                    );
                                }
                                render_desktop_playlists_carousel(
                                    app,
                                    ui,
                                    ctx,
                                    p,
                                    "Deine Playlists",
                                    8,
                                );
                                if app.workspace == ActiveWorkspace::LocalAndRadio {
                                    render_desktop_radio_carousel(app, ui, p);
                                }
                                vspace(ui, 24.0);
                            });
                    }
                }
            }
        });
}

// ============================================================================
// 4. LAYOUT C — CLASSIC DESKTOP (Dense Virtualized Table + Search + Copper-Gold)
// ============================================================================

fn render_classic_desktop(app: &mut NativeMusicPlayerApp, ctx: &egui::Context, p: LookPalette) {
    let compact = ctx.screen_rect().width() < COMPACT_WIDTH_BREAKPOINT;

    egui::TopBottomPanel::top("cl_desktop_top")
        .exact_height(if compact { 48.0 } else { 58.0 })
        .frame(egui::Frame::NONE.fill(p.nav_bg).stroke(Stroke::new(1.0_f32, p.divider)))
        .show(ctx, |ui| {
            let rect = ui.max_rect();
            let cy = rect.center().y;
            paint_icon(ui.painter(), pos2(20.0, cy), 19.0, Icon::Equalizer, p.accent);
            if !compact {
                ui.painter().text(
                    pos2(40.0, cy),
                    Align2::LEFT_CENTER,
                    "Classic",
                    font_bold(17.5),
                    p.text_primary,
                );
            }

            let tabs = [
                (ClassicSubTab::Tracks, "TITEL"),
                (ClassicSubTab::Playlists, "PLAYLISTS"),
                (ClassicSubTab::Radio, "RADIO"),
            ];
            let tab_w = if compact { 60.0 } else { 78.0 };
            let mut tx = if compact { 40.0 } else { 122.0 };
            for (sub, lbl) in tabs {
                let active = app.classic_sub_tab == sub
                    && app.nav_tab != DesktopNavTab::Search
                    && app.nav_tab != DesktopNavTab::Downloads
                    && app.nav_tab != DesktopNavTab::Transfer;
                let r = Rect::from_min_size(pos2(tx, rect.top()), vec2(tab_w, rect.height()));
                let resp = ui.interact(r, Id::new(("cl_d_tab", lbl)), Sense::click());
                resp.widget_info(|| {
                    WidgetInfo::selected(WidgetType::SelectableLabel, true, active, lbl)
                });
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    lbl,
                    if active {
                        font_bold(if compact { 10.5 } else { 12.0 })
                    } else {
                        font_medium(if compact { 10.5 } else { 12.0 })
                    },
                    if active { p.accent_text } else { p.text_secondary },
                );
                if active {
                    ui.painter().rect_filled(
                        Rect::from_min_max(
                            pos2(r.left() + 6.0, r.bottom() - 3.0),
                            pos2(r.right() - 6.0, r.bottom()),
                        ),
                        CornerRadius::ZERO,
                        p.accent,
                    );
                }
                if resp.has_focus() {
                    paint_focus_ring(ui.painter(), r.shrink(4.0), 6, p.focus_ring);
                }
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    app.classic_sub_tab = sub;
                    app.nav_tab = DesktopNavTab::Home;
                    app.open_playlist_index = None;
                }
                tx += tab_w + 2.0;
            }

            // First-class Classic top-bar Native Downloads destination
            let dl_active = app.nav_tab == DesktopNavTab::Downloads;
            let dl_w = if compact { 42.0 } else { 92.0 };
            let dl_r = Rect::from_min_size(pos2(tx, rect.top()), vec2(dl_w, rect.height()));
            let dl_resp = ui.interact(dl_r, Id::new("cl_d_tab_downloads"), Sense::click());
            dl_resp.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::SelectableLabel,
                    true,
                    dl_active,
                    "Downloads (Ctrl+Shift+D)",
                )
            });
            ui.painter().text(
                dl_r.center(),
                Align2::CENTER_CENTER,
                if compact { "DL" } else { "DOWNLOADS" },
                if dl_active {
                    font_bold(if compact { 10.5 } else { 12.0 })
                } else {
                    font_medium(if compact { 10.5 } else { 12.0 })
                },
                if dl_active { p.accent_text } else { p.text_secondary },
            );
            if dl_active {
                ui.painter().rect_filled(
                    Rect::from_min_max(
                        pos2(dl_r.left() + 6.0, dl_r.bottom() - 3.0),
                        pos2(dl_r.right() - 6.0, dl_r.bottom()),
                    ),
                    CornerRadius::ZERO,
                    p.accent,
                );
            }
            if dl_resp.has_focus() {
                paint_focus_ring(ui.painter(), dl_r.shrink(4.0), 6, p.focus_ring);
            }
            if dl_resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Native Downloads Workspace (Ctrl+Shift+D)")
                .clicked()
            {
                app.open_downloads_workspace();
            }
            tx += dl_w + 4.0;

            // First-class Classic top-bar Import & Export destination
            let tr_active = app.nav_tab == DesktopNavTab::Transfer;
            let tr_w = if compact { 64.0 } else { 86.0 };
            let tr_r = Rect::from_min_size(pos2(tx, rect.top()), vec2(tr_w, rect.height()));
            let tr_resp = ui.interact(tr_r, Id::new("cl_d_tab_transfer"), Sense::click());
            tr_resp.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::SelectableLabel,
                    true,
                    tr_active,
                    "Import & Export (Ctrl+Shift+T)",
                )
            });
            ui.painter().text(
                tr_r.center(),
                Align2::CENTER_CENTER,
                if compact { "IMPORT" } else { "TRANSFER" },
                if tr_active {
                    font_bold(if compact { 10.5 } else { 12.0 })
                } else {
                    font_medium(if compact { 10.5 } else { 12.0 })
                },
                if tr_active { p.accent_text } else { p.text_secondary },
            );
            if tr_active {
                ui.painter().rect_filled(
                    Rect::from_min_max(
                        pos2(tr_r.left() + 6.0, tr_r.bottom() - 3.0),
                        pos2(tr_r.right() - 6.0, tr_r.bottom()),
                    ),
                    CornerRadius::ZERO,
                    p.accent,
                );
            }
            if tr_resp.has_focus() {
                paint_focus_ring(ui.painter(), tr_r.shrink(4.0), 6, p.focus_ring);
            }
            if tr_resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Import & Export Workbench (Ctrl+Shift+T)")
                .clicked()
            {
                app.open_transfer_workbench();
            }
            tx += tr_w + 6.0;

            // Classic Search Bar (dynamically sized; fits cleanly at 512 dp without overlap!)
            let right_reserve = if compact { 174.0 } else { 272.0 };
            let search_left = tx;
            let avail_sw = (rect.right() - right_reserve) - search_left;
            if avail_sw >= 84.0 {
                let sw = avail_sw.min(340.0);
                let sr = Rect::from_min_size(pos2(search_left, cy - 17.0), vec2(sw, 34.0));
                render_inline_search_box(app, ui, p, sr, 8, "classic_search_input");
            }

            if !compact {
                // Shuffle button
                let shuf_r = Rect::from_center_size(pos2(rect.right() - 220.0, cy), vec2(84.0, 32.0));
                let shuf_resp = ui.interact(shuf_r, Id::new("cl_d_shuf"), Sense::click());
                shuf_resp.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Button, true, "Zufallswiedergabe starten")
                });
                ui.painter().rect_filled(
                    shuf_r,
                    CornerRadius::same(16),
                    if shuf_resp.hovered() {
                        blend_color(p.accent, Color32::WHITE, 0.1)
                    } else {
                        p.accent
                    },
                );
                ui.painter().text(
                    shuf_r.center(),
                    Align2::CENTER_CENTER,
                    "Shuffle",
                    font_bold(12.5),
                    p.on_accent,
                );
                if shuf_resp.has_focus() {
                    paint_focus_ring(ui.painter(), shuf_r, 16, p.focus_ring);
                }
                if shuf_resp
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text("Zufallswiedergabe (S)")
                    .clicked()
                {
                    app.play_shuffle_workspace();
                }
            }

            render_top_right_utility_buttons(app, ui, p, rect, "cl");
        });

    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(p.bg))
        .show(ctx, |ui| {
            let w = ui.available_width();
            if let Some(pl_idx) = app.open_playlist_index {
                render_desktop_playlist_detail(app, ui, ctx, p, pl_idx);
            } else {
                vspace(ui, 12.0);
                ui.horizontal(|ui| {
                    ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                    render_desktop_workspace_pills(app, ui, p, ChipStyle::SolidPill);
                });
                vspace(ui, 10.0);
                render_inline_error_banner(app, ui, p, w);

                if app.nav_tab == DesktopNavTab::Downloads {
                    offline_ui::render_downloads_workspace(app, ui, ctx, p, w);
                } else if app.nav_tab == DesktopNavTab::Transfer {
                    transfer_ui::render_transfer_workbench(app, ui, ctx, p, w);
                } else if app.nav_tab == DesktopNavTab::Search && !app.search_query.trim().is_empty() {
                    render_desktop_search_view(app, ui, ctx, p, w);
                } else {
                    match app.classic_sub_tab {
                        ClassicSubTab::Tracks => {
                            render_desktop_provider_banner(app, ui, p, w);
                            if app.is_local_paged() {
                                if app.local_track_count() > 0 {
                                    render_paged_local_tracks_table(
                                        app,
                                        ui,
                                        ctx,
                                        p,
                                        w,
                                        false,
                                        true,
                                        "cl_tracks_virt",
                                    );
                                }
                            } else {
                                let tracks = app.workspace_tracks_arc();
                                if !tracks.is_empty() {
                                    render_virtualized_tracks_table(
                                        app,
                                        ui,
                                        ctx,
                                        p,
                                        w,
                                        tracks,
                                        true,
                                        "cl_tracks_virt",
                                    );
                                }
                            }
                        }
                        ClassicSubTab::Playlists => {
                            ScrollArea::vertical()
                                .id_salt("cl_pl_scroll")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    render_desktop_provider_banner(app, ui, p, w);
                                    render_desktop_playlists_carousel(
                                        app,
                                        ui,
                                        ctx,
                                        p,
                                        "Playlists",
                                        6,
                                    );
                                    vspace(ui, 20.0);
                                });
                        }
                        ClassicSubTab::Radio => {
                            let stations = Arc::clone(&app.stations);
                            ScrollArea::vertical()
                                .id_salt("cl_radio_scroll")
                                .auto_shrink([false, false])
                                .show_rows(ui, 48.0, stations.len(), |ui, range| {
                                    for idx in range {
                                        let st = &stations[idx];
                                        let (r, resp) =
                                            ui.allocate_exact_size(vec2(w, 48.0), Sense::click());
                                        resp.widget_info(|| {
                                            WidgetInfo::labeled(
                                                WidgetType::Button,
                                                true,
                                                format!("Live Radio {}, {}", st.name, st.genre),
                                            )
                                        });
                                        if resp.hovered() {
                                            ui.painter().rect_filled(
                                                r,
                                                CornerRadius::ZERO,
                                                p.surface_2,
                                            );
                                        }
                                        paint_icon(
                                            ui.painter(),
                                            pos2(r.left() + 28.0, r.center().y),
                                            16.0,
                                            Icon::Radio,
                                            p.accent_text,
                                        );
                                        paint_single_line_ellipsis(
                                            ui.painter(),
                                            pos2(r.left() + 52.0, r.top() + 14.0),
                                            w * 0.4,
                                            &st.name,
                                            font_medium(14.0),
                                            p.text_primary,
                                        );
                                        paint_single_line_ellipsis(
                                            ui.painter(),
                                            pos2(r.left() + w * 0.48, r.top() + 14.0),
                                            w * 0.3,
                                            &st.genre,
                                            font_regular(13.0),
                                            p.text_secondary,
                                        );
                                        ui.painter().text(
                                            pos2(r.right() - 20.0, r.center().y),
                                            Align2::RIGHT_CENTER,
                                            &st.bitrate,
                                            font_mono(12.0),
                                            p.accent_text,
                                        );
                                        if resp.has_focus() {
                                            paint_focus_ring(ui.painter(), r.shrink(2.0), 4, p.focus_ring);
                                        }
                                        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                            app.play_radio_station(st.clone());
                                        }
                                    }
                                });
                        }
                    }
                }
            }
        });
}

// ============================================================================
// 5. SHARED COMPONENTS: ERROR / EXPIRED / APPROVAL BANNERS, VIRTUALIZED LISTS
// ============================================================================

fn render_inline_error_banner(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    p: LookPalette,
    w: f32,
) {
    let Some(banner) = app.last_error.clone() else {
        return;
    };
    #[allow(unused_variables)]
    let bw = (w - 40.0).max(260.0);
    let mut trigger_retry = None;
    let mut dismiss = false;

    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
        egui::Frame::NONE
            .fill(p.danger_bg)
            .stroke(Stroke::new(1.0_f32, p.danger))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(bw - 28.0);
                ui.horizontal(|ui| {
                    let (ir, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                    paint_icon(ui.painter(), ir.center(), 16.0, Icon::Alert, p.danger);
                    ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                    ui.vertical(|ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&banner.message)
                                    .font(font_medium(13.0))
                                    .color(p.text_primary),
                            )
                            .wrap(),
                        );
                        vspace(ui, 6.0);
                        ui.horizontal(|ui| {
                            if banner.retry != RetryAction::None
                                && small_pill_button(
                                    ui,
                                    "Erneut versuchen",
                                    p.danger,
                                    Color32::WHITE,
                                    None,
                                    p.focus_ring,
                                )
                                .clicked()
                            {
                                trigger_retry = Some(banner.retry);
                            }
                            if banner.retry != RetryAction::None {
                                ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                            }
                            if small_pill_button(
                                ui,
                                "Schliessen",
                                p.surface_2,
                                p.text_primary,
                                Some(Stroke::new(1.0_f32, p.border)),
                                p.focus_ring,
                            )
                            .clicked()
                            {
                                dismiss = true;
                            }
                        });
                    });
                });
            });
    });
    vspace(ui, 12.0);

    if let Some(act) = trigger_retry {
        app.execute_retry(act);
    } else if dismiss {
        app.last_error = None;
    }
}

fn render_desktop_provider_banner(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    p: LookPalette,
    w: f32,
) {
    #[allow(unused_variables)]
    let bw = (w - 40.0).max(260.0);
    match app.workspace {
        #[cfg(any(
            feature = "provider-spotify-gated",
            feature = "provider-spotify-live"
        ))]
        ActiveWorkspace::Spotify if !app.is_spotify_connected() => {
            let is_expired = app.spotify_state == ConnectionState::Expired;
            let fill = if is_expired { p.warning_bg } else { p.surface_2 };
            let stroke_col = if is_expired { p.warning } else { p.border };

            #[cfg(feature = "provider-spotify-live")]
            let (title, body, primary_btn) = match &app.spotify_state {
                ConnectionState::Expired => (
                    "Spotify-Sitzung abgelaufen",
                    "Gespeicherte Tokens wurden sicher gelöscht. Bitte erneut über offizielles Spotify OAuth 2.0 PKCE anmelden.".to_string(),
                    "Neu anmelden",
                ),
                ConnectionState::Cancelled => (
                    "Spotify-Anmeldung abgebrochen",
                    "Du kannst die Verbindung jederzeit über offizielles Spotify OAuth 2.0 PKCE starten oder Spotify im Browser öffnen.".to_string(),
                    "Spotify verbinden",
                ),
                ConnectionState::Denied(m) => (
                    "Spotify — Zugriff verweigert",
                    m.clone(),
                    "Erneut versuchen",
                ),
                ConnectionState::Unavailable(m) => (
                    "Spotify — Developer OAuth (PKCE S256)",
                    m.clone(),
                    if app.effective_spotify_client_id().is_some() {
                        "Spotify verbinden"
                    } else {
                        "OAuth Client ID einrichten"
                    },
                ),
                _ => (
                    "Spotify verbinden (Offizielles OAuth 2.0 PKCE)",
                    "Nutzt ausschliesslich die offizielle Spotify Web API & Spotify Connect. Keine lokalen DSP-Filter, strikte Katalog-Isolation.".to_string(),
                    "Spotify verbinden",
                ),
            };

            #[cfg(not(feature = "provider-spotify-live"))]
            let (title, body, primary_btn) = (
                "Spotify — Approval Pending / Official Handoff",
                "In diesem Multi-Service-Build ist die Live-Spotify-API gemäss Spotify Policy III.5 deaktiviert, bis eine schriftliche Partner-Freigabe vorliegt. Du kannst Spotify jederzeit direkt über den offiziellen Browser-Handoff öffnen.".to_string(),
                "In Spotify öffnen",
            );

            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                egui::Frame::NONE
                    .fill(fill)
                    .stroke(Stroke::new(1.0_f32, stroke_col))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        ui.set_width(bw - 32.0);
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new(title)
                                    .font(font_semibold(15.0))
                                    .color(p.text_primary),
                            );
                            vspace(ui, 4.0);
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(body)
                                        .font(font_regular(12.5))
                                        .color(p.text_secondary),
                                )
                                .wrap(),
                            );
                            vspace(ui, 10.0);
                            ui.horizontal_wrapped(|ui| {
                                if small_pill_button(
                                    ui,
                                    primary_btn,
                                    p.accent,
                                    p.on_accent,
                                    None,
                                    p.focus_ring,
                                )
                                .clicked()
                                {
                                    app.start_spotify_one_click_login();
                                }
                                ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                                if small_pill_button(
                                    ui,
                                    "open.spotify.com",
                                    p.surface_1,
                                    p.text_primary,
                                    Some(Stroke::new(1.0_f32, p.border)),
                                    p.focus_ring,
                                )
                                .clicked()
                                {
                                    app.open_external_url("https://open.spotify.com/");
                                }
                            });
                        });
                    });
            });
            vspace(ui, 14.0);
        }

        #[cfg(feature = "provider-youtube")]
        ActiveWorkspace::YouTube if !app.is_youtube_connected() => {
            let is_expired = app.youtube_state == ConnectionState::Expired;
            let fill = if is_expired { p.warning_bg } else { p.surface_2 };
            let stroke_col = if is_expired { p.warning } else { p.border };
            let (title, body, primary_btn) = match &app.youtube_state {
                ConnectionState::Expired => (
                    "YouTube-Sitzung abgelaufen",
                    "Gespeicherte Tokens wurden sicher gelöscht. Bitte erneut über offizielles Google OAuth 2.0 anmelden.".to_string(),
                    "Neu anmelden",
                ),
                ConnectionState::Cancelled => (
                    "YouTube-Anmeldung abgebrochen",
                    "Starte die Anmeldung jederzeit erneut über offizielles Google OAuth 2.0 (youtube.readonly) oder öffne YouTube Music im Browser.".to_string(),
                    "YouTube verbinden",
                ),
                ConnectionState::Denied(m) => (
                    "YouTube Music — Zugriff verweigert",
                    m.clone(),
                    "Erneut versuchen",
                ),
                ConnectionState::Unavailable(m) => (
                    "YouTube Music — Developer OAuth (PKCE S256)",
                    m.clone(),
                    if app.effective_youtube_client_id().is_some() {
                        "YouTube verbinden"
                    } else {
                        "OAuth Client ID einrichten"
                    },
                ),
                _ => (
                    "YouTube Music verbinden (Offizielle Data API v3 + IFrame)",
                    "Offizielles Google OAuth 2.0 PKCE ohne Cookies. Wiedergabe erfolgt ausschliesslich im sichtbaren offiziellen YouTube IFrame Player (>= 220x220).".to_string(),
                    "YouTube verbinden",
                ),
            };

            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                egui::Frame::NONE
                    .fill(fill)
                    .stroke(Stroke::new(1.0_f32, stroke_col))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        ui.set_width(bw - 32.0);
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new(title)
                                    .font(font_semibold(15.0))
                                    .color(p.text_primary),
                            );
                            vspace(ui, 4.0);
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(body)
                                        .font(font_regular(12.5))
                                        .color(p.text_secondary),
                                )
                                .wrap(),
                            );
                            vspace(ui, 10.0);
                            ui.horizontal_wrapped(|ui| {
                                if small_pill_button(
                                    ui,
                                    primary_btn,
                                    p.accent,
                                    p.on_accent,
                                    None,
                                    p.focus_ring,
                                )
                                .clicked()
                                {
                                    app.start_youtube_one_click_login();
                                }
                                ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                                if small_pill_button(
                                    ui,
                                    "music.youtube.com",
                                    p.surface_1,
                                    p.text_primary,
                                    Some(Stroke::new(1.0_f32, p.border)),
                                    p.focus_ring,
                                )
                                .clicked()
                                {
                                    app.open_external_url("https://music.youtube.com/");
                                }
                            });
                        });
                    });
            });
            vspace(ui, 14.0);
        }

        ActiveWorkspace::LocalAndRadio if app.local_track_count() == 0 => {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                if small_pill_button(
                    ui,
                    "PC-Musikordner scannen",
                    p.surface_2,
                    p.text_primary,
                    Some(Stroke::new(1.0_f32, p.border)),
                    p.focus_ring,
                )
                .clicked()
                {
                    app.scan_local_music();
                }
                ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                if small_pill_button(
                    ui,
                    "Ordner in Einstellungen…",
                    p.surface_1,
                    p.text_secondary,
                    Some(Stroke::new(1.0_f32, p.border)),
                    p.focus_ring,
                )
                .clicked()
                {
                    app.settings_modal_open = true;
                }
                #[cfg(feature = "synthetic-mock")]
                {
                    ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                    if small_pill_button(
                        ui,
                        "Demo-Titel laden",
                        p.accent,
                        p.on_accent,
                        None,
                        p.focus_ring,
                    )
                    .clicked()
                    {
                        app.load_synthetic_mock_library();
                    }
                }
            });
            vspace(ui, 12.0);
        }
        _ => {}
    }
}

fn render_desktop_playlists_carousel(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    ctx: &egui::Context,
    p: LookPalette,
    heading: &str,
    radius: u8,
) {
    let playlists = app.workspace_playlists_arc();
    if playlists.is_empty() {
        return;
    }
    let prov = app.active_workspace_provider();

    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
        ui.label(
            egui::RichText::new(heading)
                .font(font_bold(20.0))
                .color(p.text_primary),
        );
    });
    vspace(ui, 10.0);
    ScrollArea::horizontal()
        .id_salt(("d_pl_car", app.workspace as u8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                for (idx, pl) in playlists.iter().enumerate().take(20) {
                    let cw = 160.0;
                    let ch = 212.0;
                    let (r, resp) = ui.allocate_exact_size(vec2(cw, ch), Sense::click());
                    resp.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, true, format!("Playlist {}", pl.name))
                    });
                    if ui.is_rect_visible(r) {
                        if resp.hovered() {
                            ui.painter().rect_filled(
                                r.expand(5.0),
                                CornerRadius::same(8),
                                p.surface_2,
                            );
                        }
                        let ar = Rect::from_min_size(r.left_top(), vec2(cw, cw));
                        let cover = app
                            .playlist_cover_url(prov, &pl.id.opaque_id)
                            .map(ToString::to_string);
                        let art = app.resolve_artwork(prov, cover.as_deref(), ctx);
                        paint_cover_art(ui.painter(), ar, radius, art.as_ref(), &pl.name);
                        paint_single_line_ellipsis(
                            ui.painter(),
                            pos2(r.left(), ar.bottom() + 8.0),
                            cw,
                            &pl.name,
                            font_semibold(13.5),
                            p.text_primary,
                        );
                        paint_single_line_ellipsis(
                            ui.painter(),
                            pos2(r.left(), ar.bottom() + 27.0),
                            cw,
                            pl.owner.as_deref().unwrap_or("Playlist"),
                            font_regular(12.0),
                            p.text_secondary,
                        );
                        if resp.has_focus() {
                            paint_focus_ring(ui.painter(), r, radius, p.focus_ring);
                        }
                    }
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        app.open_playlist_by_index(idx);
                    }
                    ui.allocate_exact_size(vec2(14.0, 1.0), Sense::hover());
                }
            });
        });
    vspace(ui, 20.0);
}

fn render_desktop_tracks_carousel(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    ctx: &egui::Context,
    p: LookPalette,
    heading: &str,
    radius: u8,
) {
    let total_count = app.workspace_track_count();
    if total_count == 0 {
        return;
    }

    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
        ui.label(
            egui::RichText::new(heading)
                .font(font_bold(20.0))
                .color(p.text_primary),
        );
        ui.allocate_exact_size(vec2(12.0, 1.0), Sense::hover());
        if small_pill_button(
            ui,
            &format!("Alle {total_count} anzeigen"),
            p.surface_2,
            p.text_secondary,
            Some(Stroke::new(1.0_f32, p.border)),
            p.focus_ring,
        )
        .clicked()
        {
            app.nav_tab = DesktopNavTab::Library;
        }
    });
    vspace(ui, 10.0);

    if app.is_local_paged() {
        let mut clicked_idx = None;
        ScrollArea::horizontal()
            .id_salt(("d_tr_car", app.workspace as u8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                    for idx in 0..total_count.min(20) {
                        let clicked = app
                            .with_paged_local_row(idx, false, ctx, |track, active, art| {
                                let cw = 160.0;
                                let ch = 212.0;
                                let (r, resp) =
                                    ui.allocate_exact_size(vec2(cw, ch), Sense::click());
                                resp.widget_info(|| {
                                    WidgetInfo::labeled(
                                        WidgetType::Button,
                                        true,
                                        format!("{} — {}", track.title, track.artist),
                                    )
                                });
                                if ui.is_rect_visible(r) {
                                    if resp.hovered() {
                                        ui.painter().rect_filled(
                                            r.expand(5.0),
                                            CornerRadius::same(8),
                                            p.surface_2,
                                        );
                                    }
                                    let ar = Rect::from_min_size(r.left_top(), vec2(cw, cw));
                                    paint_cover_art(ui.painter(), ar, radius, art, &track.title);
                                    paint_single_line_ellipsis(
                                        ui.painter(),
                                        pos2(r.left(), ar.bottom() + 8.0),
                                        cw,
                                        &track.title,
                                        font_semibold(13.5),
                                        if active { p.accent_text } else { p.text_primary },
                                    );
                                    paint_single_line_ellipsis(
                                        ui.painter(),
                                        pos2(r.left(), ar.bottom() + 27.0),
                                        cw,
                                        &track.artist,
                                        font_regular(12.0),
                                        p.text_secondary,
                                    );
                                    if resp.has_focus() {
                                        paint_focus_ring(ui.painter(), r, radius, p.focus_ring);
                                    }
                                }
                                resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
                            })
                            .unwrap_or(false);
                        if clicked {
                            clicked_idx = Some(idx);
                        }
                        ui.allocate_exact_size(vec2(14.0, 1.0), Sense::hover());
                    }
                });
            });
        if let Some(idx) = clicked_idx {
            app.play_paged_local_row(idx, false);
        }
        vspace(ui, 20.0);
        return;
    }

    let tracks = app.workspace_tracks_arc();
    ScrollArea::horizontal()
        .id_salt(("d_tr_car", app.workspace as u8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                for (idx, track) in tracks.iter().enumerate().take(20) {
                    let cw = 160.0;
                    let ch = 212.0;
                    let (r, resp) = ui.allocate_exact_size(vec2(cw, ch), Sense::click());
                    resp.widget_info(|| {
                        WidgetInfo::labeled(
                            WidgetType::Button,
                            true,
                            format!("{} — {}", track.title, track.artist),
                        )
                    });
                    if ui.is_rect_visible(r) {
                        if resp.hovered() {
                            ui.painter().rect_filled(
                                r.expand(5.0),
                                CornerRadius::same(8),
                                p.surface_2,
                            );
                        }
                        let ar = Rect::from_min_size(r.left_top(), vec2(cw, cw));
                        let cover = track_artwork_url(track);
                        let art = app.resolve_artwork(track.id.provider, cover, ctx);
                        paint_cover_art(ui.painter(), ar, radius, art.as_ref(), &track.title);
                        let active = app.is_track_active(track);
                        paint_single_line_ellipsis(
                            ui.painter(),
                            pos2(r.left(), ar.bottom() + 8.0),
                            cw,
                            &track.title,
                            font_semibold(13.5),
                            if active { p.accent_text } else { p.text_primary },
                        );
                        paint_single_line_ellipsis(
                            ui.painter(),
                            pos2(r.left(), ar.bottom() + 27.0),
                            cw,
                            &track.artist,
                            font_regular(12.0),
                            p.text_secondary,
                        );
                        if resp.has_focus() {
                            paint_focus_ring(ui.painter(), r, radius, p.focus_ring);
                        }
                    }
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        app.play_from_arc(Arc::clone(&tracks), idx);
                    }
                    ui.allocate_exact_size(vec2(14.0, 1.0), Sense::hover());
                }
            });
        });
    vspace(ui, 20.0);
}

fn render_desktop_radio_carousel(app: &mut NativeMusicPlayerApp, ui: &mut Ui, p: LookPalette) {
    let stations = Arc::clone(&app.stations);
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
        ui.label(
            egui::RichText::new("Live Radio")
                .font(font_bold(20.0))
                .color(p.text_primary),
        );
    });
    vspace(ui, 10.0);
    ScrollArea::horizontal().id_salt("d_radio_car").show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
            for st in stations.iter() {
                let cw = 148.0;
                let ch = 198.0;
                let (r, resp) = ui.allocate_exact_size(vec2(cw, ch), Sense::click());
                resp.widget_info(|| {
                    WidgetInfo::labeled(
                        WidgetType::Button,
                        true,
                        format!("Live Radio {}, {}", st.name, st.genre),
                    )
                });
                if ui.is_rect_visible(r) {
                    if resp.hovered() {
                        ui.painter()
                            .rect_filled(r.expand(5.0), CornerRadius::same(8), p.surface_2);
                    }
                    let ar = Rect::from_min_size(r.left_top(), vec2(cw, cw));
                    // Single-pass Radio icon (no double-painted MusicNote underneath!)
                    paint_cover_art_with_icon(ui.painter(), ar, 6, None, &st.name, Icon::Radio);
                    paint_single_line_ellipsis(
                        ui.painter(),
                        pos2(r.left(), ar.bottom() + 8.0),
                        cw,
                        &st.name,
                        font_semibold(13.5),
                        p.text_primary,
                    );
                    paint_single_line_ellipsis(
                        ui.painter(),
                        pos2(r.left(), ar.bottom() + 27.0),
                        cw,
                        &st.genre,
                        font_regular(12.0),
                        p.text_secondary,
                    );
                    if resp.has_focus() {
                        paint_focus_ring(ui.painter(), r, 6, p.focus_ring);
                    }
                }
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    app.play_radio_station(st.clone());
                }
                ui.allocate_exact_size(vec2(14.0, 1.0), Sense::hover());
            }
        });
    });
}

fn render_desktop_library_view(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    ctx: &egui::Context,
    p: LookPalette,
    w: f32,
) {
    let total_count = app.workspace_track_count();
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
        ui.label(
            egui::RichText::new(format!("Bibliothek ({total_count} Titel)"))
                .font(font_bold(22.0))
                .color(p.text_primary),
        );
        if total_count > 0 {
            ui.allocate_exact_size(vec2(14.0, 1.0), Sense::hover());
            if small_pill_button(
                ui,
                "Alle mischen",
                p.accent,
                p.on_accent,
                None,
                p.focus_ring,
            )
            .clicked()
            {
                app.play_shuffle_workspace();
            }
        }
    });
    vspace(ui, 10.0);
    render_desktop_provider_banner(app, ui, p, w);
    if total_count == 0 {
        ui.horizontal(|ui| {
            ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
            ui.label(
                egui::RichText::new("Keine Titel im aktiven Bereich geladen.")
                    .font(font_regular(13.5))
                    .color(p.text_secondary),
            );
        });
    } else if app.is_local_paged() {
        render_paged_local_tracks_table(
            app,
            ui,
            ctx,
            p,
            w,
            false,
            app.layout == LayoutMode::Classic,
            "d_library_virt",
        );
    } else {
        let tracks = app.workspace_tracks_arc();
        render_virtualized_tracks_table(
            app,
            ui,
            ctx,
            p,
            w,
            tracks,
            app.layout == LayoutMode::Classic,
            "d_library_virt",
        );
    }
}

fn render_desktop_playlist_detail(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    ctx: &egui::Context,
    p: LookPalette,
    pl_idx: usize,
) {
    let playlists = app.workspace_playlists_arc();
    let Some(pl) = playlists.get(pl_idx) else {
        app.open_playlist_index = None;
        return;
    };
    let pl_name = pl.name.clone();
    let pl_id = pl.id.opaque_id.clone();
    let prov = app.active_workspace_provider();
    let w = ui.available_width();
    let tracks = Arc::clone(&app.active_playlist_tracks);

    let cover = app.playlist_cover_url(prov, &pl_id).map(ToString::to_string);
    let dom = app
        .artwork
        .dominant_for(prov, cover.as_deref())
        .unwrap_or_else(|| crate::theme::fallback_art_colors(&pl_name).0);
    paint_vertical_gradient_2(
        ui.painter(),
        Rect::from_min_size(ui.cursor().left_top(), vec2(w, 210.0)),
        blend_color(p.surface_1, dom, 0.30),
        p.surface_1,
    );

    vspace(ui, 12.0);
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(16.0, 34.0), Sense::hover());
        if circle_icon_button(
            ui,
            34.0,
            p.surface_2,
            Icon::ChevronLeft,
            16.0,
            p.text_primary,
            "Zurück (Esc)",
            p.focus_ring,
        )
        .clicked()
        {
            app.open_playlist_index = None;
        }
    });
    vspace(ui, 8.0);
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(20.0, 132.0), Sense::hover());
        let (ar, _) = ui.allocate_exact_size(vec2(132.0, 132.0), Sense::hover());
        let art = app.resolve_artwork(prov, cover.as_deref(), ctx);
        paint_cover_art(ui.painter(), ar, 8, art.as_ref(), &pl_name);
        ui.allocate_exact_size(vec2(18.0, 1.0), Sense::hover());
        ui.vertical(|ui| {
            vspace(ui, 18.0);
            ui.label(
                egui::RichText::new(&pl_name)
                    .font(font_bold(26.0))
                    .color(p.text_primary),
            );
            vspace(ui, 4.0);
            ui.label(
                egui::RichText::new(format!("{} Titel", tracks.len()))
                    .font(font_regular(13.0))
                    .color(p.text_secondary),
            );
            vspace(ui, 10.0);
            if circle_icon_button(
                ui,
                44.0,
                p.accent,
                Icon::Play,
                20.0,
                p.on_accent,
                "Playlist abspielen",
                p.focus_ring,
            )
            .clicked()
                && !tracks.is_empty()
            {
                app.play_from_arc(Arc::clone(&tracks), 0);
            }
        });
    });
    vspace(ui, 14.0);
    render_virtualized_tracks_table(
        app,
        ui,
        ctx,
        p,
        w,
        tracks,
        app.layout == LayoutMode::Classic,
        "d_pl_detail_virt",
    );
}

/// Virtualized O(visible) track table backed directly by `Arc<Vec<Track>>` — zero cloning!
#[allow(clippy::too_many_arguments)]
fn render_virtualized_tracks_table(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    ctx: &egui::Context,
    p: LookPalette,
    w: f32,
    tracks: Arc<Vec<Track>>,
    dense: bool,
    id_salt: &str,
) {
    let row_h = if dense { 44.0 } else { 54.0 };
    let art_s = if dense { 32.0 } else { 40.0 };
    let mut clicked_idx = None;

    ScrollArea::vertical()
        .id_salt(id_salt)
        .auto_shrink([false, false])
        .show_rows(ui, row_h, tracks.len(), |ui, row_range| {
            for idx in row_range {
                let track = &tracks[idx];
                if paint_track_row(app, ui, ctx, p, w, idx, track, row_h, art_s, dense) {
                    clicked_idx = Some(idx);
                }
            }
        });

    if let Some(idx) = clicked_idx {
        app.play_from_arc(tracks, idx);
    }
}

/// Virtualized O(visible) track table over a filtered index view (`Arc<Vec<usize>>`) — zero cloning!
#[allow(clippy::too_many_arguments)]
fn render_virtualized_indexed_tracks_table(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    ctx: &egui::Context,
    p: LookPalette,
    w: f32,
    source: Arc<Vec<Track>>,
    indices: Arc<Vec<usize>>,
    dense: bool,
    id_salt: &str,
) {
    let row_h = if dense { 44.0 } else { 54.0 };
    let art_s = if dense { 32.0 } else { 40.0 };
    let mut clicked_pos = None;

    ScrollArea::vertical()
        .id_salt(id_salt)
        .auto_shrink([false, false])
        .show_rows(ui, row_h, indices.len(), |ui, row_range| {
            for pos in row_range {
                let track_idx = indices[pos];
                if let Some(track) = source.get(track_idx) {
                    if paint_track_row(app, ui, ctx, p, w, pos, track, row_h, art_s, dense) {
                        clicked_pos = Some(pos);
                    }
                }
            }
        });

    if let Some(pos) = clicked_pos {
        app.play_filtered_selection(&source, &indices, pos);
    }
}

/// Virtualized O(visible) track table backed by SQLite sliding-window `PagedLocalLibrary`
/// (<= 512 cached `Track` rows in RAM; zero 100k `Vec<Track>`, zero per-row `Track` clones!).
#[allow(clippy::too_many_arguments)]
fn render_paged_local_tracks_table(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    ctx: &egui::Context,
    p: LookPalette,
    w: f32,
    filtered: bool,
    dense: bool,
    id_salt: &str,
) {
    let total_rows = if filtered {
        app.paged_local_search_count()
    } else {
        app.local_track_count()
    };
    let row_h = if dense { 44.0 } else { 54.0 };
    let art_s = if dense { 32.0 } else { 40.0 };
    let mut clicked_idx = None;

    let mut scroll = ScrollArea::vertical()
        .id_salt(id_salt)
        .auto_shrink([false, false]);
    if let Some(target_row) = app.pending_local_scroll_row.take() {
        let clamped = target_row.min(total_rows.saturating_sub(1));
        scroll = scroll.vertical_scroll_offset(clamped as f32 * row_h);
    }

    scroll.show_rows(ui, row_h, total_rows, |ui, row_range| {
        for idx in row_range {
            let clicked = app
                .with_paged_local_row(idx, filtered, ctx, |track, active, art| {
                    paint_track_row_parts(ui, p, w, idx, track, active, art, row_h, art_s, dense)
                })
                .unwrap_or(false);
            if clicked {
                clicked_idx = Some(idx);
            }
        }
    });

    if let Some(idx) = clicked_idx {
        app.play_paged_local_row(idx, filtered);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_track_row(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    ctx: &egui::Context,
    p: LookPalette,
    w: f32,
    display_idx: usize,
    track: &Track,
    row_h: f32,
    art_s: f32,
    dense: bool,
) -> bool {
    let active = app.is_track_active(track);
    let cover = track_artwork_url(track);
    let art = app.resolve_artwork(track.id.provider, cover, ctx);
    paint_track_row_parts(
        ui,
        p,
        w,
        display_idx,
        track,
        active,
        art.as_ref(),
        row_h,
        art_s,
        dense,
    )
}

#[allow(clippy::too_many_arguments)]
fn paint_track_row_parts(
    ui: &mut Ui,
    p: LookPalette,
    w: f32,
    display_idx: usize,
    track: &Track,
    active: bool,
    art: Option<&crate::artwork::ResolvedArt>,
    row_h: f32,
    art_s: f32,
    dense: bool,
) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(w, row_h), Sense::click());
    resp.widget_info(|| {
        WidgetInfo::labeled(
            WidgetType::Button,
            true,
            format!("Titel {}: {} von {}", display_idx + 1, track.title, track.artist),
        )
    });

    if ui.is_rect_visible(r) {
        if active {
            ui.painter().rect_filled(
                r.shrink2(vec2(12.0, 1.0)),
                CornerRadius::same(6),
                blend_color(p.surface_1, p.accent, 0.14),
            );
        } else if resp.hovered() {
            ui.painter().rect_filled(
                r.shrink2(vec2(12.0, 1.0)),
                CornerRadius::same(6),
                p.surface_2,
            );
        }

        ui.painter().text(
            pos2(r.left() + 26.0, r.center().y),
            Align2::LEFT_CENTER,
            format!("{}", display_idx + 1),
            font_mono(12.0),
            if active { p.accent_text } else { p.text_muted },
        );
        let ar = Rect::from_min_size(
            pos2(r.left() + 62.0, r.center().y - art_s * 0.5),
            vec2(art_s, art_s),
        );
        paint_cover_art(ui.painter(), ar, 4, art, &track.title);

        let tx = ar.right() + 12.0;
        let tw = (r.right() - tx - 148.0).max(100.0);
        paint_single_line_ellipsis(
            ui.painter(),
            pos2(tx, r.top() + row_h * 0.16),
            tw,
            &track.title,
            font_medium(13.5),
            if active { p.accent_text } else { p.text_primary },
        );
        paint_single_line_ellipsis(
            ui.painter(),
            pos2(tx, r.top() + row_h * 0.54),
            tw,
            &track.artist,
            font_regular(12.0),
            p.text_secondary,
        );

        let dur = if track.duration_ms > 0 {
            format_duration_ms(track.duration_ms)
        } else {
            "--:--".to_string()
        };
        ui.painter().text(
            pos2(r.right() - 24.0, r.center().y),
            Align2::RIGHT_CENTER,
            dur,
            font_mono_medium(12.0),
            p.text_secondary,
        );

        if dense {
            let badge = match track.id.provider {
                ProviderId::Local => track.codec.as_deref().unwrap_or("PCM"),
                #[cfg(feature = "provider-youtube")]
                ProviderId::YouTubeMusic => "YT",
                #[cfg(any(
                    feature = "provider-spotify-gated",
                    feature = "provider-spotify-live"
                ))]
                ProviderId::Spotify => "SPOT",
                _ => "AUDIO",
            };
            ui.painter().text(
                pos2(r.right() - 88.0, r.center().y),
                Align2::RIGHT_CENTER,
                badge,
                font_mono(10.5),
                p.accent_text,
            );
        }

        if resp.has_focus() {
            paint_focus_ring(ui.painter(), r.shrink2(vec2(12.0, 1.0)), 6, p.focus_ring);
        }
    }

    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn render_desktop_search_view(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    ctx: &egui::Context,
    p: LookPalette,
    w: f32,
) {
    let remote = app.remote_search_results_arc();
    let use_paged_local = remote.is_none() && app.is_local_paged();
    let paged_hits = if use_paged_local {
        Some(app.paged_local_search_count())
    } else {
        None
    };
    let indices = if remote.is_none() && !use_paged_local {
        Some(app.filtered_workspace_indices())
    } else {
        None
    };
    let hit_count = remote
        .as_ref()
        .map(|r| r.len())
        .or(paged_hits)
        .or_else(|| indices.as_ref().map(|i| i.len()))
        .unwrap_or(0);

    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
        ui.label(
            egui::RichText::new(if app.search_query.trim().is_empty() {
                "Suche".to_string()
            } else {
                format!("Suche ({hit_count} Treffer)")
            })
            .font(font_bold(22.0))
            .color(p.text_primary),
        );
        if !app.search_query.trim().is_empty() {
            ui.allocate_exact_size(vec2(14.0, 1.0), Sense::hover());
            if small_pill_button(ui, "Suchen", p.accent, p.on_accent, None, p.focus_ring).clicked()
            {
                app.run_workspace_search();
            }
        }
    });
    vspace(ui, 12.0);

    if let Some(remote_tracks) = remote {
        render_virtualized_tracks_table(
            app,
            ui,
            ctx,
            p,
            w,
            remote_tracks,
            app.layout == LayoutMode::Classic,
            "d_search_remote_virt",
        );
    } else if use_paged_local {
        if hit_count > 0 {
            render_paged_local_tracks_table(
                app,
                ui,
                ctx,
                p,
                w,
                true,
                app.layout == LayoutMode::Classic,
                "d_search_local_virt",
            );
        } else if !app.search_query.trim().is_empty() {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                ui.label(
                    egui::RichText::new(format!("Keine Treffer für „{}“.", app.search_query.trim()))
                        .font(font_regular(14.0))
                        .color(p.text_secondary),
                );
            });
        } else {
            render_desktop_provider_banner(app, ui, p, w);
        }
    } else if let Some(idx_arc) = indices {
        if !idx_arc.is_empty() {
            let source = app.workspace_tracks_arc();
            render_virtualized_indexed_tracks_table(
                app,
                ui,
                ctx,
                p,
                w,
                source,
                idx_arc,
                app.layout == LayoutMode::Classic,
                "d_search_local_virt",
            );
        } else if !app.search_query.trim().is_empty() {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                ui.label(
                    egui::RichText::new(format!("Keine Treffer für „{}“.", app.search_query.trim()))
                        .font(font_regular(14.0))
                        .color(p.text_secondary),
                );
            });
        } else {
            render_desktop_provider_banner(app, ui, p, w);
        }
    }
}

// ============================================================================
// 6. QUEUE DRAWER (`Q`) — Virtualized Up Next Panel
// ============================================================================

fn render_queue_drawer(app: &mut NativeMusicPlayerApp, ctx: &egui::Context, p: LookPalette) {
    let drawer_w = 316.0_f32.min((ctx.screen_rect().width() * 0.62).max(220.0));
    egui::SidePanel::right("desktop_queue_drawer")
        .exact_width(drawer_w)
        .resizable(false)
        .frame(egui::Frame::NONE.fill(p.surface_1).stroke(Stroke::new(1.0_f32, p.border)))
        .show(ctx, |ui| {
            let w = ui.available_width();
            vspace(ui, 14.0);
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(14.0, 1.0), Sense::hover());
                ui.label(
                    egui::RichText::new(format!("Warteschlange ({})", app.queue.len()))
                        .font(font_bold(16.0))
                        .color(p.text_primary),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.allocate_exact_size(vec2(10.0, 1.0), Sense::hover());
                    if circle_icon_button(
                        ui,
                        28.0,
                        p.surface_2,
                        Icon::Close,
                        12.0,
                        p.text_secondary,
                        "Warteschlange schliessen (Esc)",
                        p.focus_ring,
                    )
                    .clicked()
                    {
                        app.queue_drawer_open = false;
                    }
                    if !app.queue.is_empty() {
                        ui.allocate_exact_size(vec2(6.0, 1.0), Sense::hover());
                        if small_pill_button(
                            ui,
                            "Leeren",
                            p.surface_2,
                            p.text_secondary,
                            Some(Stroke::new(1.0_f32, p.border)),
                            p.focus_ring,
                        )
                        .clicked()
                        {
                            app.clear_queue();
                        }
                    }
                });
            });
            vspace(ui, 10.0);

            if app.queue.is_empty() {
                ui.horizontal(|ui| {
                    ui.allocate_exact_size(vec2(14.0, 1.0), Sense::hover());
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(
                                "Warteschlange ist leer. Klicke einen Titel an, um die Wiedergabe zu starten.",
                            )
                            .font(font_regular(13.0))
                            .color(p.text_secondary),
                        )
                        .wrap(),
                    );
                });
                return;
            }

            let queue = Arc::clone(&app.queue);
            let cur_idx = app.queue_index;
            let mut jump_to = None;

            ScrollArea::vertical()
                .id_salt("queue_drawer_virt")
                .auto_shrink([false, false])
                .show_rows(ui, 48.0, queue.len(), |ui, range| {
                    for idx in range {
                        let t = &queue[idx];
                        let is_cur = idx == cur_idx;
                        let (r, resp) = ui.allocate_exact_size(vec2(w, 48.0), Sense::click());
                        resp.widget_info(|| {
                            WidgetInfo::labeled(
                                WidgetType::Button,
                                true,
                                format!("Warteschlange {}: {} — {}", idx + 1, t.title, t.artist),
                            )
                        });
                        if ui.is_rect_visible(r) {
                            if is_cur {
                                ui.painter().rect_filled(
                                    r.shrink2(vec2(8.0, 2.0)),
                                    CornerRadius::same(6),
                                    blend_color(p.surface_2, p.accent, 0.20),
                                );
                            } else if resp.hovered() {
                                ui.painter().rect_filled(
                                    r.shrink2(vec2(8.0, 2.0)),
                                    CornerRadius::same(6),
                                    p.surface_2,
                                );
                            }
                            ui.painter().text(
                                pos2(r.left() + 18.0, r.center().y),
                                Align2::LEFT_CENTER,
                                format!("{}", idx + 1),
                                font_mono(11.0),
                                if is_cur { p.accent_text } else { p.text_muted },
                            );
                            paint_single_line_ellipsis(
                                ui.painter(),
                                pos2(r.left() + 48.0, r.top() + 8.0),
                                w - 64.0,
                                &t.title,
                                if is_cur { font_semibold(13.0) } else { font_medium(13.0) },
                                if is_cur { p.accent_text } else { p.text_primary },
                            );
                            paint_single_line_ellipsis(
                                ui.painter(),
                                pos2(r.left() + 48.0, r.top() + 26.0),
                                w - 64.0,
                                &t.artist,
                                font_regular(11.5),
                                p.text_secondary,
                            );
                            if resp.has_focus() {
                                paint_focus_ring(ui.painter(), r.shrink2(vec2(8.0, 2.0)), 6, p.focus_ring);
                            }
                        }
                        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            jump_to = Some(idx);
                        }
                    }
                });

            if let Some(idx) = jump_to {
                app.play_queue_index(idx);
            }
        });
}

// ============================================================================
// 7. BOTTOM PLAYER BAR + COMPLETE NOW PLAYING VIEW
// ============================================================================

fn render_desktop_bottom_bar(
    app: &mut NativeMusicPlayerApp,
    ctx: &egui::Context,
    p: LookPalette,
    height: f32,
) {
    egui::TopBottomPanel::bottom("desktop_player_bar")
        .exact_height(height)
        .frame(egui::Frame::NONE.fill(p.bar_bg).stroke(Stroke::new(1.0_f32, p.divider)))
        .show(ctx, |ui| {
            let rect = ui.max_rect();
            let (playing, pos_ms, dur_ms) = app.playback_progress();
            let frac = if dur_ms > 0 {
                (pos_ms as f32 / dur_ms as f32).clamp(0.0, 1.0)
            } else if playing {
                1.0
            } else {
                0.0
            };

            // Top seekable thin progress line for Discovery & Classic
            if matches!(app.layout, LayoutMode::Discovery | LayoutMode::Classic) {
                let bar_rect =
                    Rect::from_min_max(rect.left_top(), pos2(rect.right(), rect.top() + 4.0));
                ui.painter().rect_filled(bar_rect, CornerRadius::ZERO, p.surface_3);
                ui.painter().rect_filled(
                    Rect::from_min_max(
                        bar_rect.left_top(),
                        pos2(bar_rect.left() + bar_rect.width() * frac, bar_rect.bottom()),
                    ),
                    CornerRadius::ZERO,
                    p.accent,
                );
                let sr = ui.interact(
                    bar_rect.expand2(vec2(0.0, 6.0)),
                    Id::new("d_top_scrub"),
                    Sense::click_and_drag(),
                );
                if (sr.clicked() || sr.dragged()) && dur_ms > 0 {
                    if let Some(pos) = sr.interact_pointer_pos() {
                        let f = ((pos.x - bar_rect.left()) / bar_rect.width()).clamp(0.0, 1.0);
                        app.seek_to_ms((f * dur_ms as f32) as u64);
                    }
                }
            }

            let cy = rect.center().y;
            let title = app
                .active_title
                .clone()
                .unwrap_or_else(|| "Bereit zur Wiedergabe".to_string());
            let sub = app
                .active_subtitle
                .clone()
                .unwrap_or_else(|| "Wähle einen Titel oder Live-Radio".to_string());
            let cover = app.active_artwork_uri.clone();

            let compact_bar = rect.width() < 640.0;
            let ar = Rect::from_min_size(
                pos2(rect.left() + 12.0, cy - if compact_bar { 18.0 } else { 24.0 }),
                vec2(if compact_bar { 36.0 } else { 48.0 }, if compact_bar { 36.0 } else { 48.0 }),
            );
            let art = app.resolve_artwork(app.active_provider, cover.as_deref(), ctx);
            paint_cover_art_with_icon(
                ui.painter(),
                ar,
                6,
                art.as_ref(),
                &title,
                if app.active_provider == ProviderId::Radio {
                    Icon::Radio
                } else {
                    Icon::MusicNote
                },
            );
            let ltw = if compact_bar {
                (rect.width() * 0.18).clamp(72.0, 120.0)
            } else {
                (rect.width() * 0.22).clamp(110.0, 250.0)
            };
            paint_single_line_ellipsis(
                ui.painter(),
                pos2(ar.right() + 12.0, cy - 16.0),
                ltw,
                &title,
                font_semibold(13.5),
                p.text_primary,
            );
            paint_single_line_ellipsis(
                ui.painter(),
                pos2(ar.right() + 12.0, cy + 4.0),
                ltw,
                &sub,
                font_regular(12.0),
                p.text_secondary,
            );
            let exp_r = Rect::from_min_max(ar.left_top(), pos2(ar.right() + 12.0 + ltw, ar.bottom()));
            let exp_resp = ui.interact(exp_r, Id::new("d_bar_exp"), Sense::click());
            exp_resp.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, true, "Aktuelle Wiedergabe öffnen")
            });
            if exp_resp.has_focus() {
                paint_focus_ring(ui.painter(), exp_r, 6, p.focus_ring);
            }
            if exp_resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Vollbild-Ansicht öffnen")
                .clicked()
                && app.active_title.is_some()
            {
                app.now_playing_open = true;
            }

            // Center Transport Controls: Shuffle, Prev, Play/Pause, Next, Repeat
            let cx = rect.center().x;
            let by = if app.layout == LayoutMode::Library && !compact_bar {
                cy - 12.0
            } else {
                cy
            };

            let shuf_r = Rect::from_center_size(pos2(cx - 88.0, by), vec2(30.0, 30.0));
            let shuf_resp = ui.interact(shuf_r, Id::new("d_shuf"), Sense::click());
            shuf_resp.widget_info(|| {
                WidgetInfo::selected(WidgetType::Button, true, app.shuffle, "Zufallswiedergabe (S)")
            });
            paint_icon(
                ui.painter(),
                shuf_r.center(),
                15.0,
                Icon::Shuffle,
                if app.shuffle { p.accent_text } else { p.text_secondary },
            );
            if shuf_resp.has_focus() {
                paint_focus_ring(ui.painter(), shuf_r, 15, p.focus_ring);
            }
            if shuf_resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Zufallswiedergabe (S)")
                .clicked()
            {
                app.toggle_shuffle();
            }

            let prev_r = Rect::from_center_size(pos2(cx - 46.0, by), vec2(34.0, 34.0));
            let prev_resp = ui.interact(prev_r, Id::new("d_prev"), Sense::click());
            prev_resp.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, true, "Vorheriger Titel (Ctrl+Links)")
            });
            paint_icon(ui.painter(), prev_r.center(), 17.0, Icon::Prev, p.text_primary);
            if prev_resp.has_focus() {
                paint_focus_ring(ui.painter(), prev_r, 17, p.focus_ring);
            }
            if prev_resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Vorheriger Titel (Ctrl+Links)")
                .clicked()
            {
                app.prev_track();
            }

            let play_r = Rect::from_center_size(pos2(cx, by), vec2(38.0, 38.0));
            let play_resp = ui.interact(play_r, Id::new("d_play"), Sense::click());
            play_resp.widget_info(|| {
                WidgetInfo::labeled(
                    WidgetType::Button,
                    true,
                    if playing { "Pause (Leertaste)" } else { "Abspielen (Leertaste)" },
                )
            });
            ui.painter().circle_filled(
                play_r.center(),
                19.0,
                if play_resp.hovered() {
                    blend_color(p.accent, Color32::WHITE, 0.12)
                } else {
                    p.accent
                },
            );
            paint_icon(
                ui.painter(),
                play_r.center(),
                16.0,
                if playing { Icon::Pause } else { Icon::Play },
                p.on_accent,
            );
            if play_resp.has_focus() {
                paint_focus_ring(ui.painter(), play_r, 19, p.focus_ring);
            }
            if play_resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Abspielen / Pause (Leertaste)")
                .clicked()
            {
                app.toggle_play_pause();
            }

            let next_r = Rect::from_center_size(pos2(cx + 46.0, by), vec2(34.0, 34.0));
            let next_resp = ui.interact(next_r, Id::new("d_next"), Sense::click());
            next_resp.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, true, "Nächster Titel (Ctrl+Rechts)")
            });
            paint_icon(ui.painter(), next_r.center(), 17.0, Icon::Next, p.text_primary);
            if next_resp.has_focus() {
                paint_focus_ring(ui.painter(), next_r, 17, p.focus_ring);
            }
            if next_resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Nächster Titel (Ctrl+Rechts)")
                .clicked()
            {
                app.next_track();
            }

            let rep_r = Rect::from_center_size(pos2(cx + 88.0, by), vec2(30.0, 30.0));
            let rep_resp = ui.interact(rep_r, Id::new("d_rep"), Sense::click());
            rep_resp.widget_info(|| {
                WidgetInfo::labeled(
                    WidgetType::Button,
                    true,
                    format!("Wiederholen ({:?}) (R)", app.repeat_mode),
                )
            });
            paint_icon(
                ui.painter(),
                rep_r.center(),
                15.0,
                Icon::Repeat,
                if app.repeat_mode != RepeatMode::Off {
                    p.accent_text
                } else {
                    p.text_secondary
                },
            );
            if app.repeat_mode == RepeatMode::One {
                ui.painter().text(
                    pos2(rep_r.right() - 4.0, rep_r.top() + 5.0),
                    Align2::CENTER_CENTER,
                    "1",
                    font_bold(9.5),
                    p.accent_text,
                );
            }
            if rep_resp.has_focus() {
                paint_focus_ring(ui.painter(), rep_r, 15, p.focus_ring);
            }
            if rep_resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Wiederholen (R)")
                .clicked()
            {
                app.cycle_repeat();
            }

            // Library layout centered scrubber + timestamps (hidden on ultra-compact bar to avoid clipping)
            if app.layout == LayoutMode::Library && !compact_bar {
                let sw = (rect.width() * 0.34).clamp(160.0, 420.0);
                let sy = cy + 20.0;
                let s_rect = Rect::from_center_size(pos2(cx, sy), vec2(sw, 4.0));
                ui.painter()
                    .rect_filled(s_rect, CornerRadius::same(2), p.surface_3);
                ui.painter().rect_filled(
                    Rect::from_min_max(
                        s_rect.left_top(),
                        pos2(s_rect.left() + sw * frac, s_rect.bottom()),
                    ),
                    CornerRadius::same(2),
                    p.accent,
                );
                ui.painter().text(
                    pos2(s_rect.left() - 8.0, sy),
                    Align2::RIGHT_CENTER,
                    format_duration_ms(pos_ms),
                    font_mono(10.5),
                    p.text_secondary,
                );
                ui.painter().text(
                    pos2(s_rect.right() + 8.0, sy),
                    Align2::LEFT_CENTER,
                    if dur_ms > 0 {
                        format_duration_ms(dur_ms)
                    } else {
                        "LIVE".to_string()
                    },
                    font_mono(10.5),
                    p.text_secondary,
                );
                let resp = ui.interact(
                    s_rect.expand2(vec2(0.0, 8.0)),
                    Id::new("d_scrub"),
                    Sense::click_and_drag(),
                );
                resp.widget_info(|| {
                    WidgetInfo::slider(true, frac as f64, "Wiedergabeposition")
                });
                if (resp.clicked() || resp.dragged()) && dur_ms > 0 {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        let f = ((pos.x - s_rect.left()) / sw).clamp(0.0, 1.0);
                        app.seek_to_ms((f * dur_ms as f32) as u64);
                    }
                }
            }

            // Right Controls: Local-only EQ + Mute + Volume slider (responsive at 512 dp)
            let vol_w = if compact_bar { 56.0 } else { 98.0 };
            let vol_left = rect.right() - vol_w - 16.0;
            let mute_cx = vol_left - 22.0;
            if app.is_local_dsp_allowed() && !compact_bar {
                let eq_r = Rect::from_center_size(pos2(mute_cx - 38.0, cy), vec2(32.0, 32.0));
                let eq_resp = ui.interact(eq_r, Id::new("d_eq_btn"), Sense::click());
                eq_resp.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Button, true, "10-Band Equalizer öffnen")
                });
                paint_icon(
                    ui.painter(),
                    eq_r.center(),
                    16.0,
                    Icon::Equalizer,
                    if app.eq_enabled {
                        p.accent_text
                    } else {
                        p.text_secondary
                    },
                );
                if eq_resp.has_focus() {
                    paint_focus_ring(ui.painter(), eq_r, 16, p.focus_ring);
                }
                if eq_resp
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text("10-Band Equalizer (nur Lokal/Radio)")
                    .clicked()
                {
                    app.eq_modal_open = true;
                }
            }

            let mute_r = Rect::from_center_size(pos2(mute_cx, cy), vec2(30.0, 30.0));
            let mute_resp = ui.interact(mute_r, Id::new("d_mute_btn"), Sense::click());
            mute_resp.widget_info(|| {
                WidgetInfo::selected(WidgetType::Button, true, app.muted, "Stummschalten (M)")
            });
            paint_icon(
                ui.painter(),
                mute_r.center(),
                16.0,
                if app.muted || app.volume <= 0.001 {
                    Icon::VolumeMute
                } else {
                    Icon::VolumeHigh
                },
                if app.muted { p.danger } else { p.text_secondary },
            );
            if mute_resp.has_focus() {
                paint_focus_ring(ui.painter(), mute_r, 15, p.focus_ring);
            }
            if mute_resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Stummschalten (M)")
                .clicked()
            {
                app.toggle_mute();
            }

            let eff_vol = if app.muted { 0.0 } else { app.volume };
            let vol_r = Rect::from_min_size(pos2(vol_left, cy - 2.0), vec2(vol_w, 4.0));
            ui.painter()
                .rect_filled(vol_r, CornerRadius::same(2), p.surface_3);
            ui.painter().rect_filled(
                Rect::from_min_max(
                    vol_r.left_top(),
                    pos2(vol_r.left() + vol_r.width() * eff_vol, vol_r.bottom()),
                ),
                CornerRadius::same(2),
                p.accent,
            );
            let vr = ui.interact(
                vol_r.expand2(vec2(0.0, 10.0)),
                Id::new("d_vol"),
                Sense::click_and_drag(),
            );
            vr.widget_info(|| WidgetInfo::slider(true, eff_vol as f64, "Lautstärke"));
            if vr.clicked() || vr.dragged() {
                if let Some(pos) = vr.interact_pointer_pos() {
                    app.set_volume(((pos.x - vol_r.left()) / vol_r.width()).clamp(0.0, 1.0));
                }
            }
        });
}

fn render_desktop_now_playing(
    app: &mut NativeMusicPlayerApp,
    ctx: &egui::Context,
    p: LookPalette,
    screen: Rect,
) {
    let title = app
        .active_title
        .clone()
        .unwrap_or_else(|| "Nichts aktiv".to_string());
    let sub = app.active_subtitle.clone().unwrap_or_default();
    let cover = app.active_artwork_uri.clone();
    let ext = app.active_external_url.clone();
    let (playing, pos_ms, dur_ms) = app.playback_progress();
    let dom = app.ambient_dominant_color();

    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(p.bg))
        .show(ctx, |ui| {
            let full = ui.max_rect();
            paint_vertical_gradient_3(
                ui.painter(),
                full,
                blend_color(p.bg, dom, 0.34),
                blend_color(p.bg, dom, 0.14),
                0.55,
                p.bg,
            );

            // Top bar: Close (Esc) + Queue (Q)
            let close_r = Rect::from_center_size(pos2(full.left() + 34.0, full.top() + 30.0), vec2(38.0, 38.0));
            let close_resp = ui.interact(close_r, Id::new("d_np_close"), Sense::click());
            close_resp.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, true, "Vollbild schliessen (Esc)")
            });
            if close_resp.hovered() {
                ui.painter().circle_filled(close_r.center(), 19.0, p.surface_2);
            }
            paint_icon(ui.painter(), close_r.center(), 20.0, Icon::ChevronDown, p.text_primary);
            if close_resp.has_focus() {
                paint_focus_ring(ui.painter(), close_r, 19, p.focus_ring);
            }
            if close_resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Schliessen (Esc)")
                .clicked()
            {
                app.now_playing_open = false;
            }

            let q_r = Rect::from_center_size(pos2(full.right() - 36.0, full.top() + 30.0), vec2(36.0, 36.0));
            let q_resp = ui.interact(q_r, Id::new("d_np_queue"), Sense::click());
            q_resp.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::Button,
                    true,
                    app.queue_drawer_open,
                    "Warteschlange umschalten (Q)",
                )
            });
            if app.queue_drawer_open || q_resp.hovered() {
                ui.painter().circle_filled(q_r.center(), 18.0, p.surface_2);
            }
            paint_icon(
                ui.painter(),
                q_r.center(),
                18.0,
                Icon::Queue,
                if app.queue_drawer_open { p.accent_text } else { p.text_primary },
            );
            if q_resp.has_focus() {
                paint_focus_ring(ui.painter(), q_r, 18, p.focus_ring);
            }
            if q_resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Warteschlange (Q)")
                .clicked()
            {
                app.queue_drawer_open = !app.queue_drawer_open;
            }

            let bw = 460.0_f32.min(full.width() - 64.0);
            let art_s = 250.0_f32.min(screen.height() * 0.34);
            let cr = Rect::from_center_size(full.center(), vec2(bw, (art_s + 330.0).min(full.height() - 64.0)));

            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(cr), |ui| {
                ScrollArea::vertical().show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        let (ar, _) = ui.allocate_exact_size(vec2(art_s, art_s), Sense::hover());
                        let art = app.resolve_artwork(app.active_provider, cover.as_deref(), ctx);
                        paint_cover_art_with_icon(
                            ui.painter(),
                            ar,
                            12,
                            art.as_ref(),
                            &title,
                            if app.active_provider == ProviderId::Radio {
                                Icon::Radio
                            } else {
                                Icon::MusicNote
                            },
                        );

                        vspace(ui, 16.0);
                        ui.label(
                            egui::RichText::new(&title)
                                .font(font_bold(22.0))
                                .color(p.text_primary),
                        );
                        vspace(ui, 4.0);
                        ui.label(
                            egui::RichText::new(&sub)
                                .font(font_regular(14.5))
                                .color(p.text_secondary),
                        );

                        if let Some(u) = ext {
                            vspace(ui, 8.0);
                            let lbl = match app.active_domain {
                                #[cfg(any(
                                    feature = "provider-spotify-gated",
                                    feature = "provider-spotify-live"
                                ))]
                                PlaybackDomain::Spotify => "In Spotify öffnen",
                                #[cfg(feature = "provider-youtube")]
                                PlaybackDomain::YouTube => "Auf YouTube öffnen",
                                PlaybackDomain::Local => "Quelle öffnen",
                            };
                            if small_pill_button(
                                ui,
                                lbl,
                                p.surface_2,
                                p.text_primary,
                                Some(Stroke::new(1.0_f32, p.border)),
                                p.focus_ring,
                            )
                            .clicked()
                            {
                                app.open_external_url(&u);
                            }
                        }

                        // Seekable scrubber + timestamps
                        vspace(ui, 14.0);
                        let frac = if dur_ms > 0 {
                            (pos_ms as f32 / dur_ms as f32).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        if let Some(nf) = interactive_scrubber(
                            ui,
                            bw - 8.0,
                            frac,
                            p.accent,
                            p.surface_3,
                            p.focus_ring,
                            "Wiedergabeposition",
                        ) {
                            if dur_ms > 0 {
                                app.seek_to_ms((nf * dur_ms as f32) as u64);
                            }
                        }
                        let (ts_r, _) = ui.allocate_exact_size(vec2(bw - 8.0, 18.0), Sense::hover());
                        ui.painter().text(
                            ts_r.left_center(),
                            Align2::LEFT_CENTER,
                            format_duration_ms(pos_ms),
                            font_mono(11.5),
                            p.text_secondary,
                        );
                        ui.painter().text(
                            ts_r.right_center(),
                            Align2::RIGHT_CENTER,
                            if dur_ms > 0 {
                                format_duration_ms(dur_ms)
                            } else {
                                "LIVE".to_string()
                            },
                            font_mono(11.5),
                            p.text_secondary,
                        );

                        // Transport controls: Shuffle, Prev, Play/Pause, Next, Repeat
                        vspace(ui, 10.0);
                        ui.horizontal(|ui| {
                            let row_w = 320.0;
                            ui.allocate_exact_size(
                                vec2(((bw - row_w) * 0.5).max(0.0), 60.0),
                                Sense::hover(),
                            );
                            if circle_icon_button(
                                ui,
                                40.0,
                                Color32::TRANSPARENT,
                                Icon::Shuffle,
                                18.0,
                                if app.shuffle { p.accent_text } else { p.text_secondary },
                                "Zufallswiedergabe (S)",
                                p.focus_ring,
                            )
                            .clicked()
                            {
                                app.toggle_shuffle();
                            }
                            ui.allocate_exact_size(vec2(12.0, 1.0), Sense::hover());
                            if circle_icon_button(
                                ui,
                                44.0,
                                Color32::TRANSPARENT,
                                Icon::Prev,
                                22.0,
                                p.text_primary,
                                "Vorheriger Titel (Ctrl+Links)",
                                p.focus_ring,
                            )
                            .clicked()
                            {
                                app.prev_track();
                            }
                            ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
                            if circle_icon_button(
                                ui,
                                58.0,
                                p.accent,
                                if playing { Icon::Pause } else { Icon::Play },
                                24.0,
                                p.on_accent,
                                "Abspielen / Pause (Leertaste)",
                                p.focus_ring,
                            )
                            .clicked()
                            {
                                app.toggle_play_pause();
                            }
                            ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
                            if circle_icon_button(
                                ui,
                                44.0,
                                Color32::TRANSPARENT,
                                Icon::Next,
                                22.0,
                                p.text_primary,
                                "Nächster Titel (Ctrl+Rechts)",
                                p.focus_ring,
                            )
                            .clicked()
                            {
                                app.next_track();
                            }
                            ui.allocate_exact_size(vec2(12.0, 1.0), Sense::hover());
                            if circle_icon_button(
                                ui,
                                40.0,
                                Color32::TRANSPARENT,
                                Icon::Repeat,
                                18.0,
                                if app.repeat_mode != RepeatMode::Off {
                                    p.accent_text
                                } else {
                                    p.text_secondary
                                },
                                "Wiederholen (R)",
                                p.focus_ring,
                            )
                            .clicked()
                            {
                                app.cycle_repeat();
                            }
                        });

                        // Volume + Mute bar
                        vspace(ui, 12.0);
                        ui.horizontal(|ui| {
                            let vw = (bw * 0.62).clamp(160.0, 260.0);
                            ui.allocate_exact_size(
                                vec2(((bw - vw - 44.0) * 0.5).max(0.0), 30.0),
                                Sense::hover(),
                            );
                            if circle_icon_button(
                                ui,
                                32.0,
                                Color32::TRANSPARENT,
                                if app.muted || app.volume <= 0.001 {
                                    Icon::VolumeMute
                                } else {
                                    Icon::VolumeHigh
                                },
                                16.0,
                                if app.muted { p.danger } else { p.text_secondary },
                                "Stummschalten (M)",
                                p.focus_ring,
                            )
                            .clicked()
                            {
                                app.toggle_mute();
                            }
                            ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                            let eff_v = if app.muted { 0.0 } else { app.volume };
                            if let Some(nv) = interactive_scrubber(
                                ui,
                                vw,
                                eff_v,
                                p.accent,
                                p.surface_3,
                                p.focus_ring,
                                "Lautstärke",
                            ) {
                                app.set_volume(nv);
                            }
                        });

                        // Local-only EQ quick presets (`Flat` / `Bass` / `Studio`) + 10-Band EQ button
                        if app.is_local_dsp_allowed() {
                            vspace(ui, 14.0);
                            ui.horizontal(|ui| {
                                ui.allocate_exact_size(vec2(14.0, 1.0), Sense::hover());
                                if small_pill_button(
                                    ui,
                                    "Flat",
                                    if !app.eq_enabled { p.accent } else { p.surface_2 },
                                    if !app.eq_enabled { p.on_accent } else { p.text_primary },
                                    None,
                                    p.focus_ring,
                                )
                                .clicked()
                                {
                                    app.apply_eq_preset(EQ_PRESET_FLAT);
                                }
                                ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                                if small_pill_button(
                                    ui,
                                    "Bass",
                                    if app.eq_enabled && app.eq_gains_db == EQ_PRESET_BASS {
                                        p.accent
                                    } else {
                                        p.surface_2
                                    },
                                    if app.eq_enabled && app.eq_gains_db == EQ_PRESET_BASS {
                                        p.on_accent
                                    } else {
                                        p.text_primary
                                    },
                                    None,
                                    p.focus_ring,
                                )
                                .clicked()
                                {
                                    app.apply_eq_preset(EQ_PRESET_BASS);
                                }
                                ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                                if small_pill_button(
                                    ui,
                                    "Studio",
                                    if app.eq_enabled && app.eq_gains_db == EQ_PRESET_STUDIO {
                                        p.accent
                                    } else {
                                        p.surface_2
                                    },
                                    if app.eq_enabled && app.eq_gains_db == EQ_PRESET_STUDIO {
                                        p.on_accent
                                    } else {
                                        p.text_primary
                                    },
                                    None,
                                    p.focus_ring,
                                )
                                .clicked()
                                {
                                    app.apply_eq_preset(EQ_PRESET_STUDIO);
                                }
                                ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                                if small_pill_button(
                                    ui,
                                    "10-Band EQ",
                                    p.surface_1,
                                    p.text_secondary,
                                    Some(Stroke::new(1.0_f32, p.border)),
                                    p.focus_ring,
                                )
                                .clicked()
                                {
                                    app.eq_modal_open = true;
                                }
                            });
                        }
                    });
                });
            });
        });
}

// ============================================================================
// 8. MODALS (Rendered on `Order::Foreground`, NEVER `Order::Tooltip`!)
// ============================================================================

/// Renders a modal scrim + centered card inside a single `Order::Foreground` Area
/// so tooltips and toasts (`Order::Tooltip`) never collide with modals.
#[allow(clippy::too_many_arguments)]
fn show_foreground_modal<R>(
    ctx: &egui::Context,
    p: LookPalette,
    screen: Rect,
    id: &str,
    max_w: f32,
    max_h: f32,
    title: &str,
    on_close: &mut bool,
    body: impl FnOnce(&mut Ui, f32) -> R,
) {
    let mw = max_w.min((screen.width() - 20.0).max(260.0));
    let mh = max_h.min((screen.height() - 20.0).max(200.0));
    let card_rect = Rect::from_center_size(screen.center(), vec2(mw, mh));

    egui::Area::new(Id::new(id))
        .order(Order::Foreground)
        .fixed_pos(screen.left_top())
        .show(ctx, |ui| {
            let (full, scrim_resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(
                full,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(0, 0, 0, if p.is_light { 110 } else { 175 }),
            );
            if scrim_resp.clicked() {
                if let Some(pos) = scrim_resp.interact_pointer_pos() {
                    if !card_rect.contains(pos) {
                        *on_close = false;
                    }
                }
            }

            ui.painter().rect(
                card_rect,
                CornerRadius::same(14),
                p.sheet_bg,
                Stroke::new(1.0_f32, p.border),
                StrokeKind::Inside,
            );

            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(card_rect.shrink(2.0)), |ui| {
                let w = ui.available_width();
                vspace(ui, 16.0);
                ui.horizontal(|ui| {
                    ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                    ui.label(
                        egui::RichText::new(title)
                            .font(font_bold(19.0))
                            .color(p.text_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
                        if circle_icon_button(
                            ui,
                            30.0,
                            p.surface_2,
                            Icon::Close,
                            13.0,
                            p.text_secondary,
                            "Modal schliessen (Esc)",
                            p.focus_ring,
                        )
                        .clicked()
                        {
                            *on_close = false;
                        }
                    });
                });
                vspace(ui, 12.0);
                ScrollArea::vertical()
                    .id_salt((id, "scroll"))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        body(ui, w);
                        vspace(ui, 16.0);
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

fn render_profile_modal(
    app: &mut NativeMusicPlayerApp,
    ctx: &egui::Context,
    p: LookPalette,
    screen: Rect,
) {
    let mut open = app.profile_modal_open;
    let mut open_settings = false;
    let mut open_privacy = false;

    show_foreground_modal(
        ctx,
        p,
        screen,
        "d_prof_modal",
        500.0,
        520.0,
        "Layout & Konten",
        &mut open,
        |ui, w| {
            // Neutral Concept A Layout Cards (Library / Discovery / Classic — Ctrl+1/2/3 & Alt+1/2/3)
            let gap = 12.0;
            let cw = (w - 40.0 - gap * 2.0) / 3.0;
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(20.0, 92.0), Sense::hover());
                let modes = [
                    (LayoutMode::Library, "Library", "Ctrl+1"),
                    (LayoutMode::Discovery, "Discovery", "Ctrl+2"),
                    (LayoutMode::Classic, "Classic", "Ctrl+3"),
                ];
                for (i, (mode, lbl, shortcut)) in modes.iter().enumerate() {
                    let sel = app.layout == *mode;
                    let acc = accent_for_layout(*mode);
                    let (r, resp) = ui.allocate_exact_size(vec2(cw, 90.0), Sense::click());
                    resp.widget_info(|| {
                        WidgetInfo::selected(WidgetType::SelectableLabel, true, sel, *lbl)
                    });
                    let stroke = if sel {
                        Stroke::new(2.0_f32, acc)
                    } else {
                        Stroke::new(1.0_f32, p.border)
                    };
                    ui.painter().rect(
                        r,
                        CornerRadius::same(10),
                        if resp.hovered() { p.surface_3 } else { p.surface_2 },
                        stroke,
                        StrokeKind::Inside,
                    );
                    ui.painter()
                        .circle_filled(pos2(r.center().x, r.top() + 24.0), 7.0, acc);
                    ui.painter().text(
                        pos2(r.center().x, r.center().y + 4.0),
                        Align2::CENTER_CENTER,
                        *lbl,
                        if sel { font_bold(14.0) } else { font_medium(13.5) },
                        p.text_primary,
                    );
                    ui.painter().text(
                        pos2(r.center().x, r.bottom() - 16.0),
                        Align2::CENTER_CENTER,
                        *shortcut,
                        font_mono(10.5),
                        p.text_muted,
                    );
                    if resp.has_focus() {
                        paint_focus_ring(ui.painter(), r, 10, p.focus_ring);
                    }
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        app.switch_layout(*mode);
                    }
                    if i < 2 {
                        ui.allocate_exact_size(vec2(gap, 1.0), Sense::hover());
                    }
                }
            });

            vspace(ui, 18.0);

            #[cfg(feature = "provider-youtube")]
            {
                let yt_sub = if app.is_youtube_connected() {
                    format!("Verbunden · {} Playlists", app.yt_playlists.len())
                } else {
                    "Offizielle YouTube Data API v3 + IFrame".to_string()
                };
                match render_d_acct_row(
                    ui,
                    w,
                    p,
                    "YouTube Music",
                    &yt_sub,
                    accent_for_layout(LayoutMode::Discovery),
                    app.is_youtube_connected(),
                ) {
                    Some(DesktopAcctAction::Connect) => app.start_youtube_one_click_login(),
                    Some(DesktopAcctAction::Sync) => app.sync_youtube_library(),
                    Some(DesktopAcctAction::Disconnect) => app.disconnect_youtube(),
                    None => {}
                }
            }

            #[cfg(any(
                feature = "provider-spotify-gated",
                feature = "provider-spotify-live"
            ))]
            {
                let sp_sub = if app.is_spotify_connected() {
                    format!("Verbunden · {} Playlists", app.spotify_playlists.len())
                } else {
                    #[cfg(feature = "provider-spotify-live")]
                    {
                        "Offizielles Spotify OAuth 2.0 PKCE".to_string()
                    }
                    #[cfg(not(feature = "provider-spotify-live"))]
                    {
                        "Approval Pending (Policy III.5) · Browser-Handoff".to_string()
                    }
                };
                match render_d_acct_row(
                    ui,
                    w,
                    p,
                    "Spotify",
                    &sp_sub,
                    accent_for_layout(LayoutMode::Library),
                    app.is_spotify_connected(),
                ) {
                    Some(DesktopAcctAction::Connect) => app.start_spotify_one_click_login(),
                    Some(DesktopAcctAction::Sync) => {
                        #[cfg(feature = "provider-spotify-live")]
                        app.sync_spotify_library();
                    }
                    Some(DesktopAcctAction::Disconnect) => app.disconnect_spotify(),
                    None => {}
                }
            }

            let loc_count = app.local_track_count();
            let loc_sub = format!("{loc_count} Titel auf diesem PC");
            if let Some(DesktopAcctAction::Connect | DesktopAcctAction::Sync) = render_d_acct_row(
                ui,
                w,
                p,
                "Lokale Musik",
                &loc_sub,
                accent_for_layout(LayoutMode::Classic),
                loc_count > 0,
            ) {
                app.scan_local_music();
            }

            vspace(ui, 14.0);
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                if small_pill_button(
                    ui,
                    "Einstellungen (Ctrl+,)",
                    p.surface_2,
                    p.text_primary,
                    Some(Stroke::new(1.0_f32, p.border)),
                    p.focus_ring,
                )
                .clicked()
                {
                    open_settings = true;
                }
                ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                if small_pill_button(
                    ui,
                    "Datenschutz & Lizenzen",
                    p.surface_2,
                    p.text_primary,
                    Some(Stroke::new(1.0_f32, p.border)),
                    p.focus_ring,
                )
                .clicked()
                {
                    open_privacy = true;
                }
            });
        },
    );

    app.profile_modal_open = open;
    if open_settings {
        app.profile_modal_open = false;
        app.settings_modal_open = true;
    }
    if open_privacy {
        app.profile_modal_open = false;
        app.privacy_modal_open = true;
    }
}

fn render_settings_modal(
    app: &mut NativeMusicPlayerApp,
    ctx: &egui::Context,
    p: LookPalette,
    screen: Rect,
) {
    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    app.hydrate_oauth_client_ids_from_keyring();

    let mut open = app.settings_modal_open;
    let mut open_transfer = false;
    let mut force_quit_clicked = false;
    #[cfg(feature = "provider-youtube")]
    let mut save_and_connect_youtube = false;
    #[cfg(feature = "provider-youtube")]
    let mut clear_youtube_client_id = false;
    #[cfg(feature = "provider-spotify-live")]
    let mut save_and_connect_spotify = false;
    #[cfg(feature = "provider-spotify-live")]
    let mut clear_spotify_client_id = false;
    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    let mut copied_redirect_uri: Option<String> = None;

    show_foreground_modal(
        ctx,
        p,
        screen,
        "d_settings_modal",
        560.0,
        620.0,
        "Einstellungen",
        &mut open,
        |ui, w| {
            let inner_w = (w - 40.0).max(240.0);
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                ui.vertical(|ui| {
                    ui.set_width(inner_w);

                    // 0. Developer / Internal Test OAuth (PKCE S256) — absent in `edition-core`!
                    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
                    {
                        let redirect_uri = app.oauth_redirect_uri_display();
                        let card_stroke = if app.oauth_setup_highlight {
                            Stroke::new(2.0_f32, p.accent)
                        } else {
                            Stroke::new(1.0_f32, p.border)
                        };
                        egui::Frame::NONE
                            .fill(p.surface_2)
                            .stroke(card_stroke)
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(egui::Margin::symmetric(14, 12))
                            .show(ui, |ui| {
                                let card_w = (inner_w - 28.0).max(180.0);
                                ui.set_width(card_w);
                                ui.label(
                                    egui::RichText::new("Developer / Internal Test OAuth (PKCE S256)")
                                        .font(font_semibold(14.5))
                                        .color(p.text_primary),
                                );
                                vspace(ui, 6.0);
                                ui.label(
                                    egui::RichText::new("Loopback Redirect URI:")
                                        .font(font_medium(12.0))
                                        .color(p.text_secondary),
                                );
                                vspace(ui, 4.0);
                                ui.horizontal_wrapped(|ui| {
                                    egui::Frame::NONE
                                        .fill(p.surface_1)
                                        .stroke(Stroke::new(1.0_f32, p.border))
                                        .corner_radius(CornerRadius::same(6))
                                        .inner_margin(egui::Margin::symmetric(8, 5))
                                        .show(ui, |ui| {
                                            ui.label(
                                                egui::RichText::new(&redirect_uri)
                                                    .font(font_mono(12.0))
                                                    .color(p.text_primary),
                                            );
                                        });
                                    ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                                    if small_pill_button(
                                        ui,
                                        "Copy Redirect URI",
                                        p.surface_1,
                                        p.text_primary,
                                        Some(Stroke::new(1.0_f32, p.border)),
                                        p.focus_ring,
                                    )
                                    .clicked()
                                    {
                                        ui.ctx().copy_text(redirect_uri.clone());
                                        copied_redirect_uri = Some(redirect_uri.clone());
                                    }
                                });

                                #[cfg(feature = "provider-youtube")]
                                {
                                    vspace(ui, 12.0);
                                    ui.label(
                                        egui::RichText::new(
                                            "Google OAuth Client ID (*.apps.googleusercontent.com)",
                                        )
                                        .font(font_medium(12.5))
                                        .color(p.text_primary),
                                    );
                                    vspace(ui, 4.0);
                                    egui::Frame::NONE
                                        .fill(p.surface_1)
                                        .stroke(Stroke::new(1.0_f32, p.border))
                                        .corner_radius(CornerRadius::same(8))
                                        .inner_margin(egui::Margin::symmetric(10, 7))
                                        .show(ui, |ui| {
                                            ui.add(
                                                TextEdit::singleline(
                                                    &mut app.youtube_client_id_input,
                                                )
                                                .id_salt("settings_youtube_client_id")
                                                .frame(false)
                                                .font(font_mono(12.0))
                                                .text_color(p.text_primary)
                                                .hint_text(
                                                    "1234567890-xxxx.apps.googleusercontent.com",
                                                )
                                                .desired_width((card_w - 24.0).max(140.0)),
                                            );
                                        });
                                    vspace(ui, 8.0);
                                    ui.horizontal_wrapped(|ui| {
                                        if small_pill_button(
                                            ui,
                                            "Save & Connect YouTube",
                                            p.accent,
                                            p.on_accent,
                                            None,
                                            p.focus_ring,
                                        )
                                        .clicked()
                                        {
                                            save_and_connect_youtube = true;
                                        }
                                        ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                                        if small_pill_button(
                                            ui,
                                            "Clear",
                                            p.surface_1,
                                            p.text_secondary,
                                            Some(Stroke::new(1.0_f32, p.border)),
                                            p.focus_ring,
                                        )
                                        .clicked()
                                        {
                                            clear_youtube_client_id = true;
                                        }
                                    });
                                }

                                #[cfg(feature = "provider-spotify-live")]
                                {
                                    vspace(ui, 12.0);
                                    ui.label(
                                        egui::RichText::new(
                                            "Spotify Developer Client ID (32-char hex)",
                                        )
                                        .font(font_medium(12.5))
                                        .color(p.text_primary),
                                    );
                                    vspace(ui, 4.0);
                                    egui::Frame::NONE
                                        .fill(p.surface_1)
                                        .stroke(Stroke::new(1.0_f32, p.border))
                                        .corner_radius(CornerRadius::same(8))
                                        .inner_margin(egui::Margin::symmetric(10, 7))
                                        .show(ui, |ui| {
                                            ui.add(
                                                TextEdit::singleline(
                                                    &mut app.spotify_client_id_input,
                                                )
                                                .id_salt("settings_spotify_client_id")
                                                .frame(false)
                                                .font(font_mono(12.0))
                                                .text_color(p.text_primary)
                                                .hint_text("32-char hex Client ID")
                                                .desired_width((card_w - 24.0).max(140.0)),
                                            );
                                        });
                                    vspace(ui, 8.0);
                                    ui.horizontal_wrapped(|ui| {
                                        if small_pill_button(
                                            ui,
                                            "Save & Connect Spotify",
                                            p.accent,
                                            p.on_accent,
                                            None,
                                            p.focus_ring,
                                        )
                                        .clicked()
                                        {
                                            save_and_connect_spotify = true;
                                        }
                                        ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                                        if small_pill_button(
                                            ui,
                                            "Clear",
                                            p.surface_1,
                                            p.text_secondary,
                                            Some(Stroke::new(1.0_f32, p.border)),
                                            p.focus_ring,
                                        )
                                        .clicked()
                                        {
                                            clear_spotify_client_id = true;
                                        }
                                    });
                                }

                                vspace(ui, 10.0);
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(
                                            "Public OAuth PKCE Client ID (no client secret). Stored in OS keyring. Required for personal Developer Mode testing prior to public provider approval.",
                                        )
                                        .font(font_regular(11.5))
                                        .color(p.text_muted),
                                    )
                                    .wrap(),
                                );
                            });
                        vspace(ui, 18.0);
                    }

                    // 1. Theme Mode (Dark / Light) + High Contrast
                    ui.label(
                        egui::RichText::new("Erscheinungsbild (ZeroLog Swiss Console)")
                            .font(font_semibold(14.5))
                            .color(p.text_primary),
                    );
                    vspace(ui, 8.0);
                    ui.horizontal(|ui| {
                        if filter_chip(
                            ui,
                            "Dunkel",
                            app.theme_mode == ThemeMode::Dark,
                            ChipStyle::SolidPill,
                            &p,
                        )
                        .clicked()
                        {
                            app.set_theme_mode(ThemeMode::Dark);
                        }
                        ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                        if filter_chip(
                            ui,
                            "Hell",
                            app.theme_mode == ThemeMode::Light,
                            ChipStyle::SolidPill,
                            &p,
                        )
                        .clicked()
                        {
                            app.set_theme_mode(ThemeMode::Light);
                        }
                        ui.allocate_exact_size(vec2(12.0, 1.0), Sense::hover());
                        if filter_chip(
                            ui,
                            if app.high_contrast {
                                "Hoher Kontrast: Ein"
                            } else {
                                "Hoher Kontrast: Aus"
                            },
                            app.high_contrast,
                            ChipStyle::OutlinedSurface,
                            &p,
                        )
                        .clicked()
                        {
                            app.set_high_contrast(!app.high_contrast);
                        }
                    });

                    // 2. Font Scale (0.85x - 2.00x WCAG 2.2 AA)
                    vspace(ui, 18.0);
                    ui.label(
                        egui::RichText::new(format!(
                            "Schriftgrösse / Skalierung: {:.0}% ({:.2}x · WCAG 2.2 AA bis 200%)",
                            app.font_scale * 100.0,
                            app.font_scale
                        ))
                        .font(font_semibold(14.5))
                        .color(p.text_primary),
                    );
                    vspace(ui, 6.0);
                    let scale_frac = ((app.font_scale - MIN_FONT_SCALE)
                        / (MAX_FONT_SCALE - MIN_FONT_SCALE))
                        .clamp(0.0, 1.0);
                    if let Some(nf) = interactive_scrubber(
                        ui,
                        inner_w,
                        scale_frac,
                        p.accent,
                        p.surface_3,
                        p.focus_ring,
                        "Schriftgrösse skalieren",
                    ) {
                        app.set_font_scale(
                            MIN_FONT_SCALE + nf * (MAX_FONT_SCALE - MIN_FONT_SCALE),
                        );
                    }
                    vspace(ui, 6.0);
                    ui.horizontal_wrapped(|ui| {
                        for preset in [0.85_f32, 1.00, 1.25, 1.50, 1.75, 2.00] {
                            let sel = (app.font_scale - preset).abs() < 0.02;
                            if filter_chip(
                                ui,
                                &format!("{:.0}%", preset * 100.0),
                                sel,
                                ChipStyle::OutlinedSurface,
                                &p,
                            )
                            .clicked()
                            {
                                app.set_font_scale(preset);
                            }
                            ui.allocate_exact_size(vec2(6.0, 1.0), Sense::hover());
                        }
                    });

                    // 2b. Adaptive Performance Profiles + Opt-In Local Diagnostic HUD (music-power)
                    vspace(ui, 18.0);
                    ui.label(
                        egui::RichText::new("Leistung & Energieprofil (Adaptive Performance)")
                            .font(font_semibold(14.5))
                            .color(p.text_primary),
                    );
                    vspace(ui, 6.0);
                    ui.horizontal_wrapped(|ui| {
                        for &profile in PerformanceProfile::all() {
                            let sel = app.performance_profile == profile;
                            let lbl = if profile == PerformanceProfile::Automatic {
                                "Automatic (Default)"
                            } else {
                                profile.display_name()
                            };
                            if filter_chip(
                                ui,
                                lbl,
                                sel,
                                ChipStyle::OutlinedSurface,
                                &p,
                            )
                            .clicked()
                            {
                                app.set_performance_profile(profile);
                            }
                            ui.allocate_exact_size(vec2(6.0, 1.0), Sense::hover());
                        }
                    });
                    vspace(ui, 6.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(format!(
                                "Aktiv: {} · RAM-Tier: {} ({} MiB) · Strom: {} · Cover-Budget: {} MiB · Static Idle: 0 Hz",
                                app.resource_budget.effective_profile.display_name(),
                                app.system_capabilities.memory_tier.display_name(),
                                app.system_capabilities.total_ram_mib,
                                app.system_capabilities.power_source.as_str().to_ascii_uppercase(),
                                app.resource_budget.artwork_gpu_cache_mib,
                            ))
                            .font(font_mono(11.0))
                            .color(p.text_secondary),
                        )
                        .wrap(),
                    );
                    if let Some(warn) = app.performance_profile.warning() {
                        vspace(ui, 8.0);
                        egui::Frame::NONE
                            .fill(p.warning_bg)
                            .stroke(Stroke::new(1.0_f32, p.warning))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(egui::Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.set_width((inner_w - 20.0).max(180.0));
                                ui.label(
                                    egui::RichText::new(format!("⚠ {}", warn.title))
                                        .font(font_semibold(12.5))
                                        .color(p.warning),
                                );
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(format!(
                                            "{} {}",
                                            warn.battery_warning, warn.thermal_warning
                                        ))
                                        .font(font_regular(11.5))
                                        .color(p.text_primary),
                                    )
                                    .wrap(),
                                );
                            });
                    }

                    vspace(ui, 10.0);
                    let hud_on = app.perf_hud.is_enabled();
                    if filter_chip(
                        ui,
                        if hud_on {
                            "Local Diagnostic HUD (FPS / Frame ms / RSS): EIN (Local Only · 0 Telemetry)"
                        } else {
                            "Local Diagnostic HUD (FPS / Frame ms / RSS): AUS (Opt-In · 0 Telemetry)"
                        },
                        hud_on,
                        ChipStyle::OutlinedSurface,
                        &p,
                    )
                    .clicked()
                    {
                        app.set_perf_hud_enabled(!hud_on);
                    }

                    // 2c. Direct Settings entry point to Native Import & Export Workbench
                    vspace(ui, 12.0);
                    if small_pill_button(
                        ui,
                        "Import & Export Workbench öffnen (Ctrl+Shift+T)",
                        p.surface_2,
                        p.text_primary,
                        Some(Stroke::new(1.0_f32, p.border)),
                        p.focus_ring,
                    )
                    .clicked()
                    {
                        open_transfer = true;
                    }

                    // 3. Reduced Motion & Keyboard Shortcuts (WCAG 2.2 SC 2.1.4)
                    vspace(ui, 18.0);
                    ui.label(
                        egui::RichText::new("Barrierefreiheit, Bewegung & Tastatur")
                            .font(font_semibold(14.5))
                            .color(p.text_primary),
                    );
                    vspace(ui, 8.0);
                    if filter_chip(
                        ui,
                        if app.reduced_motion {
                            "Reduzierte Bewegung: Ein (keine Fade-Animationen)"
                        } else {
                            "Reduzierte Bewegung: Aus"
                        },
                        app.reduced_motion,
                        ChipStyle::OutlinedSurface,
                        &p,
                    )
                    .clicked()
                    {
                        app.set_reduced_motion(!app.reduced_motion);
                    }
                    vspace(ui, 8.0);
                    if filter_chip(
                        ui,
                        if app.single_char_shortcuts_enabled {
                            "Einzelzeichen-Kürzel aktivieren (/, M, S, R, Q): Ein"
                        } else {
                            "Einzelzeichen-Kürzel aktivieren (/, M, S, R, Q): Aus"
                        },
                        app.single_char_shortcuts_enabled,
                        ChipStyle::OutlinedSurface,
                        &p,
                    )
                    .clicked()
                    {
                        app.set_single_char_shortcuts_enabled(!app.single_char_shortcuts_enabled);
                    }
                    vspace(ui, 4.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(
                                "WCAG 2.2 SC 2.1.4: Deaktivieren schaltet /, M, S, R und Q sofort ab. Leertaste löst bei fokussierten Schaltflächen keinen globalen Play/Pause aus; Lautstärke liegt auf Ctrl+↑/↓.",
                            )
                            .font(font_regular(11.0))
                            .color(p.text_muted),
                        )
                        .wrap(),
                    );

                    // 3b. Background Playback & Explicit Quit
                    vspace(ui, 18.0);
                    ui.label(
                        egui::RichText::new("Hintergrundwiedergabe & Fenster")
                            .font(font_semibold(14.5))
                            .color(p.text_primary),
                    );
                    vspace(ui, 8.0);
                    if filter_chip(
                        ui,
                        if app.close_to_background {
                            "Keep playing in background when closing window (Local / Radio / Self-Hosted): Ein"
                        } else {
                            "Keep playing in background when closing window (Local / Radio / Self-Hosted): Aus"
                        },
                        app.close_to_background,
                        ChipStyle::OutlinedSurface,
                        &p,
                    )
                    .clicked()
                    {
                        app.set_close_to_background(!app.close_to_background);
                    }
                    vspace(ui, 8.0);
                    if small_pill_button(
                        ui,
                        "Quit ZeroLog Music (Ctrl+Q)",
                        p.danger_bg,
                        p.text_primary,
                        Some(Stroke::new(1.0_f32, p.danger)),
                        p.focus_ring,
                    )
                    .clicked()
                    {
                        force_quit_clicked = true;
                    }

                    // 4. Local Music Folder + Scan
                    vspace(ui, 18.0);
                    ui.label(
                        egui::RichText::new("Lokaler Musikordner")
                            .font(font_semibold(14.5))
                            .color(p.text_primary),
                    );
                    vspace(ui, 6.0);
                    egui::Frame::NONE
                        .fill(p.surface_2)
                        .stroke(Stroke::new(1.0_f32, p.border))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.add(
                                TextEdit::singleline(&mut app.local_music_dir_input)
                                    .id_salt("settings_music_dir")
                                    .frame(false)
                                    .font(font_mono(12.5))
                                    .text_color(p.text_primary)
                                    .hint_text("/pfad/zur/musik oder C:\\Users\\...\\Music")
                                    .desired_width(inner_w - 24.0),
                            );
                        });
                    vspace(ui, 8.0);
                    ui.horizontal(|ui| {
                        if small_pill_button(
                            ui,
                            "Ordner jetzt scannen",
                            p.accent,
                            p.on_accent,
                            None,
                            p.focus_ring,
                        )
                        .clicked()
                        {
                            app.scan_local_music();
                        }
                        ui.allocate_exact_size(vec2(10.0, 1.0), Sense::hover());
                        ui.label(
                            egui::RichText::new(format!("{} lokale Titel", app.local_track_count()))
                                .font(font_mono(12.0))
                                .color(p.text_secondary),
                        );
                    });

                    // 5. Artwork Cache Purge
                    vspace(ui, 18.0);
                    ui.label(
                        egui::RichText::new("Speicher & Cache")
                            .font(font_semibold(14.5))
                            .color(p.text_primary),
                    );
                    vspace(ui, 6.0);
                    let mb = app.artwork.cached_bytes() as f64 / (1024.0 * 1024.0);
                    ui.horizontal(|ui| {
                        if small_pill_button(
                            ui,
                            "Artwork-Cache leeren",
                            p.surface_2,
                            p.text_primary,
                            Some(Stroke::new(1.0_f32, p.border)),
                            p.focus_ring,
                        )
                        .clicked()
                        {
                            app.purge_artwork_cache();
                        }
                        ui.allocate_exact_size(vec2(10.0, 1.0), Sense::hover());
                        ui.label(
                            egui::RichText::new(format!(
                                "{} Cover ({:.2} / {}.00 MiB)",
                                app.artwork.cached_count(),
                                mb,
                                app.resource_budget.artwork_gpu_cache_mib
                            ))
                            .font(font_mono(12.0))
                            .color(p.text_secondary),
                        );
                    });

                    // 6. Edition & Shortcuts Reference
                    vspace(ui, 18.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(format!(
                                "Build-Edition: {} · Tastenkürzel: Leertaste (Play/Pause ohne Widget-Fokus), Ctrl+↑/↓ (Lautstärke), Ctrl+←/→ (Titel), Ctrl+F (Suche), Ctrl+Shift+T (Import & Export), Ctrl+Shift+D (Downloads), Ctrl+1/2/3 & Alt+1/2/3 (Layout), Ctrl+, (Einstellungen), Ctrl+Q (Beenden), Esc (Schliessen) · Einzelzeichen (/, M, S, R, Q) in Einstellungen abschaltbar",
                                current_edition_name()
                            ))
                            .font(font_regular(11.5))
                            .color(p.text_muted),
                        )
                        .wrap(),
                    );
                });
            });
        },
    );
    app.settings_modal_open = open;
    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    {
        if !open {
            app.oauth_setup_highlight = false;
        }
        if let Some(uri) = copied_redirect_uri {
            app.notify(format!("Redirect URI kopiert: {uri}"));
        }
    }
    #[cfg(feature = "provider-youtube")]
    {
        if clear_youtube_client_id {
            app.clear_youtube_client_id();
        } else if save_and_connect_youtube && app.save_youtube_client_id() {
            app.start_youtube_one_click_login();
        }
    }
    #[cfg(feature = "provider-spotify-live")]
    {
        if clear_spotify_client_id {
            app.clear_spotify_client_id();
        } else if save_and_connect_spotify && app.save_spotify_client_id() {
            app.start_spotify_one_click_login();
        }
    }
    if open_transfer {
        app.open_transfer_workbench();
    }
    if force_quit_clicked {
        app.settings_modal_open = false;
        app.request_force_quit(ctx);
    }
}

fn render_privacy_modal(
    app: &mut NativeMusicPlayerApp,
    ctx: &egui::Context,
    p: LookPalette,
    screen: Rect,
) {
    let mut open = app.privacy_modal_open;
    show_foreground_modal(
        ctx,
        p,
        screen,
        "d_priv_modal",
        520.0,
        440.0,
        "Datenschutz & Drittanbieter",
        &mut open,
        |ui, w| {
            let inner_w = (w - 40.0).max(240.0);
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                ui.vertical(|ui| {
                    ui.set_width(inner_w);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(
                                "• Keine ZeroLog-Telemetrie, kein ZeroLog-Konto, keine eigenen Server.\n\
                                 • OAuth-Tokens werden ausschliesslich im OS-Schlüsselbund (Windows Credential Manager / Linux Secret Service) gespeichert — niemals im Klartext.\n\
                                 • Beim Trennen oder HTTP 401 werden lokale Tokens, Cover-Caches & Metadaten sofort vollständig gelöscht.\n\
                                 • Edition-Isolation: Kommerzielle Dienste bleiben strikt getrennt (separate Ansichten, Suchen & Warteschlangen).\n\
                                 • Kontakt für Rechteinhaber, Compliance & Sicherheit: info@zerolog.ch\n\
                                 • Lizenz: MIT (ZeroLog-Code); Schriften: Figtree & JetBrains Mono (SIL OFL 1.1).",
                            )
                            .font(font_regular(13.0))
                            .color(p.text_secondary),
                        )
                        .wrap(),
                    );
                    #[cfg(any(
                        feature = "provider-youtube",
                        feature = "provider-spotify-gated",
                        feature = "provider-spotify-live"
                    ))]
                    {
                        vspace(ui, 16.0);
                        ui.horizontal_wrapped(|ui| {
                        #[cfg(any(
                            feature = "provider-spotify-gated",
                            feature = "provider-spotify-live"
                        ))]
                        {
                            if small_pill_button(
                                ui,
                                "Spotify Rechte widerrufen",
                                p.surface_2,
                                p.text_primary,
                                Some(Stroke::new(1.0_f32, p.border)),
                                p.focus_ring,
                            )
                            .clicked()
                            {
                                app.open_external_url("https://www.spotify.com/account/apps/");
                            }
                            ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                        }
                        #[cfg(feature = "provider-youtube")]
                        {
                            if small_pill_button(
                                ui,
                                "Google Rechte widerrufen",
                                p.surface_2,
                                p.text_primary,
                                Some(Stroke::new(1.0_f32, p.border)),
                                p.focus_ring,
                            )
                            .clicked()
                            {
                                app.open_external_url("https://myaccount.google.com/permissions");
                            }
                        }
                    });
                    }
                });
            });
        },
    );
    app.privacy_modal_open = open;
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
    let (r, _) = ui.allocate_exact_size(vec2(w, 56.0), Sense::hover());
    ui.painter().circle_filled(pos2(30.0, r.center().y), 5.5, dot);
    paint_single_line_ellipsis(
        ui.painter(),
        pos2(46.0, r.top() + 10.0),
        w - 196.0,
        name,
        font_semibold(14.0),
        p.text_primary,
    );
    paint_single_line_ellipsis(
        ui.painter(),
        pos2(46.0, r.top() + 30.0),
        w - 196.0,
        sub,
        font_regular(12.0),
        p.text_secondary,
    );

    let box_r = Rect::from_min_max(
        pos2(r.right() - 144.0, r.top() + 13.0),
        pos2(r.right() - 16.0, r.bottom() - 13.0),
    );
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(box_r), |ui| {
        ui.horizontal(|ui| {
            if !connected {
                if small_pill_button(
                    ui,
                    "Verbinden",
                    p.accent,
                    p.on_accent,
                    None,
                    p.focus_ring,
                )
                .clicked()
                {
                    act = Some(DesktopAcctAction::Connect);
                }
            } else {
                if circle_icon_button(
                    ui,
                    30.0,
                    p.surface_2,
                    Icon::Refresh,
                    13.0,
                    p.text_primary,
                    "Synchronisieren",
                    p.focus_ring,
                )
                .clicked()
                {
                    act = Some(DesktopAcctAction::Sync);
                }
                ui.allocate_exact_size(vec2(6.0, 1.0), Sense::hover());
                if small_pill_button(
                    ui,
                    "Trennen",
                    p.surface_2,
                    p.text_secondary,
                    Some(Stroke::new(1.0_f32, p.border)),
                    p.focus_ring,
                )
                .clicked()
                {
                    act = Some(DesktopAcctAction::Disconnect);
                }
            }
        });
    });
    act
}

fn render_eq_modal(
    app: &mut NativeMusicPlayerApp,
    ctx: &egui::Context,
    p: LookPalette,
    screen: Rect,
) {
    let mut open = app.eq_modal_open;
    show_foreground_modal(
        ctx,
        p,
        screen,
        "d_eq_modal",
        480.0,
        540.0,
        "10-Band Equalizer",
        &mut open,
        |ui, w| {
            let allowed = app.is_local_dsp_allowed();
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                if allowed {
                    if small_pill_button(
                        ui,
                        if app.eq_enabled { "EQ: Aktiv" } else { "EQ: Aus" },
                        if app.eq_enabled { p.accent } else { p.surface_2 },
                        if app.eq_enabled {
                            p.on_accent
                        } else {
                            p.text_primary
                        },
                        None,
                        p.focus_ring,
                    )
                    .clicked()
                    {
                        app.eq_enabled = !app.eq_enabled;
                        app.push_eq_to_audio();
                    }
                    ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                    if small_pill_button(
                        ui,
                        "Flat",
                        p.surface_2,
                        p.text_primary,
                        Some(Stroke::new(1.0_f32, p.border)),
                        p.focus_ring,
                    )
                    .clicked()
                    {
                        app.apply_eq_preset(EQ_PRESET_FLAT);
                    }
                    ui.allocate_exact_size(vec2(6.0, 1.0), Sense::hover());
                    if small_pill_button(
                        ui,
                        "Bass",
                        p.surface_2,
                        p.text_primary,
                        Some(Stroke::new(1.0_f32, p.border)),
                        p.focus_ring,
                    )
                    .clicked()
                    {
                        app.apply_eq_preset(EQ_PRESET_BASS);
                    }
                    ui.allocate_exact_size(vec2(6.0, 1.0), Sense::hover());
                    if small_pill_button(
                        ui,
                        "Studio",
                        p.surface_2,
                        p.text_primary,
                        Some(Stroke::new(1.0_f32, p.border)),
                        p.focus_ring,
                    )
                    .clicked()
                    {
                        app.apply_eq_preset(EQ_PRESET_STUDIO);
                    }
                }
            });

            if !allowed {
                vspace(ui, 12.0);
                ui.horizontal(|ui| {
                    ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(
                                "Equalizer ist für Drittanbieter-Streams gesperrt (nur lokale Dateien & Live Radio).",
                            )
                            .font(font_regular(13.0))
                            .color(p.text_secondary),
                        )
                        .wrap(),
                    );
                });
            } else {
                vspace(ui, 12.0);
                for (idx, &hz) in EQ_BAND_FREQUENCIES_HZ.iter().enumerate() {
                    let lbl = if hz >= 1000.0 {
                        format!("{:.0} kHz", hz / 1000.0)
                    } else {
                        format!("{hz:.0} Hz")
                    };
                    let frac = ((app.eq_gains_db[idx] - EQ_MIN_GAIN_DB)
                        / (EQ_MAX_GAIN_DB - EQ_MIN_GAIN_DB))
                        .clamp(0.0, 1.0);
                    ui.horizontal(|ui| {
                        ui.allocate_exact_size(vec2(20.0, 32.0), Sense::hover());
                        let (lr, _) = ui.allocate_exact_size(vec2(56.0, 32.0), Sense::hover());
                        ui.painter().text(
                            lr.left_center(),
                            Align2::LEFT_CENTER,
                            &lbl,
                            font_mono(11.5),
                            p.text_secondary,
                        );
                        let sw = (w - 156.0).max(120.0);
                        if let Some(nf) = interactive_scrubber(
                            ui,
                            sw,
                            frac,
                            p.accent,
                            p.surface_3,
                            p.focus_ring,
                            &format!("EQ Band {lbl}"),
                        ) {
                            app.eq_gains_db[idx] =
                                EQ_MIN_GAIN_DB + nf * (EQ_MAX_GAIN_DB - EQ_MIN_GAIN_DB);
                            app.eq_enabled = true;
                            app.push_eq_to_audio();
                        }
                        let (vr, _) = ui.allocate_exact_size(vec2(54.0, 32.0), Sense::hover());
                        ui.painter().text(
                            vr.right_center(),
                            Align2::RIGHT_CENTER,
                            format!("{:+.1} dB", app.eq_gains_db[idx]),
                            font_mono(11.0),
                            p.text_primary,
                        );
                    });
                }
            }
        },
    );
    app.eq_modal_open = open;
}

fn render_local_perf_hud_pill(
    app: &NativeMusicPlayerApp,
    ctx: &egui::Context,
    p: LookPalette,
    screen: Rect,
) {
    if !app.perf_hud.is_enabled() {
        return;
    }
    let snap = app.perf_hud_snapshot();
    let prof_short = match snap.active_profile {
        PerformanceProfile::Automatic => "Auto",
        PerformanceProfile::Balanced => "Bal",
        PerformanceProfile::Eco => "Eco",
        PerformanceProfile::ExtremePerformance => "Extreme",
    };
    let (press_lbl, press_col) = match snap.memory_pressure {
        MemoryPressureLevel::Normal => ("Normal", p.success),
        MemoryPressureLevel::Elevated => ("Elevated", p.warning),
        MemoryPressureLevel::Critical => ("Critical", p.danger),
    };
    let hud_text = format!(
        "{:.0} FPS · p50 {:.2}ms · p95 {:.2}ms · RSS {:.1}MiB · {} · {}",
        snap.live_fps, snap.p50_ms, snap.p95_ms, snap.current_rss_mib, prof_short, press_lbl
    );

    let max_w = (screen.width() - 24.0).max(200.0);
    let pill_w = 430.0_f32.min(max_w);
    let pill_h = 26.0;
    let pos = pos2(screen.right() - pill_w - 12.0, screen.top() + 62.0);

    egui::Area::new(Id::new("local_perf_hud_pill"))
        .order(Order::Foreground)
        .interactable(false)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(vec2(pill_w, pill_h), Sense::hover());
            resp.widget_info(|| {
                WidgetInfo::labeled(
                    WidgetType::Label,
                    true,
                    format!("Local Diagnostic HUD (Zero Telemetry): {hud_text}"),
                )
            });
            ui.painter().rect(
                r,
                CornerRadius::same(13),
                Color32::from_rgba_unmultiplied(p.surface_2.r(), p.surface_2.g(), p.surface_2.b(), 235),
                Stroke::new(1.0_f32, press_col),
                StrokeKind::Inside,
            );
            ui.painter()
                .circle_filled(pos2(r.left() + 12.0, r.center().y), 3.5, press_col);
            paint_single_line_ellipsis(
                ui.painter(),
                pos2(r.left() + 22.0, r.top() + 6.0),
                pill_w - 32.0,
                &hud_text,
                font_mono(10.5),
                p.text_primary,
            );
        });
}

fn render_toast(
    app: &mut NativeMusicPlayerApp,
    ctx: &egui::Context,
    p: LookPalette,
    screen: Rect,
    bottom_offset: f32,
) {
    let Some((msg, at)) = &app.toast else {
        return;
    };
    if at.elapsed().as_secs_f32() > 4.0 {
        app.toast = None;
        return;
    }
    let msg = msg.clone();
    let tw = 400.0_f32.min(screen.width() - 40.0);
    let pos = pos2(screen.center().x - tw * 0.5, screen.bottom() - bottom_offset - 44.0);
    egui::Area::new(Id::new("d_toast"))
        .order(Order::Tooltip)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(tw, 40.0), Sense::hover());
            ui.painter().rect(
                r,
                CornerRadius::same(10),
                p.surface_2,
                Stroke::new(1.0_f32, p.accent),
                StrokeKind::Inside,
            );
            paint_single_line_ellipsis(
                ui.painter(),
                pos2(r.left() + 14.0, r.top() + 12.0),
                tw - 28.0,
                &msg,
                font_medium(13.0),
                p.text_primary,
            );
        });
    // Zero-wakeup toast dismissal is scheduled via a single one-shot wake in `app::render_ui`!
}
