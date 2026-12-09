//! ZeroLog Swiss Console (Council Concept A) — Three Original Mobile Layouts (`Library`, `Discovery`, `Classic`).
//!
//! - Strict WCAG AA/AAA Dark, Light, and High-Contrast palette tokens (zero third-party brand hex clones)
//! - O(visible rows) 100k virtualization (`ScrollArea::show_rows`) across ALL track, playlist, search, album & queue lists
//! - Zero per-frame catalog or queue clones
//! - True 4-inset safe-area support (`left`, `top`, `right`, `bottom`) + rotation-safe landscape layouts
//! - Dynamic landscape-capped bottom sheets off `Order::Tooltip` with explicit Close (`×`) & `Key::Escape` / Back dismissal
//! - All interactive touch targets >= 48x48 dp, minimum text >= 11.5 dp * font_scale, `WidgetInfo` + focus rings

use std::collections::HashSet;

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, Id, Order, Rect, ScrollArea, Sense, Stroke,
    StrokeKind, TextEdit, Ui, WidgetInfo, WidgetType,
};
use music_power::{MemoryPressureLevel, PerformanceProfile};
use nmp_audio::{EQ_BAND_FREQUENCIES_HZ, EQ_MAX_GAIN_DB, EQ_MIN_GAIN_DB};
use nmp_core::{LayoutMode, ProviderId, RepeatMode, Track};
use nmp_ui::format_duration_ms;

use crate::artwork::ArtworkPipeline;
#[cfg(any(
    feature = "provider-youtube",
    feature = "provider-spotify-gated",
    feature = "provider-spotify-live"
))]
use crate::connectors::ConnectionState;
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
use crate::connectors::MOBILE_OAUTH_REDIRECT_URI;
#[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
use crate::connectors::SPOTIFY_LIVE_API_ENABLED;
use crate::connectors::{ActiveWorkspace, PlaybackDomain};
use crate::theme::{
    blend_color, mode_accent, palette_for, sfont_bold, sfont_medium, sfont_mono, sfont_mono_medium,
    sfont_regular, sfont_semibold, LookPalette, MobileThemeMode,
};
use crate::widgets::{
    avatar_button, circle_icon_button, filter_chip, interactive_scrubber, paint_cover_art,
    paint_cover_art_with_fallback, paint_favorites_emblem, paint_focus_ring, paint_icon,
    paint_single_line_ellipsis, paint_two_line_text, paint_vertical_gradient_2,
    paint_vertical_gradient_3, pill_action_button, rounded_fab, small_pill_button, vspace,
    ChipStyle, Icon, MIN_TOUCH_TARGET_DP,
};
#[cfg(any(
    feature = "provider-youtube",
    feature = "provider-spotify-gated",
    feature = "provider-spotify-live"
))]
use crate::CloudLibraryView;
use crate::{
    open_external_url, ClassicSubTab, LocalLibraryView, MobileMusicApp, MobileNavTab,
    NowPlayingTab, SafeInsets,
};

enum DeferredAction {
    PlayWorkspaceTrack(usize),
    PlayPlaylistTrack(usize),
    PlaySearchTrack(usize),
    PlayQueueIndex(usize),
    PlayLocalAlbumTrack { album: String, row_idx: usize },
    OpenPlaylist(usize),
    OpenLocalAlbum(String),
    PlayRadio(usize),
}

fn apply_deferred_action(app: &mut MobileMusicApp, action: Option<DeferredAction>) {
    let Some(action) = action else {
        return;
    };
    match action {
        DeferredAction::PlayWorkspaceTrack(idx) => app.play_workspace_track_at(idx),
        DeferredAction::PlayPlaylistTrack(idx) => app.play_playlist_track_at(idx),
        DeferredAction::PlaySearchTrack(idx) => app.play_search_track_at(idx),
        DeferredAction::PlayQueueIndex(idx) => app.play_queue_index(idx),
        DeferredAction::PlayLocalAlbumTrack { album, row_idx } => {
            app.play_local_album_track(&album, row_idx);
        }
        DeferredAction::OpenPlaylist(idx) => app.open_playlist_by_index(idx),
        DeferredAction::OpenLocalAlbum(name) => app.open_local_album = Some(name),
        DeferredAction::PlayRadio(idx) => app.play_radio_station_at(idx),
    }
}

fn handle_back_navigation(app: &mut MobileMusicApp) {
    if app.transfer_sheet_open {
        if let Some(tb) = app.transfer_ui.as_mut() {
            if tb.replace_confirm_modal_open {
                tb.replace_confirm_modal_open = false;
                tb.options.write_mode = transfer_core::WriteMode::CreatePrivate;
                tb.options.replace_confirmed = false;
                return;
            }
        }
        app.transfer_sheet_open = false;
    } else if app.offline_sheet_open {
        if let Some(off) = app.offline_ui.as_mut() {
            if off.pending_destructive.is_some() {
                off.pending_destructive = None;
                return;
            }
        }
        app.offline_sheet_open = false;
    } else if app.eq_sheet_open {
        app.eq_sheet_open = false;
    } else if app.settings_sheet_open {
        app.settings_sheet_open = false;
    } else if app.privacy_sheet_open {
        app.privacy_sheet_open = false;
    } else if app.profile_sheet_open {
        app.profile_sheet_open = false;
    } else if app.now_playing_open {
        app.now_playing_open = false;
    } else if app.open_playlist_index.is_some() {
        app.open_playlist_index = None;
    } else if app.open_local_album.is_some() {
        app.open_local_album = None;
    } else if app.nav_tab != MobileNavTab::Home {
        app.nav_tab = MobileNavTab::Home;
    }
}

pub fn render_mobile_shell(app: &mut MobileMusicApp, ctx: &egui::Context) {
    let back_pressed = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if back_pressed {
        handle_back_navigation(app);
    }

    let p = palette_for(app.layout, app.theme_mode);
    let scale = app.effective_font_scale();
    let screen = ctx.screen_rect();
    let insets = app.safe_insets.sanitized();

    if app.now_playing_open {
        render_now_playing_sheet(app, ctx, p, scale, screen, insets);
        if app.eq_sheet_open {
            render_eq_bottom_sheet(app, ctx, p, scale, screen, insets);
        }
        if app.settings_sheet_open {
            render_settings_sheet(app, ctx, p, scale, screen, insets);
        }
        if app.transfer_sheet_open {
            crate::transfer_ui::render_transfer_sheet(app, ctx, p, scale, screen, insets);
        }
        if app.offline_sheet_open {
            crate::offline_ui::render_offline_sheet(app, ctx, p, scale, screen, insets);
        }
        render_local_perf_hud_pill(app, ctx, p, scale, screen, insets);
        render_snackbar(app, ctx, p, scale, screen, insets, insets.bottom + 20.0);
        return;
    }

    // Compliance: YouTube embedded player MUST NEVER run hidden when Now Playing is closed
    #[cfg(feature = "provider-youtube")]
    app.sync_yt_video_surface(false, Rect::NOTHING, ctx.pixels_per_point());

    if app.should_show_welcome() {
        render_welcome_screen(app, ctx, p, scale, screen, insets);
        render_active_sheets(app, ctx, p, scale, screen, insets);
        render_local_perf_hud_pill(app, ctx, p, scale, screen, insets);
        render_snackbar(app, ctx, p, scale, screen, insets, insets.bottom + 20.0);
        return;
    }

    let has_mini = app.active_title.is_some();
    let nav_h = 58.0 + insets.bottom;
    let mini_h = if has_mini {
        match app.layout {
            LayoutMode::Library => 66.0,
            LayoutMode::Discovery => 62.0,
            LayoutMode::Classic => 60.0,
        }
    } else {
        0.0
    };
    let bottom_reserved = nav_h + mini_h;

    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(p.bg))
        .show(ctx, |ui| {
            let content_rect = ui.max_rect();

            if app.layout == LayoutMode::Discovery && !p.is_high_contrast {
                let dom = app.ambient_dominant_color();
                let top_col = blend_color(p.bg, dom, if p.is_dark { 0.30 } else { 0.14 });
                let mid_col = blend_color(p.bg, dom, if p.is_dark { 0.10 } else { 0.05 });
                let wash_rect = Rect::from_min_max(
                    content_rect.left_top(),
                    pos2(
                        content_rect.right(),
                        content_rect.top() + 240.0 + insets.top,
                    ),
                );
                paint_vertical_gradient_3(ui.painter(), wash_rect, top_col, mid_col, 0.55, p.bg);
            }

            if let Some(pl_idx) = app.open_playlist_index {
                render_playlist_detail(app, ctx, ui, p, scale, pl_idx, insets, bottom_reserved);
            } else {
                match app.layout {
                    LayoutMode::Library => {
                        render_library_layout(app, ctx, ui, p, scale, insets, bottom_reserved);
                    }
                    LayoutMode::Discovery => {
                        render_discovery_layout(app, ctx, ui, p, scale, insets, bottom_reserved);
                    }
                    LayoutMode::Classic => {
                        render_classic_layout(app, ctx, ui, p, scale, insets, bottom_reserved);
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
                screen.right() - insets.right - 16.0 - fab_size,
                screen.bottom() - bottom_reserved - 16.0 - fab_size,
            ),
            vec2(fab_size, fab_size),
        );
        egui::Area::new(Id::new("classic_shuffle_fab"))
            .order(Order::Middle)
            .fixed_pos(fab_rect.left_top())
            .show(ctx, |ui| {
                let local_rect =
                    Rect::from_min_size(ui.min_rect().left_top(), vec2(fab_size, fab_size));
                if rounded_fab(
                    ui,
                    local_rect,
                    16,
                    p.accent,
                    Icon::Shuffle,
                    p.on_accent,
                    "Zufallswiedergabe",
                    p.focus_ring,
                )
                .clicked()
                {
                    app.play_shuffle_workspace();
                }
            });
    }

    render_bottom_chrome(app, ctx, p, scale, screen, insets, nav_h, mini_h);
    render_active_sheets(app, ctx, p, scale, screen, insets);
    render_local_perf_hud_pill(app, ctx, p, scale, screen, insets);
    render_snackbar(app, ctx, p, scale, screen, insets, bottom_reserved + 12.0);
}

fn render_active_sheets(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    p: LookPalette,
    scale: f32,
    screen: Rect,
    insets: SafeInsets,
) {
    if app.profile_sheet_open {
        render_profile_sheet(app, ctx, p, scale, screen, insets);
    }
    if app.settings_sheet_open {
        render_settings_sheet(app, ctx, p, scale, screen, insets);
    }
    if app.privacy_sheet_open {
        render_privacy_sheet(app, ctx, p, scale, screen, insets);
    }
    if app.eq_sheet_open {
        render_eq_bottom_sheet(app, ctx, p, scale, screen, insets);
    }
    if app.transfer_sheet_open {
        crate::transfer_ui::render_transfer_sheet(app, ctx, p, scale, screen, insets);
    }
    if app.offline_sheet_open {
        crate::offline_ui::render_offline_sheet(app, ctx, p, scale, screen, insets);
    }
}

fn render_loading_banner(
    app: &MobileMusicApp,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    usable_w: f32,
    left_pad: f32,
) {
    if !app.loading_busy {
        return;
    }
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(left_pad + 16.0, 1.0), Sense::hover());
        let bar_w = (usable_w - 32.0).max(160.0);
        let (r, _) = ui.allocate_exact_size(vec2(bar_w, 30.0), Sense::hover());
        ui.painter().rect(
            r,
            CornerRadius::same(8),
            p.surface_1,
            p.border_stroke(),
            StrokeKind::Inside,
        );
        let accent_bar = Rect::from_min_size(r.left_top(), vec2(4.0, r.height()));
        ui.painter()
            .rect_filled(accent_bar, CornerRadius::same(2), p.accent);
        paint_single_line_ellipsis(
            ui.painter(),
            pos2(r.left() + 14.0, r.top() + 7.0),
            bar_w - 24.0,
            "Synchronisiere Daten…",
            sfont_medium(12.5, scale),
            p.text_primary,
        );
    });
    vspace(ui, 8.0);
}

// ============================================================================
// 1. MINIMALIST WELCOME + FIRST-CONNECT DISCLOSURE (4-Inset & Landscape Safe)
// ============================================================================

fn render_welcome_screen(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    p: LookPalette,
    scale: f32,
    screen: Rect,
    insets: SafeInsets,
) {
    let usable_w = (screen.width() - insets.left - insets.right).max(240.0);
    let content_w = (usable_w - 48.0).clamp(220.0, 480.0);
    let side_pad = insets.left + ((usable_w - content_w) * 0.5).max(16.0);

    #[cfg(feature = "provider-youtube")]
    let (yt_accent, yt_on_accent) = mode_accent(LayoutMode::Discovery, app.theme_mode);
    #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
    let (sp_accent, sp_on_accent) = mode_accent(LayoutMode::Library, app.theme_mode);

    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(p.bg))
        .show(ctx, |ui| {
            let full = ui.max_rect();
            if !p.is_high_contrast {
                let top_wash = blend_color(p.bg, p.accent, if p.is_dark { 0.16 } else { 0.08 });
                paint_vertical_gradient_3(ui.painter(), full, top_wash, p.bg, 0.42, p.bg);
            }

            ScrollArea::vertical()
                .id_salt("welcome_scroll")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    vspace(ui, insets.top + 8.0);

                    // Top actions bar (Settings + Profile, both >= 48x48 dp)
                    ui.horizontal(|ui| {
                        let spacer = (screen.width() - insets.right - 16.0 - 104.0).max(insets.left + 16.0);
                        ui.allocate_exact_size(vec2(spacer, MIN_TOUCH_TARGET_DP), Sense::hover());
                        if circle_icon_button(
                            ui,
                            40.0,
                            p.surface_2,
                            Icon::Settings,
                            19.0,
                            p.text_primary,
                            "Einstellungen",
                            p.focus_ring,
                        )
                        .clicked()
                        {
                            app.settings_sheet_open = true;
                        }
                        ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                        if avatar_button(ui, 36.0, "Z", p, false, "Profil und Konten").clicked() {
                            app.profile_sheet_open = true;
                        }
                    });

                    vspace(ui, (screen.height() * 0.05).clamp(12.0, 52.0));

                    ui.horizontal(|ui| {
                        ui.allocate_exact_size(vec2(side_pad, 1.0), Sense::hover());
                        ui.vertical(|ui| {
                            ui.set_width(content_w);
                            let (mark_rect, _) =
                                ui.allocate_exact_size(vec2(52.0, 52.0), Sense::hover());
                            paint_favorites_emblem(ui.painter(), mark_rect, 14);

                            vspace(ui, 16.0);
                            ui.label(
                                egui::RichText::new("ZeroLog Music")
                                    .font(sfont_bold(28.0, scale))
                                    .color(p.text_primary),
                            );
                            vspace(ui, 6.0);
                            #[cfg(any(
                                feature = "provider-youtube",
                                feature = "provider-spotify-gated",
                                feature = "provider-spotify-live"
                            ))]
                            let welcome_subtitle = "Freier nativer Musikplayer. Verbinde optional dein eigenes Konto oder starte direkt lokal.";
                            #[cfg(not(any(
                                feature = "provider-youtube",
                                feature = "provider-spotify-gated",
                                feature = "provider-spotify-live"
                            )))]
                            let welcome_subtitle = "Freier nativer Musikplayer für deine lokale Musikbibliothek und Live-Radio.";
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(welcome_subtitle)
                                        .font(sfont_regular(14.0, scale))
                                        .color(p.text_secondary),
                                )
                                .wrap(),
                            );

                            vspace(ui, 22.0);

                            #[cfg(feature = "provider-youtube")]
                            {
                                if pill_action_button(
                                    ui,
                                    content_w,
                                    52.0,
                                    "Connect YouTube Music",
                                    yt_accent,
                                    yt_on_accent,
                                    None,
                                    p.focus_ring,
                                    scale,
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
                                let sp_label = if SPOTIFY_LIVE_API_ENABLED {
                                    "Connect Spotify"
                                } else {
                                    "Connect Spotify (Freigabe ausstehend)"
                                };
                                if pill_action_button(
                                    ui,
                                    content_w,
                                    52.0,
                                    sp_label,
                                    sp_accent,
                                    sp_on_accent,
                                    None,
                                    p.focus_ring,
                                    scale,
                                )
                                .clicked()
                                {
                                    app.start_spotify_one_click_login();
                                }

                                vspace(ui, 10.0);
                            }

                            if pill_action_button(
                                ui,
                                content_w,
                                50.0,
                                "Musik auf diesem Gerät",
                                p.surface_2,
                                p.text_primary,
                                Some(p.border_stroke()),
                                p.focus_ring,
                                scale,
                            )
                            .clicked()
                            {
                                app.dismiss_welcome = true;
                                app.request_and_scan_local();
                            }

                            vspace(ui, 14.0);

                            #[cfg(all(
                                feature = "provider-youtube",
                                any(
                                    feature = "provider-spotify-gated",
                                    feature = "provider-spotify-live"
                                )
                            ))]
                            let welcome_disclaimer = "Unabhängiger Open-Source-Player (MIT), nicht verbunden mit Spotify, Google/YouTube oder VideoLAN. Es gelten die jeweiligen Dienstbedingungen & Abos.";
                            #[cfg(all(
                                feature = "provider-youtube",
                                not(any(
                                    feature = "provider-spotify-gated",
                                    feature = "provider-spotify-live"
                                ))
                            ))]
                            let welcome_disclaimer = "Unabhängiger Open-Source-Player (MIT), nicht verbunden mit Google/YouTube oder VideoLAN. Es gelten die jeweiligen Dienstbedingungen & Abos.";
                            #[cfg(all(
                                not(feature = "provider-youtube"),
                                any(
                                    feature = "provider-spotify-gated",
                                    feature = "provider-spotify-live"
                                )
                            ))]
                            let welcome_disclaimer = "Unabhängiger Open-Source-Player (MIT), nicht verbunden mit Spotify oder VideoLAN. Es gelten die jeweiligen Dienstbedingungen & Abos.";
                            #[cfg(not(any(
                                feature = "provider-youtube",
                                feature = "provider-spotify-gated",
                                feature = "provider-spotify-live"
                            )))]
                            let welcome_disclaimer = "Unabhängiger Open-Source-Player (MIT). Keine ZeroLog-Server, keine Telemetrie, 100% lokal & privat.";

                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(welcome_disclaimer)
                                        .font(sfont_regular(11.5, scale))
                                        .color(p.text_muted),
                                )
                                .wrap(),
                            );

                            vspace(ui, 8.0);
                            ui.horizontal_wrapped(|ui| {
                                if small_pill_button(
                                    ui,
                                    "Datenschutz",
                                    p.surface_1,
                                    p.text_secondary,
                                    Some(p.border_stroke()),
                                    p.focus_ring,
                                    scale,
                                )
                                .clicked()
                                {
                                    app.privacy_sheet_open = true;
                                }
                                #[cfg(any(
                                    feature = "provider-spotify-gated",
                                    feature = "provider-spotify-live"
                                ))]
                                {
                                    ui.allocate_exact_size(vec2(6.0, 1.0), Sense::hover());
                                    if small_pill_button(
                                        ui,
                                        "Spotify Terms",
                                        p.surface_1,
                                        p.text_secondary,
                                        Some(p.border_stroke()),
                                        p.focus_ring,
                                        scale,
                                    )
                                    .clicked()
                                    {
                                        open_external_url(
                                            "https://www.spotify.com/legal/end-user-agreement/",
                                        );
                                    }
                                }
                                #[cfg(feature = "provider-youtube")]
                                {
                                    ui.allocate_exact_size(vec2(6.0, 1.0), Sense::hover());
                                    if small_pill_button(
                                        ui,
                                        "YouTube Terms",
                                        p.surface_1,
                                        p.text_secondary,
                                        Some(p.border_stroke()),
                                        p.focus_ring,
                                        scale,
                                    )
                                    .clicked()
                                    {
                                        open_external_url("https://www.youtube.com/t/terms");
                                    }
                                }
                            });

                            vspace(ui, 12.0);
                            let (skip_rect, skip_resp) = ui.allocate_exact_size(
                                vec2(content_w, MIN_TOUCH_TARGET_DP),
                                Sense::click(),
                            );
                            skip_resp.widget_info(|| {
                                WidgetInfo::labeled(
                                    WidgetType::Button,
                                    true,
                                    "Ohne Konto starten (Lokal und Live Radio)",
                                )
                            });
                            ui.painter().text(
                                skip_rect.center(),
                                Align2::CENTER_CENTER,
                                "Ohne Konto starten (Lokal & Live Radio)",
                                sfont_medium(13.5, scale),
                                p.text_secondary,
                            );
                            if skip_resp.has_focus() {
                                paint_focus_ring(
                                    ui.painter(),
                                    skip_rect,
                                    CornerRadius::same(8),
                                    p.focus_ring,
                                );
                            }
                            if skip_resp.clicked() {
                                app.dismiss_welcome = true;
                                app.persist_prefs();
                            }
                        });
                    });

                    vspace(ui, insets.bottom + 24.0);
                });
        });
}

// ============================================================================
// 2. STRICT SOURCE WORKSPACE SWITCHER (Zero Mixed Provider Catalogues!)
// ============================================================================

fn render_workspace_switcher(
    app: &mut MobileMusicApp,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    style: ChipStyle,
) {
    ScrollArea::horizontal()
        .id_salt(("ws_switcher", app.layout as u8, app.nav_tab as u8))
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let items = [
                    (ActiveWorkspace::LocalAndRadio, "Lokal & Radio"),
                    #[cfg(any(
                        feature = "provider-spotify-gated",
                        feature = "provider-spotify-live"
                    ))]
                    (ActiveWorkspace::Spotify, "Spotify"),
                    #[cfg(feature = "provider-youtube")]
                    (ActiveWorkspace::YouTube, "YouTube"),
                ];
                for (ws, label) in items {
                    if filter_chip(ui, label, app.workspace == ws, style, p, scale).clicked() {
                        app.switch_workspace(ws);
                    }
                    ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                }
                ui.allocate_exact_size(vec2(12.0, 1.0), Sense::hover());
            });
        });
}

// ============================================================================
// 3. LAYOUT A — LIBRARY (Swiss Console Teal, Adaptive Grid, Carousels)
// ============================================================================

fn render_library_layout(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    insets: SafeInsets,
    bottom_reserved: f32,
) {
    let usable_w = (ui.available_width() - insets.left - insets.right).max(240.0);
    match app.nav_tab {
        MobileNavTab::Home => {
            ScrollArea::vertical()
                .id_salt("lib_home_scroll")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    vspace(ui, insets.top + 8.0);
                    render_library_home(app, ctx, ui, p, scale, usable_w, insets.left);
                    vspace(ui, bottom_reserved + 20.0);
                });
        }
        MobileNavTab::Search => {
            vspace(ui, insets.top + 8.0);
            render_search_tab(
                app,
                ctx,
                ui,
                p,
                scale,
                usable_w,
                insets.left,
                bottom_reserved,
            );
        }
        MobileNavTab::Library => {
            vspace(ui, insets.top + 8.0);
            render_library_tab(
                app,
                ctx,
                ui,
                p,
                scale,
                usable_w,
                insets.left,
                bottom_reserved,
            );
        }
    }
}

fn render_library_home(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    usable_w: f32,
    left_inset: f32,
) {
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(left_inset + 12.0, MIN_TOUCH_TARGET_DP), Sense::hover());
        if avatar_button(
            ui,
            36.0,
            app.avatar_initial(),
            p,
            app.has_any_cloud_account(),
            "Profil und Konten",
        )
        .clicked()
        {
            app.profile_sheet_open = true;
        }
        ui.allocate_exact_size(vec2(6.0, 1.0), Sense::hover());
        render_workspace_switcher(app, ui, p, scale, ChipStyle::SolidPill);
    });

    vspace(ui, 10.0);
    render_loading_banner(app, ui, p, scale, usable_w, left_inset);
    render_provider_status_or_connect(app, ui, p, scale, usable_w, left_inset);

    let raw_shortcuts = app.build_shortcuts();
    let mut seen_pl_ids: HashSet<String> = HashSet::new();
    let mut seen_titles: HashSet<String> = HashSet::new();
    let shortcuts: Vec<_> = raw_shortcuts
        .into_iter()
        .filter(|item| {
            if let Some(ref pid) = item.playlist_id {
                if !seen_pl_ids.insert(pid.clone()) {
                    return false;
                }
            }
            let norm_title = item.title.trim().to_ascii_lowercase();
            seen_titles.insert(norm_title)
        })
        .collect();
    if !shortcuts.is_empty() {
        let cols: usize = if usable_w >= 840.0 {
            4
        } else if usable_w >= 560.0 {
            3
        } else {
            2
        };
        let gap = 8.0;
        let tile_w =
            ((usable_w - 32.0 - gap * (cols.saturating_sub(1) as f32)) / cols as f32).max(120.0);
        let tile_h = (56.0 * scale.max(1.0)).clamp(56.0, 72.0);
        let mut clicked_shortcut: Option<usize> = None;

        for (row_i, row_items) in shortcuts.chunks(cols).enumerate() {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(left_inset + 16.0, tile_h), Sense::hover());
                for (col_idx, item) in row_items.iter().enumerate() {
                    let (rect, resp) = ui.allocate_exact_size(vec2(tile_w, tile_h), Sense::click());
                    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &item.title));
                    if ui.is_rect_visible(rect) {
                        let fill = if resp.is_pointer_button_down_on() {
                            p.surface_3
                        } else {
                            p.surface_2
                        };
                        ui.painter().rect(
                            rect,
                            CornerRadius::same(8),
                            fill,
                            p.border_stroke(),
                            StrokeKind::Inside,
                        );
                        let art_rect = Rect::from_min_size(rect.left_top(), vec2(tile_h, tile_h));
                        if item.is_liked_tile {
                            paint_favorites_emblem(ui.painter(), art_rect, 8);
                        } else {
                            let art = app.artwork.get_or_fetch(
                                item.provider,
                                item.cover_url.as_deref(),
                                app.rt.as_ref(),
                                Some(ctx),
                                app.reduced_motion,
                            );
                            paint_cover_art(ui.painter(), art_rect, 8, art.as_ref(), &item.title);
                        }
                        let text_rect = Rect::from_min_max(
                            pos2(art_rect.right() + 8.0, rect.top() + 6.0),
                            pos2(rect.right() - 8.0, rect.bottom() - 6.0),
                        );
                        paint_two_line_text(
                            ui.painter(),
                            text_rect,
                            &item.title,
                            sfont_semibold(12.5, scale),
                            p.text_primary,
                        );
                        if resp.has_focus() {
                            paint_focus_ring(
                                ui.painter(),
                                rect,
                                CornerRadius::same(8),
                                p.focus_ring,
                            );
                        }
                    }
                    if resp.clicked() {
                        clicked_shortcut = Some(row_i * cols + col_idx);
                    }
                    if col_idx + 1 < row_items.len() {
                        ui.allocate_exact_size(vec2(gap, tile_h), Sense::hover());
                    }
                }
            });
            vspace(ui, gap);
        }
        if let Some(idx) = clicked_shortcut {
            if let Some(tile) = shortcuts.get(idx) {
                app.activate_shortcut(tile);
            }
        }
        vspace(ui, 16.0);
    }

    render_playlists_carousel(app, ctx, ui, p, scale, left_inset, 8);
    render_tracks_carousel(app, ctx, ui, p, scale, left_inset, 8);
    if app.workspace == ActiveWorkspace::LocalAndRadio {
        render_radio_carousel(app, ui, p, scale, left_inset);
    }
}

// ============================================================================
// 4. LAYOUT B — DISCOVERY (Swiss Console Cobalt, Outlined Chips, Adaptive Speed Dial)
// ============================================================================

fn render_discovery_layout(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    insets: SafeInsets,
    bottom_reserved: f32,
) {
    let usable_w = (ui.available_width() - insets.left - insets.right).max(240.0);
    match app.nav_tab {
        MobileNavTab::Home => {
            ScrollArea::vertical()
                .id_salt("disc_home_scroll")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    vspace(ui, insets.top + 8.0);
                    render_discovery_home(app, ctx, ui, p, scale, usable_w, insets.left);
                    vspace(ui, bottom_reserved + 20.0);
                });
        }
        MobileNavTab::Search => {
            vspace(ui, insets.top + 8.0);
            render_search_tab(
                app,
                ctx,
                ui,
                p,
                scale,
                usable_w,
                insets.left,
                bottom_reserved,
            );
        }
        MobileNavTab::Library => {
            vspace(ui, insets.top + 8.0);
            render_library_tab(
                app,
                ctx,
                ui,
                p,
                scale,
                usable_w,
                insets.left,
                bottom_reserved,
            );
        }
    }
}

fn render_discovery_home(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    usable_w: f32,
    left_inset: f32,
) {
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(left_inset + 16.0, MIN_TOUCH_TARGET_DP), Sense::hover());
        let (brand_r, _) = ui.allocate_exact_size(vec2(148.0, MIN_TOUCH_TARGET_DP), Sense::hover());
        let badge = Rect::from_center_size(
            pos2(brand_r.left() + 14.0, brand_r.center().y),
            vec2(28.0, 28.0),
        );
        ui.painter().rect(
            badge,
            CornerRadius::same(7),
            p.surface_2,
            p.border_stroke(),
            StrokeKind::Inside,
        );
        paint_icon(
            ui.painter(),
            badge.center(),
            15.0,
            Icon::MusicNote,
            p.accent,
        );
        ui.painter().text(
            pos2(badge.right() + 10.0, brand_r.center().y),
            Align2::LEFT_CENTER,
            "ZeroLog",
            sfont_bold(19.0, scale),
            p.text_primary,
        );

        let right_spacer = (usable_w - 32.0 - 148.0 - 104.0).max(4.0);
        ui.allocate_exact_size(vec2(right_spacer, MIN_TOUCH_TARGET_DP), Sense::hover());

        if circle_icon_button(
            ui,
            40.0,
            Color32::TRANSPARENT,
            Icon::Search,
            20.0,
            p.text_primary,
            "Suche öffnen",
            p.focus_ring,
        )
        .clicked()
        {
            app.nav_tab = MobileNavTab::Search;
        }
        ui.allocate_exact_size(vec2(6.0, 1.0), Sense::hover());
        if avatar_button(
            ui,
            34.0,
            app.avatar_initial(),
            p,
            app.has_any_cloud_account(),
            "Profil und Konten",
        )
        .clicked()
        {
            app.profile_sheet_open = true;
        }
    });

    vspace(ui, 6.0);
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(left_inset + 16.0, 1.0), Sense::hover());
        render_workspace_switcher(app, ui, p, scale, ChipStyle::OutlinedSurface);
    });

    vspace(ui, 12.0);
    render_loading_banner(app, ui, p, scale, usable_w, left_inset);
    render_provider_status_or_connect(app, ui, p, scale, usable_w, left_inset);

    // Accessible Library quick actions: Downloads & Import / Export (strictly >= 48 dp targets)
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(left_inset + 16.0, 1.0), Sense::hover());
        ui.allocate_ui(vec2((usable_w - 32.0).max(180.0), MIN_TOUCH_TARGET_DP), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if small_pill_button(
                    ui,
                    "Downloads",
                    p.surface_2,
                    p.text_primary,
                    Some(p.border_stroke()),
                    p.focus_ring,
                    scale,
                )
                .clicked()
                {
                    app.offline_sheet_open = true;
                }
                if small_pill_button(
                    ui,
                    "Import / Export",
                    p.surface_2,
                    p.text_primary,
                    Some(p.border_stroke()),
                    p.focus_ring,
                    scale,
                )
                .clicked()
                {
                    app.transfer_sheet_open = true;
                }
            });
        });
    });
    vspace(ui, 8.0);

    let mut deferred = None;
    let ws = app.workspace;
    let active_id = app.active_track_id.as_deref();
    let reduced_motion = app.reduced_motion;
    let rt = app.rt.as_ref();
    let tracks: &[Track] = match ws {
        ActiveWorkspace::LocalAndRadio => &app.local_tracks,
        #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
        ActiveWorkspace::Spotify => &app.spotify_tracks,
        #[cfg(feature = "provider-youtube")]
        ActiveWorkspace::YouTube => &app.yt_tracks,
    };

    if !tracks.is_empty() {
        // Adaptive Speed Dial Grid (3 cols portrait, 4-5 cols landscape)
        render_section_heading(ui, p, scale, left_inset, "Schnellauswahl", Some("KURZWAHL"));
        vspace(ui, 10.0);
        let cols: usize = if usable_w >= 840.0 {
            5
        } else if usable_w >= 560.0 {
            4
        } else {
            3
        };
        let gap = 8.0;
        let tile = ((usable_w - 32.0 - gap * (cols.saturating_sub(1) as f32)) / cols as f32)
            .clamp(86.0, 168.0);
        for (row_idx, row) in tracks.chunks(cols).take(3).enumerate() {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(left_inset + 16.0, tile), Sense::hover());
                for (ci, track) in row.iter().enumerate() {
                    let global_idx = row_idx * cols + ci;
                    let (rect, resp) = ui.allocate_exact_size(vec2(tile, tile), Sense::click());
                    resp.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, true, &track.title)
                    });
                    if ui.is_rect_visible(rect) {
                        let cover = crate::track_artwork_url(track);
                        let art = app.artwork.get_or_fetch(
                            track.id.provider,
                            cover,
                            rt,
                            Some(ctx),
                            reduced_motion,
                        );
                        paint_cover_art(ui.painter(), rect, 8, art.as_ref(), &track.title);
                        let scrim = Rect::from_min_max(
                            pos2(rect.left(), rect.bottom() - tile * 0.48),
                            rect.right_bottom(),
                        );
                        paint_vertical_gradient_2(
                            ui.painter(),
                            scrim,
                            Color32::TRANSPARENT,
                            Color32::from_rgba_unmultiplied(0x0E, 0x10, 0x14, 224),
                        );
                        paint_single_line_ellipsis(
                            ui.painter(),
                            pos2(
                                rect.left() + 6.0,
                                rect.bottom() - (20.0 * scale.max(1.0)).min(26.0),
                            ),
                            tile - 12.0,
                            &track.title,
                            sfont_semibold(11.5, scale),
                            Color32::from_rgb(0xF3, 0xF5, 0xF8),
                        );
                        if resp.has_focus() {
                            paint_focus_ring(
                                ui.painter(),
                                rect,
                                CornerRadius::same(8),
                                p.focus_ring,
                            );
                        }
                    }
                    if resp.clicked() {
                        deferred = Some(DeferredAction::PlayWorkspaceTrack(global_idx));
                    }
                    if ci + 1 < row.len() {
                        ui.allocate_exact_size(vec2(gap, tile), Sense::hover());
                    }
                }
            });
            vspace(ui, gap);
        }
        vspace(ui, 18.0);

        // 4-Row Horizontally-Paged Picks Shelf (zero catalog clone!)
        render_section_heading(
            ui,
            p,
            scale,
            left_inset,
            "Direkt abspielen",
            Some("AUSWAHL"),
        );
        vspace(ui, 10.0);
        let col_w = (usable_w * 0.82).clamp(260.0, 360.0);
        let row_h = (60.0 * scale.max(1.0)).clamp(60.0, 76.0);
        ScrollArea::horizontal()
            .id_salt("disc_4row_shelf")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.allocate_exact_size(vec2(left_inset + 16.0, 1.0), Sense::hover());
                    for (col_i, col_tracks) in tracks.chunks(4).take(4).enumerate() {
                        ui.allocate_ui(vec2(col_w, 4.0 * row_h), |ui| {
                            ui.vertical(|ui| {
                                for (inner_i, track) in col_tracks.iter().enumerate() {
                                    let idx = col_i * 4 + inner_i;
                                    if render_track_row_borrowed(
                                        &mut app.artwork,
                                        rt,
                                        ctx,
                                        reduced_motion,
                                        active_id,
                                        ui,
                                        p,
                                        scale,
                                        col_w,
                                        0.0,
                                        row_h,
                                        48.0,
                                        track,
                                        false,
                                    ) {
                                        deferred = Some(DeferredAction::PlayWorkspaceTrack(idx));
                                    }
                                }
                            });
                        });
                        ui.allocate_exact_size(vec2(12.0, 1.0), Sense::hover());
                    }
                });
            });
        vspace(ui, 20.0);
    }

    apply_deferred_action(app, deferred);

    render_playlists_carousel(app, ctx, ui, p, scale, left_inset, 8);
    if app.workspace == ActiveWorkspace::LocalAndRadio {
        render_radio_carousel(app, ui, p, scale, left_inset);
    }
}

// ============================================================================
// 5. LAYOUT C — CLASSIC (Swiss Console Amber, O(visible) 100k Virtualized Table)
// ============================================================================

fn render_classic_layout(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    insets: SafeInsets,
    bottom_reserved: f32,
) {
    let total_w = ui.available_width();
    let usable_w = (total_w - insets.left - insets.right).max(240.0);

    // Swiss Console Classic Toolbar (original geometric Equalizer emblem)
    let hdr_h = insets.top + 52.0;
    let (hdr_rect, _) = ui.allocate_exact_size(vec2(total_w, hdr_h), Sense::hover());
    ui.painter()
        .rect_filled(hdr_rect, CornerRadius::ZERO, p.surface_1);
    let bar_cy = hdr_rect.bottom() - 26.0;
    paint_icon(
        ui.painter(),
        pos2(insets.left + 28.0, bar_cy),
        20.0,
        Icon::Equalizer,
        p.accent,
    );
    ui.painter().text(
        pos2(insets.left + 48.0, bar_cy),
        Align2::LEFT_CENTER,
        "Classic",
        sfont_bold(19.0, scale),
        p.text_primary,
    );

    let search_hit = Rect::from_center_size(
        pos2(hdr_rect.right() - insets.right - 76.0, bar_cy),
        vec2(MIN_TOUCH_TARGET_DP, MIN_TOUCH_TARGET_DP),
    );
    let search_resp = ui.interact(search_hit, Id::new("cl_hdr_search"), Sense::click());
    search_resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Suche öffnen"));
    paint_icon(
        ui.painter(),
        search_hit.center(),
        19.0,
        Icon::Search,
        p.text_primary,
    );
    if search_resp.has_focus() {
        paint_focus_ring(
            ui.painter(),
            search_hit.shrink(4.0),
            CornerRadius::same(24),
            p.focus_ring,
        );
    }
    if search_resp.clicked() {
        app.nav_tab = MobileNavTab::Search;
    }

    let avatar_hit = Rect::from_center_size(
        pos2(hdr_rect.right() - insets.right - 28.0, bar_cy),
        vec2(MIN_TOUCH_TARGET_DP, MIN_TOUCH_TARGET_DP),
    );
    let avatar_resp = ui.interact(avatar_hit, Id::new("cl_hdr_avatar"), Sense::click());
    avatar_resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Profil und Konten"));
    ui.painter()
        .circle_filled(avatar_hit.center(), 16.0, p.accent);
    ui.painter().text(
        avatar_hit.center(),
        Align2::CENTER_CENTER,
        app.avatar_initial(),
        sfont_bold(13.0, 1.0),
        p.on_accent,
    );
    if avatar_resp.has_focus() {
        paint_focus_ring(
            ui.painter(),
            Rect::from_center_size(avatar_hit.center(), vec2(32.0, 32.0)),
            CornerRadius::same(255),
            p.focus_ring,
        );
    }
    if avatar_resp.clicked() {
        app.profile_sheet_open = true;
    }

    if app.nav_tab != MobileNavTab::Search {
        let (tab_rect, _) =
            ui.allocate_exact_size(vec2(total_w, MIN_TOUCH_TARGET_DP), Sense::hover());
        ui.painter()
            .rect_filled(tab_rect, CornerRadius::ZERO, p.surface_1);
        ui.painter().line_segment(
            [
                pos2(tab_rect.left(), tab_rect.bottom()),
                pos2(tab_rect.right(), tab_rect.bottom()),
            ],
            Stroke::new(1.0_f32, p.divider),
        );
        let tabs = [
            (ClassicSubTab::Tracks, "TITEL"),
            (ClassicSubTab::Playlists, "PLAYLISTS"),
            (ClassicSubTab::Radio, "RADIO"),
        ];
        let seg_w = usable_w / tabs.len() as f32;
        for (i, (sub, label)) in tabs.iter().enumerate() {
            let r = Rect::from_min_size(
                pos2(
                    tab_rect.left() + insets.left + seg_w * i as f32,
                    tab_rect.top(),
                ),
                vec2(seg_w, MIN_TOUCH_TARGET_DP),
            );
            let active = app.classic_sub_tab == *sub;
            let resp = ui.interact(r, Id::new(("cl_sub", i)), Sense::click());
            resp.widget_info(|| {
                WidgetInfo::selected(WidgetType::SelectableLabel, true, active, *label)
            });
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                *label,
                if active {
                    sfont_bold(12.5, scale)
                } else {
                    sfont_medium(12.5, scale)
                },
                if active { p.accent } else { p.text_secondary },
            );
            if active {
                let ind = Rect::from_min_max(
                    pos2(r.left() + 12.0, r.bottom() - 3.0),
                    pos2(r.right() - 12.0, r.bottom()),
                );
                ui.painter().rect_filled(ind, CornerRadius::ZERO, p.accent);
            }
            if resp.has_focus() {
                paint_focus_ring(
                    ui.painter(),
                    r.shrink(3.0),
                    CornerRadius::same(6),
                    p.focus_ring,
                );
            }
            if resp.clicked() {
                app.classic_sub_tab = *sub;
                app.nav_tab = MobileNavTab::Home;
            }
        }
    }

    if app.nav_tab == MobileNavTab::Search {
        vspace(ui, 8.0);
        render_search_tab(
            app,
            ctx,
            ui,
            p,
            scale,
            usable_w,
            insets.left,
            bottom_reserved,
        );
        return;
    }

    vspace(ui, 8.0);
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(insets.left + 16.0, 1.0), Sense::hover());
        render_workspace_switcher(app, ui, p, scale, ChipStyle::SolidPill);
    });
    vspace(ui, 8.0);
    render_loading_banner(app, ui, p, scale, usable_w, insets.left);

    match app.classic_sub_tab {
        ClassicSubTab::Tracks => {
            render_provider_status_or_connect(app, ui, p, scale, usable_w, insets.left);
            let list_h = (ui.available_height() - bottom_reserved).max(120.0);
            let row_h = (60.0 * scale.max(1.0)).clamp(60.0, 78.0);
            let mut deferred = None;

            let ws = app.workspace;
            let active_id = app.active_track_id.as_deref();
            let reduced_motion = app.reduced_motion;
            let rt = app.rt.as_ref();
            let tracks: &[Track] = match ws {
                ActiveWorkspace::LocalAndRadio => &app.local_tracks,
                #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
                ActiveWorkspace::Spotify => &app.spotify_tracks,
                #[cfg(feature = "provider-youtube")]
                ActiveWorkspace::YouTube => &app.yt_tracks,
            };

            if tracks.is_empty() {
                render_empty_state(ui, p, scale, insets.left, "Keine Titel in diesem Bereich.");
            } else {
                ScrollArea::vertical()
                    .id_salt(("cl_tracks_rows", ws as u8))
                    .max_height(list_h)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show_rows(ui, row_h, tracks.len(), |ui, range| {
                        for idx in range {
                            let track = &tracks[idx];
                            if render_track_row_borrowed(
                                &mut app.artwork,
                                rt,
                                ctx,
                                reduced_motion,
                                active_id,
                                ui,
                                p,
                                scale,
                                usable_w,
                                insets.left,
                                row_h,
                                44.0,
                                track,
                                true,
                            ) {
                                deferred = Some(DeferredAction::PlayWorkspaceTrack(idx));
                            }
                        }
                    });
            }
            apply_deferred_action(app, deferred);
        }
        ClassicSubTab::Playlists => {
            render_library_tab_body(
                app,
                ctx,
                ui,
                p,
                scale,
                usable_w,
                insets.left,
                bottom_reserved,
            );
        }
        ClassicSubTab::Radio => {
            let list_h = (ui.available_height() - bottom_reserved).max(120.0);
            let row_h = (62.0 * scale.max(1.0)).clamp(62.0, 78.0);
            let mut deferred = None;
            let stations = &app.stations;
            let active_id = app.active_track_id.as_deref();
            ScrollArea::vertical()
                .id_salt("cl_radio_rows")
                .max_height(list_h)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show_rows(ui, row_h, stations.len(), |ui, range| {
                    for idx in range {
                        let st = &stations[idx];
                        let (rect, resp) = ui.allocate_exact_size(
                            vec2(insets.left + usable_w, row_h),
                            Sense::click(),
                        );
                        resp.widget_info(|| {
                            WidgetInfo::labeled(WidgetType::Button, true, &st.name)
                        });
                        if ui.is_rect_visible(rect) {
                            let painter = ui.painter();
                            if resp.is_pointer_button_down_on() {
                                painter.rect_filled(rect, CornerRadius::ZERO, p.surface_1);
                            }
                            let is_active = active_id == Some(st.url.as_str());
                            let art_r = Rect::from_min_size(
                                pos2(
                                    rect.left() + insets.left + 16.0,
                                    rect.top() + (row_h - 44.0) * 0.5,
                                ),
                                vec2(44.0, 44.0),
                            );
                            // Fixed: single Icon::Radio fallback (zero double-painted MusicNote!)
                            paint_cover_art_with_fallback(
                                painter,
                                art_r,
                                6,
                                None,
                                &st.name,
                                Icon::Radio,
                            );
                            let tx = art_r.right() + 12.0;
                            let tw = (rect.right() - tx - 96.0).max(80.0);
                            paint_single_line_ellipsis(
                                painter,
                                pos2(tx, rect.top() + row_h * 0.18),
                                tw,
                                &st.name,
                                sfont_medium(14.5, scale),
                                if is_active { p.accent } else { p.text_primary },
                            );
                            paint_single_line_ellipsis(
                                painter,
                                pos2(tx, rect.top() + row_h * 0.54),
                                tw,
                                &st.genre,
                                sfont_regular(12.0, scale),
                                p.text_secondary,
                            );
                            painter.text(
                                pos2(rect.right() - 16.0, rect.center().y),
                                Align2::RIGHT_CENTER,
                                &st.bitrate,
                                sfont_mono(11.5, scale),
                                p.accent,
                            );
                            if resp.has_focus() {
                                paint_focus_ring(
                                    painter,
                                    rect.shrink(2.0),
                                    CornerRadius::same(6),
                                    p.focus_ring,
                                );
                            }
                        }
                        if resp.clicked() {
                            deferred = Some(DeferredAction::PlayRadio(idx));
                        }
                    }
                });
            apply_deferred_action(app, deferred);
        }
    }
}

// ============================================================================
// 6. SHARED PER-PROVIDER COMPONENTS (Wrapped Copy + Expired + 100k Lists)
// ============================================================================

fn render_empty_state(ui: &mut Ui, p: LookPalette, scale: f32, left_inset: f32, message: &str) {
    vspace(ui, 12.0);
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(left_inset + 16.0, 1.0), Sense::hover());
        ui.label(
            egui::RichText::new(message)
                .font(sfont_regular(13.5, scale))
                .color(p.text_secondary),
        );
    });
}

fn render_provider_status_or_connect(
    app: &mut MobileMusicApp,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    usable_w: f32,
    left_inset: f32,
) {
    #[cfg(any(
        feature = "provider-youtube",
        feature = "provider-spotify-gated",
        feature = "provider-spotify-live"
    ))]
    let cw = (usable_w - 32.0).max(200.0);
    #[cfg(not(any(
        feature = "provider-youtube",
        feature = "provider-spotify-gated",
        feature = "provider-spotify-live"
    )))]
    let _ = usable_w;
    match app.workspace {
        #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
        ActiveWorkspace::Spotify if !app.is_spotify_connected() => {
            let (badge_text, badge_col, note, primary_cta) = match &app.spotify_state {
                ConnectionState::Expired => (
                    "Sitzung abgelaufen",
                    p.warning,
                    "Deine Spotify-Sitzung ist abgelaufen (HTTP 401). Lokale Tokens & Metadaten wurden gelöscht — bitte erneut anmelden.",
                    "Neu anmelden",
                ),
                ConnectionState::Unavailable(m) => {
                    #[cfg(feature = "provider-spotify-live")]
                    let (badge, cta) = if app.effective_spotify_client_id().is_some() {
                        ("Bereit", "Connect Spotify")
                    } else {
                        ("Client ID fehlt", "OAuth Client ID einrichten")
                    };
                    #[cfg(not(feature = "provider-spotify-live"))]
                    let (badge, cta) = ("Freigabe ausstehend", "In Spotify öffnen");
                    (badge, p.warning, m.as_str(), cta)
                }
                ConnectionState::Denied(m) => ("Zugriff verweigert", p.danger, m.as_str(), "Erneut versuchen"),
                ConnectionState::Cancelled => (
                    "Abgebrochen",
                    p.text_secondary,
                    "Anmeldung abgebrochen. Du kannst dich jederzeit erneut verbinden oder Spotify direkt im Browser öffnen.",
                    "Connect Spotify",
                ),
                _ => (
                    "Getrennt",
                    p.text_secondary,
                    "Verbinde dein Spotify-Konto per offiziellem OAuth 2.0 PKCE.",
                    "Connect Spotify",
                ),
            };
            let (sp_acc, sp_on) = mode_accent(LayoutMode::Library, app.theme_mode);
            let mut do_connect = false;
            let mut do_open = false;
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(left_inset + 16.0, 1.0), Sense::hover());
                ui.vertical(|ui| {
                    ui.set_width(cw);
                    ui.set_max_width(cw);
                    egui::Frame::new()
                        .fill(p.surface_1)
                        .stroke(Stroke::new(
                            if p.is_high_contrast { 1.5_f32 } else { 1.0_f32 },
                            if matches!(
                                app.spotify_state,
                                ConnectionState::Expired | ConnectionState::Denied(_)
                            ) {
                                badge_col
                            } else {
                                p.border
                            },
                        ))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(egui::Margin::same(14))
                        .show(ui, |ui| {
                            let inner_w = (cw - 28.0).max(160.0);
                            ui.set_width(inner_w);
                            ui.set_max_width(inner_w);
                            // Row 1: Provider name + Status badge
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                                ui.label(
                                    egui::RichText::new("Spotify")
                                        .font(sfont_bold(15.5, scale))
                                        .color(p.text_primary),
                                );
                                ui.label(
                                    egui::RichText::new(badge_text)
                                        .font(sfont_semibold(12.0, scale))
                                        .color(badge_col),
                                );
                            });
                            vspace(ui, 6.0);
                            // Row 2: Wrapped description text
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(note)
                                        .font(sfont_regular(12.5, scale))
                                        .color(p.text_secondary),
                                )
                                .wrap(),
                            );
                            vspace(ui, 10.0);
                            // Row 3: Wrapped Connect CTA (>= 48 dp) + manual external link pill
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                                if small_pill_button(
                                    ui,
                                    primary_cta,
                                    sp_acc,
                                    sp_on,
                                    None,
                                    p.focus_ring,
                                    scale,
                                )
                                .clicked()
                                {
                                    do_connect = true;
                                }
                                if small_pill_button(
                                    ui,
                                    "Spotify öffnen",
                                    p.surface_2,
                                    p.text_primary,
                                    Some(p.border_stroke()),
                                    p.focus_ring,
                                    scale,
                                )
                                .clicked()
                                {
                                    do_open = true;
                                }
                            });
                        });
                });
            });
            if do_connect {
                app.start_spotify_one_click_login();
            } else if do_open {
                open_external_url("https://open.spotify.com/");
            }
            vspace(ui, 14.0);
        }
        #[cfg(feature = "provider-youtube")]
        ActiveWorkspace::YouTube if !app.is_youtube_connected() => {
            let (badge_text, badge_col, note, primary_cta) = match &app.youtube_state {
                ConnectionState::Expired => (
                    "Sitzung abgelaufen",
                    p.warning,
                    "Deine YouTube-Sitzung ist abgelaufen (HTTP 401). Lokale Tokens & Metadaten wurden gelöscht — bitte erneut anmelden.",
                    "Neu anmelden",
                ),
                ConnectionState::Unavailable(m) => {
                    if app.effective_youtube_client_id().is_some() {
                        ("Bereit", p.warning, m.as_str(), "Connect YouTube")
                    } else {
                        (
                            "Client ID fehlt",
                            p.warning,
                            m.as_str(),
                            "OAuth Client ID einrichten",
                        )
                    }
                }
                ConnectionState::Denied(m) => ("Zugriff verweigert", p.danger, m.as_str(), "Erneut versuchen"),
                ConnectionState::Cancelled => (
                    "Abgebrochen",
                    p.text_secondary,
                    "Anmeldung abgebrochen. Erneut verbinden oder YouTube Music direkt im Browser öffnen.",
                    "Connect YouTube",
                ),
                _ => (
                    "Getrennt",
                    p.text_secondary,
                    "Verbinde dein YouTube-Konto per offiziellem Google OAuth 2.0 PKCE.",
                    "Connect YouTube",
                ),
            };
            let (yt_acc, yt_on) = mode_accent(LayoutMode::Discovery, app.theme_mode);
            let mut do_connect = false;
            let mut do_open = false;
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(left_inset + 16.0, 1.0), Sense::hover());
                ui.vertical(|ui| {
                    ui.set_width(cw);
                    ui.set_max_width(cw);
                    egui::Frame::new()
                        .fill(p.surface_1)
                        .stroke(Stroke::new(
                            if p.is_high_contrast { 1.5_f32 } else { 1.0_f32 },
                            if matches!(
                                app.youtube_state,
                                ConnectionState::Expired | ConnectionState::Denied(_)
                            ) {
                                badge_col
                            } else {
                                p.border
                            },
                        ))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(egui::Margin::same(14))
                        .show(ui, |ui| {
                            let inner_w = (cw - 28.0).max(160.0);
                            ui.set_width(inner_w);
                            ui.set_max_width(inner_w);
                            // Row 1: Provider name + Status badge
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                                ui.label(
                                    egui::RichText::new("YouTube Music")
                                        .font(sfont_bold(15.5, scale))
                                        .color(p.text_primary),
                                );
                                ui.label(
                                    egui::RichText::new(badge_text)
                                        .font(sfont_semibold(12.0, scale))
                                        .color(badge_col),
                                );
                            });
                            vspace(ui, 6.0);
                            // Row 2: Wrapped description text
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(note)
                                        .font(sfont_regular(12.5, scale))
                                        .color(p.text_secondary),
                                )
                                .wrap(),
                            );
                            vspace(ui, 10.0);
                            // Row 3: Wrapped Connect CTA (>= 48 dp) + manual external link pill
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                                if small_pill_button(
                                    ui,
                                    primary_cta,
                                    yt_acc,
                                    yt_on,
                                    None,
                                    p.focus_ring,
                                    scale,
                                )
                                .clicked()
                                {
                                    do_connect = true;
                                }
                                if small_pill_button(
                                    ui,
                                    "YouTube öffnen",
                                    p.surface_2,
                                    p.text_primary,
                                    Some(p.border_stroke()),
                                    p.focus_ring,
                                    scale,
                                )
                                .clicked()
                                {
                                    do_open = true;
                                }
                            });
                        });
                });
            });
            if do_connect {
                app.start_youtube_one_click_login();
            } else if do_open {
                open_external_url("https://music.youtube.com/");
            }
            vspace(ui, 14.0);
        }
        ActiveWorkspace::LocalAndRadio if app.local_tracks.is_empty() => {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(left_inset + 16.0, 1.0), Sense::hover());
                if small_pill_button(
                    ui,
                    "Gerätemusik scannen",
                    p.surface_2,
                    p.text_primary,
                    Some(p.border_stroke()),
                    p.focus_ring,
                    scale,
                )
                .clicked()
                {
                    app.request_and_scan_local();
                }
            });
            vspace(ui, 12.0);
        }
        _ => {}
    }
}

fn render_playlists_carousel(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    left_inset: f32,
    radius: u8,
) {
    let ws = app.workspace;
    let playlists: &[nmp_core::Playlist] = match ws {
        ActiveWorkspace::LocalAndRadio => &[],
        #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
        ActiveWorkspace::Spotify => &app.spotify_playlists[..],
        #[cfg(feature = "provider-youtube")]
        ActiveWorkspace::YouTube => &app.yt_playlists[..],
    };
    if playlists.is_empty() {
        return;
    }
    render_section_heading(ui, p, scale, left_inset, "Deine Playlists", None);
    vspace(ui, 10.0);
    let mut deferred = None;
    let covers = &app.playlist_covers;
    let rt = app.rt.as_ref();
    let reduced_motion = app.reduced_motion;

    ScrollArea::horizontal()
        .id_salt(("pl_car", ws as u8))
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(left_inset + 16.0, 1.0), Sense::hover());
                let mut seen_pl_ids: HashSet<&str> = HashSet::new();
                for (idx, pl) in playlists.iter().enumerate().take(24) {
                    if !seen_pl_ids.insert(pl.id.opaque_id.as_str()) {
                        continue;
                    }
                    let cw = 148.0;
                    let ch = (198.0 + (scale - 1.0).max(0.0) * 24.0).min(230.0);
                    let (rect, resp) = ui.allocate_exact_size(vec2(cw, ch), Sense::click());
                    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &pl.name));
                    if ui.is_rect_visible(rect) {
                        let ar = Rect::from_min_size(rect.left_top(), vec2(cw, cw));
                        let cover = covers
                            .get(&(pl.id.provider, pl.id.opaque_id.clone()))
                            .map(String::as_str);
                        let art = app.artwork.get_or_fetch(
                            pl.id.provider,
                            cover,
                            rt,
                            Some(ctx),
                            reduced_motion,
                        );
                        paint_cover_art(ui.painter(), ar, radius, art.as_ref(), &pl.name);
                        paint_single_line_ellipsis(
                            ui.painter(),
                            pos2(rect.left(), ar.bottom() + 8.0),
                            cw,
                            &pl.name,
                            sfont_semibold(13.5, scale),
                            p.text_primary,
                        );
                        paint_single_line_ellipsis(
                            ui.painter(),
                            pos2(rect.left(), ar.bottom() + 28.0 * scale.max(1.0)),
                            cw,
                            pl.owner.as_deref().unwrap_or("Playlist"),
                            sfont_regular(12.0, scale),
                            p.text_secondary,
                        );
                        if resp.has_focus() {
                            paint_focus_ring(
                                ui.painter(),
                                ar,
                                CornerRadius::same(radius),
                                p.focus_ring,
                            );
                        }
                    }
                    if resp.clicked() {
                        deferred = Some(DeferredAction::OpenPlaylist(idx));
                    }
                    ui.allocate_exact_size(vec2(12.0, 1.0), Sense::hover());
                }
            });
        });
    apply_deferred_action(app, deferred);
    vspace(ui, 18.0);
}

fn render_tracks_carousel(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    left_inset: f32,
    radius: u8,
) {
    let ws = app.workspace;
    let tracks: &[Track] = match ws {
        ActiveWorkspace::LocalAndRadio => &app.local_tracks,
        #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
        ActiveWorkspace::Spotify => &app.spotify_tracks,
        #[cfg(feature = "provider-youtube")]
        ActiveWorkspace::YouTube => &app.yt_tracks,
    };
    if tracks.is_empty() {
        return;
    }
    let heading = match ws {
        ActiveWorkspace::LocalAndRadio => "Auf diesem Gerät",
        #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
        ActiveWorkspace::Spotify => "Spotify · Bibliothek",
        #[cfg(feature = "provider-youtube")]
        ActiveWorkspace::YouTube => "YouTube · Favoriten",
    };
    render_section_heading(ui, p, scale, left_inset, heading, None);
    vspace(ui, 10.0);

    let mut deferred = None;
    let active_id = app.active_track_id.as_deref();
    let rt = app.rt.as_ref();
    let reduced_motion = app.reduced_motion;

    ScrollArea::horizontal()
        .id_salt(("tr_car", ws as u8))
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(left_inset + 16.0, 1.0), Sense::hover());
                for (idx, track) in tracks.iter().enumerate().take(18) {
                    let cw = 148.0;
                    let ch = (198.0 + (scale - 1.0).max(0.0) * 24.0).min(230.0);
                    let (rect, resp) = ui.allocate_exact_size(vec2(cw, ch), Sense::click());
                    resp.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, true, &track.title)
                    });
                    if ui.is_rect_visible(rect) {
                        let ar = Rect::from_min_size(rect.left_top(), vec2(cw, cw));
                        let cover = crate::track_artwork_url(track);
                        let art = app.artwork.get_or_fetch(
                            track.id.provider,
                            cover,
                            rt,
                            Some(ctx),
                            reduced_motion,
                        );
                        paint_cover_art(ui.painter(), ar, radius, art.as_ref(), &track.title);
                        let active = active_id == Some(track.id.opaque_id.as_str());
                        paint_single_line_ellipsis(
                            ui.painter(),
                            pos2(rect.left(), ar.bottom() + 8.0),
                            cw,
                            &track.title,
                            sfont_semibold(13.5, scale),
                            if active { p.accent } else { p.text_primary },
                        );
                        paint_single_line_ellipsis(
                            ui.painter(),
                            pos2(rect.left(), ar.bottom() + 28.0 * scale.max(1.0)),
                            cw,
                            &track.artist,
                            sfont_regular(12.0, scale),
                            p.text_secondary,
                        );
                        if resp.has_focus() {
                            paint_focus_ring(
                                ui.painter(),
                                ar,
                                CornerRadius::same(radius),
                                p.focus_ring,
                            );
                        }
                    }
                    if resp.clicked() {
                        deferred = Some(DeferredAction::PlayWorkspaceTrack(idx));
                    }
                    ui.allocate_exact_size(vec2(12.0, 1.0), Sense::hover());
                }
            });
        });
    apply_deferred_action(app, deferred);
    vspace(ui, 18.0);
}

fn render_radio_carousel(
    app: &mut MobileMusicApp,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    left_inset: f32,
) {
    render_section_heading(ui, p, scale, left_inset, "Live Radio", None);
    vspace(ui, 10.0);
    let mut deferred = None;
    let stations = &app.stations;
    ScrollArea::horizontal()
        .id_salt("radio_car_shared")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(left_inset + 16.0, 1.0), Sense::hover());
                for (idx, st) in stations.iter().enumerate() {
                    let cw = 136.0;
                    let ch = (184.0 + (scale - 1.0).max(0.0) * 24.0).min(216.0);
                    let (rect, resp) = ui.allocate_exact_size(vec2(cw, ch), Sense::click());
                    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &st.name));
                    if ui.is_rect_visible(rect) {
                        let ar = Rect::from_min_size(rect.left_top(), vec2(cw, cw));
                        // Fixed: single Icon::Radio fallback (no double-painted MusicNote!)
                        paint_cover_art_with_fallback(
                            ui.painter(),
                            ar,
                            8,
                            None,
                            &st.name,
                            Icon::Radio,
                        );
                        paint_single_line_ellipsis(
                            ui.painter(),
                            pos2(rect.left(), ar.bottom() + 8.0),
                            cw,
                            &st.name,
                            sfont_semibold(13.0, scale),
                            p.text_primary,
                        );
                        paint_single_line_ellipsis(
                            ui.painter(),
                            pos2(rect.left(), ar.bottom() + 26.0 * scale.max(1.0)),
                            cw,
                            &st.genre,
                            sfont_regular(11.5, scale),
                            p.text_secondary,
                        );
                        if resp.has_focus() {
                            paint_focus_ring(ui.painter(), ar, CornerRadius::same(8), p.focus_ring);
                        }
                    }
                    if resp.clicked() {
                        deferred = Some(DeferredAction::PlayRadio(idx));
                    }
                    ui.allocate_exact_size(vec2(12.0, 1.0), Sense::hover());
                }
            });
        });
    apply_deferred_action(app, deferred);
}

#[allow(clippy::too_many_arguments)]
fn render_search_tab(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    usable_w: f32,
    left_inset: f32,
    bottom_reserved: f32,
) {
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(left_inset + 16.0, 1.0), Sense::hover());
        ui.label(
            egui::RichText::new("Suche")
                .font(sfont_bold(22.0, scale))
                .color(p.text_primary),
        );
    });
    vspace(ui, 8.0);
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(left_inset + 16.0, 1.0), Sense::hover());
        render_workspace_switcher(app, ui, p, scale, ChipStyle::SolidPill);
    });
    vspace(ui, 8.0);
    render_loading_banner(app, ui, p, scale, usable_w, left_inset);

    let bar_w = (usable_w - 32.0).max(160.0);
    let mut trigger = false;
    let mut clear_search = false;
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(left_inset + 16.0, MIN_TOUCH_TARGET_DP), Sense::hover());
        let (bar_rect, _) =
            ui.allocate_exact_size(vec2(bar_w, MIN_TOUCH_TARGET_DP), Sense::hover());
        ui.painter().rect(
            bar_rect,
            CornerRadius::same(12),
            p.surface_2,
            p.border_stroke(),
            StrokeKind::Inside,
        );
        paint_icon(
            ui.painter(),
            pos2(bar_rect.left() + 22.0, bar_rect.center().y),
            18.0,
            Icon::Search,
            p.text_secondary,
        );
        let clear_reserve = if app.search_query.is_empty() {
            14.0
        } else {
            52.0
        };
        let er = Rect::from_min_max(
            pos2(bar_rect.left() + 44.0, bar_rect.top() + 8.0),
            pos2(bar_rect.right() - clear_reserve, bar_rect.bottom() - 8.0),
        );
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(er), |ui| {
            let r = ui.add(
                TextEdit::singleline(&mut app.search_query)
                    .frame(false)
                    .font(sfont_medium(15.0, scale))
                    .text_color(p.text_primary)
                    .hint_text(
                        egui::RichText::new("Suchen im aktiven Dienst…")
                            .font(sfont_medium(15.0, scale))
                            .color(p.text_muted),
                    )
                    .desired_width(er.width()),
            );
            if r.has_focus() {
                paint_focus_ring(ui.painter(), bar_rect, CornerRadius::same(12), p.focus_ring);
            }
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                trigger = true;
            }
        });
        if !app.search_query.is_empty() {
            let clr_r = Rect::from_center_size(
                pos2(bar_rect.right() - 24.0, bar_rect.center().y),
                vec2(MIN_TOUCH_TARGET_DP, MIN_TOUCH_TARGET_DP),
            );
            let clr_resp = ui.interact(clr_r, Id::new("search_clear_btn"), Sense::click());
            clr_resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Suche leeren"));
            paint_icon(
                ui.painter(),
                clr_r.center(),
                16.0,
                Icon::Close,
                p.text_secondary,
            );
            if clr_resp.clicked() {
                clear_search = true;
            }
        }
    });

    if clear_search {
        app.search_query.clear();
        app.ensure_search_cache();
    }

    if !app.search_query.trim().is_empty() && app.workspace != ActiveWorkspace::LocalAndRadio {
        vspace(ui, 6.0);
        ui.horizontal(|ui| {
            ui.allocate_exact_size(vec2(left_inset + 16.0, 1.0), Sense::hover());
            if small_pill_button(
                ui,
                "Suchen",
                p.accent,
                p.on_accent,
                None,
                p.focus_ring,
                scale,
            )
            .clicked()
            {
                trigger = true;
            }
        });
    }
    if trigger {
        app.run_workspace_search();
    }

    app.ensure_search_cache();
    vspace(ui, 8.0);

    let count = app.search_result_len();
    let list_h = (ui.available_height() - bottom_reserved).max(120.0);
    let row_h = (62.0 * scale.max(1.0)).clamp(62.0, 78.0);
    let show_mono = app.layout == LayoutMode::Classic;

    if count == 0 {
        let msg = if app.search_query.trim().is_empty() {
            "Gib einen Suchbegriff für den aktiven Dienst ein."
        } else {
            "Keine Treffer gefunden."
        };
        render_empty_state(ui, p, scale, left_inset, msg);
        return;
    }

    let mut deferred = None;
    let active_id = app.active_track_id.as_deref();
    let reduced_motion = app.reduced_motion;
    let rt = app.rt.as_ref();
    let remote = match app.workspace {
        ActiveWorkspace::LocalAndRadio => &app.local_search_results[..],
        #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
        ActiveWorkspace::Spotify => &app.spotify_search_results[..],
        #[cfg(feature = "provider-youtube")]
        ActiveWorkspace::YouTube => &app.youtube_search_results[..],
    };
    let ws_tracks = match app.workspace {
        ActiveWorkspace::LocalAndRadio => &app.local_tracks[..],
        #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
        ActiveWorkspace::Spotify => &app.spotify_tracks[..],
        #[cfg(feature = "provider-youtube")]
        ActiveWorkspace::YouTube => &app.yt_tracks[..],
    };
    let cached_indices = &app.cached_search_indices[..];

    ScrollArea::vertical()
        .id_salt(("search_results_rows", app.workspace as u8))
        .max_height(list_h)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show_rows(ui, row_h, count, |ui, range| {
            for row_idx in range {
                let track = if !remote.is_empty() {
                    remote.get(row_idx)
                } else {
                    cached_indices
                        .get(row_idx)
                        .and_then(|&ti| ws_tracks.get(ti))
                };
                if let Some(track) = track {
                    if render_track_row_borrowed(
                        &mut app.artwork,
                        rt,
                        ctx,
                        reduced_motion,
                        active_id,
                        ui,
                        p,
                        scale,
                        usable_w,
                        left_inset,
                        row_h,
                        48.0,
                        track,
                        show_mono,
                    ) {
                        deferred = Some(DeferredAction::PlaySearchTrack(row_idx));
                    }
                }
            }
        });
    apply_deferred_action(app, deferred);
}

#[allow(clippy::too_many_arguments)]
fn render_library_tab(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    usable_w: f32,
    left_inset: f32,
    bottom_reserved: f32,
) {
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(left_inset + 16.0, MIN_TOUCH_TARGET_DP), Sense::hover());
        let (title_r, _) = ui.allocate_exact_size(
            vec2((usable_w - 84.0).max(140.0), MIN_TOUCH_TARGET_DP),
            Sense::hover(),
        );
        ui.painter().text(
            title_r.left_center(),
            Align2::LEFT_CENTER,
            "Bibliothek",
            sfont_bold(22.0, scale),
            p.text_primary,
        );
        if circle_icon_button(
            ui,
            40.0,
            p.surface_2,
            Icon::Settings,
            18.0,
            p.text_primary,
            "Einstellungen",
            p.focus_ring,
        )
        .clicked()
        {
            app.settings_sheet_open = true;
        }
    });
    vspace(ui, 4.0);
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(left_inset + 16.0, 1.0), Sense::hover());
        render_workspace_switcher(app, ui, p, scale, ChipStyle::SolidPill);
    });
    vspace(ui, 8.0);
    render_loading_banner(app, ui, p, scale, usable_w, left_inset);
    render_library_tab_body(
        app,
        ctx,
        ui,
        p,
        scale,
        usable_w,
        left_inset,
        bottom_reserved,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_library_tab_body(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    usable_w: f32,
    left_inset: f32,
    bottom_reserved: f32,
) {
    render_provider_status_or_connect(app, ui, p, scale, usable_w, left_inset);

    // Accessible Library quick actions: Downloads & Import / Export (strictly >= 48 dp targets)
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(left_inset + 16.0, 1.0), Sense::hover());
        ui.allocate_ui(vec2((usable_w - 32.0).max(180.0), MIN_TOUCH_TARGET_DP), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if small_pill_button(
                    ui,
                    "Downloads",
                    p.surface_2,
                    p.text_primary,
                    Some(p.border_stroke()),
                    p.focus_ring,
                    scale,
                )
                .clicked()
                {
                    app.offline_sheet_open = true;
                }
                if small_pill_button(
                    ui,
                    "Import / Export",
                    p.surface_2,
                    p.text_primary,
                    Some(p.border_stroke()),
                    p.focus_ring,
                    scale,
                )
                .clicked()
                {
                    app.transfer_sheet_open = true;
                }
            });
        });
    });
    vspace(ui, 8.0);

    let mut deferred = None;
    let show_mono = app.layout == LayoutMode::Classic;

    if app.workspace == ActiveWorkspace::LocalAndRadio {
        app.ensure_local_albums_cache();

        // Local Album Drill-In View
        if let Some(album_name) = app.open_local_album.clone() {
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(left_inset + 8.0, MIN_TOUCH_TARGET_DP), Sense::hover());
                if circle_icon_button(
                    ui,
                    40.0,
                    Color32::TRANSPARENT,
                    Icon::ChevronLeft,
                    20.0,
                    p.text_primary,
                    "Zurück zu Alben",
                    p.focus_ring,
                )
                .clicked()
                {
                    app.open_local_album = None;
                }
                ui.allocate_exact_size(vec2(6.0, 1.0), Sense::hover());
                let (tr, _) = ui.allocate_exact_size(
                    vec2((usable_w - 80.0).max(120.0), MIN_TOUCH_TARGET_DP),
                    Sense::hover(),
                );
                paint_single_line_ellipsis(
                    ui.painter(),
                    pos2(tr.left(), tr.center().y - 10.0),
                    tr.width(),
                    &album_name,
                    sfont_bold(17.0, scale),
                    p.text_primary,
                );
            });
            vspace(ui, 6.0);

            let list_h = (ui.available_height() - bottom_reserved).max(120.0);
            let row_h = (62.0 * scale.max(1.0)).clamp(62.0, 78.0);
            let active_id = app.active_track_id.as_deref();
            let reduced_motion = app.reduced_motion;
            let rt = app.rt.as_ref();
            let indices: &[usize] = app
                .local_albums_cache
                .iter()
                .find(|a| a.title == album_name)
                .map(|a| a.track_indices.as_slice())
                .unwrap_or(&[]);
            let local_tracks = &app.local_tracks[..];

            ScrollArea::vertical()
                .id_salt("local_album_detail_rows")
                .max_height(list_h)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show_rows(ui, row_h, indices.len(), |ui, range| {
                    for row_idx in range {
                        if let Some(track) = local_tracks.get(indices[row_idx]) {
                            if render_track_row_borrowed(
                                &mut app.artwork,
                                rt,
                                ctx,
                                reduced_motion,
                                active_id,
                                ui,
                                p,
                                scale,
                                usable_w,
                                left_inset,
                                row_h,
                                46.0,
                                track,
                                show_mono,
                            ) {
                                deferred = Some(DeferredAction::PlayLocalAlbumTrack {
                                    album: album_name.clone(),
                                    row_idx,
                                });
                            }
                        }
                    }
                });
            apply_deferred_action(app, deferred);
            return;
        }

        // Local Library Sub-Switcher: Tracks vs Albums + Rescan button
        let track_lbl = format!("Titel ({})", app.local_tracks.len());
        let album_lbl = format!("Alben ({})", app.local_albums().len());
        ui.horizontal(|ui| {
            ui.allocate_exact_size(vec2(left_inset + 16.0, 1.0), Sense::hover());
            if filter_chip(
                ui,
                &track_lbl,
                app.local_library_view == LocalLibraryView::Tracks,
                ChipStyle::OutlinedSurface,
                p,
                scale,
            )
            .clicked()
            {
                app.local_library_view = LocalLibraryView::Tracks;
            }
            ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
            if filter_chip(
                ui,
                &album_lbl,
                app.local_library_view == LocalLibraryView::Albums,
                ChipStyle::OutlinedSurface,
                p,
                scale,
            )
            .clicked()
            {
                app.local_library_view = LocalLibraryView::Albums;
            }
            ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
            if small_pill_button(
                ui,
                "Scannen",
                p.surface_2,
                p.text_primary,
                Some(p.border_stroke()),
                p.focus_ring,
                scale,
            )
            .clicked()
            {
                app.request_and_scan_local();
            }
        });
        vspace(ui, 8.0);

        let list_h = (ui.available_height() - bottom_reserved).max(120.0);
        let row_h = (64.0 * scale.max(1.0)).clamp(64.0, 80.0);

        match app.local_library_view {
            LocalLibraryView::Tracks => {
                if app.local_tracks.is_empty() {
                    render_empty_state(
                        ui,
                        p,
                        scale,
                        left_inset,
                        "Noch keine lokalen Titel gefunden. Tippe auf \"Scannen\".",
                    );
                } else {
                    let active_id = app.active_track_id.as_deref();
                    let reduced_motion = app.reduced_motion;
                    let rt = app.rt.as_ref();
                    let tracks = &app.local_tracks[..];
                    ScrollArea::vertical()
                        .id_salt("local_lib_tracks_rows")
                        .max_height(list_h)
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show_rows(ui, row_h, tracks.len(), |ui, range| {
                            for idx in range {
                                let track = &tracks[idx];
                                if render_track_row_borrowed(
                                    &mut app.artwork,
                                    rt,
                                    ctx,
                                    reduced_motion,
                                    active_id,
                                    ui,
                                    p,
                                    scale,
                                    usable_w,
                                    left_inset,
                                    row_h,
                                    48.0,
                                    track,
                                    show_mono,
                                ) {
                                    deferred = Some(DeferredAction::PlayWorkspaceTrack(idx));
                                }
                            }
                        });
                }
            }
            LocalLibraryView::Albums => {
                let albums = app.local_albums();
                if albums.is_empty() {
                    render_empty_state(
                        ui,
                        p,
                        scale,
                        left_inset,
                        "Noch keine lokalen Alben gefunden.",
                    );
                } else {
                    ScrollArea::vertical()
                        .id_salt("local_lib_albums_rows")
                        .max_height(list_h)
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show_rows(ui, row_h, albums.len(), |ui, range| {
                            for idx in range {
                                let album = &albums[idx];
                                let (rect, resp) = ui.allocate_exact_size(
                                    vec2(left_inset + usable_w, row_h),
                                    Sense::click(),
                                );
                                resp.widget_info(|| {
                                    WidgetInfo::labeled(WidgetType::Button, true, &album.title)
                                });
                                if ui.is_rect_visible(rect) {
                                    let painter = ui.painter();
                                    if resp.is_pointer_button_down_on() {
                                        painter.rect_filled(rect, CornerRadius::ZERO, p.surface_1);
                                    }
                                    let art_r = Rect::from_min_size(
                                        pos2(
                                            rect.left() + left_inset + 16.0,
                                            rect.top() + (row_h - 48.0) * 0.5,
                                        ),
                                        vec2(48.0, 48.0),
                                    );
                                    paint_cover_art(painter, art_r, 6, None, &album.title);
                                    let tx = art_r.right() + 12.0;
                                    let tw = (rect.right() - tx - 44.0).max(80.0);
                                    paint_single_line_ellipsis(
                                        painter,
                                        pos2(tx, rect.top() + row_h * 0.18),
                                        tw,
                                        &album.title,
                                        sfont_semibold(14.5, scale),
                                        p.text_primary,
                                    );
                                    let sub = format!(
                                        "{} · {} Titel",
                                        album.artist,
                                        album.track_indices.len()
                                    );
                                    paint_single_line_ellipsis(
                                        painter,
                                        pos2(tx, rect.top() + row_h * 0.54),
                                        tw,
                                        &sub,
                                        sfont_regular(12.5, scale),
                                        p.text_secondary,
                                    );
                                    paint_icon(
                                        painter,
                                        pos2(rect.right() - 24.0, rect.center().y),
                                        15.0,
                                        Icon::ChevronRight,
                                        p.text_muted,
                                    );
                                    if resp.has_focus() {
                                        paint_focus_ring(
                                            painter,
                                            rect.shrink(2.0),
                                            CornerRadius::same(6),
                                            p.focus_ring,
                                        );
                                    }
                                }
                                if resp.clicked() {
                                    deferred =
                                        Some(DeferredAction::OpenLocalAlbum(album.title.clone()));
                                }
                            }
                        });
                }
            }
        }

        apply_deferred_action(app, deferred);
        #[cfg(any(
            feature = "provider-youtube",
            feature = "provider-spotify-gated",
            feature = "provider-spotify-live"
        ))]
        return;
    }

    #[cfg(any(
        feature = "provider-youtube",
        feature = "provider-spotify-gated",
        feature = "provider-spotify-live"
    ))]
    {
        // Cloud Library: Playlists & Tracks both virtualized with `show_rows`!
        let pl_len = app.workspace_playlists().len();
        let tr_len = app.workspace_tracks().len();
        let pl_lbl = format!("Playlists ({pl_len})");
        let tr_lbl = format!("Titel ({tr_len})");
        ui.horizontal(|ui| {
            ui.allocate_exact_size(vec2(left_inset + 16.0, 1.0), Sense::hover());
            if filter_chip(
                ui,
                &pl_lbl,
                app.cloud_library_view == CloudLibraryView::Playlists,
                ChipStyle::OutlinedSurface,
                p,
                scale,
            )
            .clicked()
            {
                app.cloud_library_view = CloudLibraryView::Playlists;
            }
            ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
            if filter_chip(
                ui,
                &tr_lbl,
                app.cloud_library_view == CloudLibraryView::Tracks,
                ChipStyle::OutlinedSurface,
                p,
                scale,
            )
            .clicked()
            {
                app.cloud_library_view = CloudLibraryView::Tracks;
            }
        });
        vspace(ui, 8.0);

        let list_h = (ui.available_height() - bottom_reserved).max(120.0);
        let ws = app.workspace;
        let reduced_motion = app.reduced_motion;
        let rt = app.rt.as_ref();

        match app.cloud_library_view {
            CloudLibraryView::Playlists => {
                let row_h = (68.0 * scale.max(1.0)).clamp(68.0, 84.0);
                let playlists: &[nmp_core::Playlist] = match ws {
                    #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
                    ActiveWorkspace::Spotify => &app.spotify_playlists[..],
                    #[cfg(feature = "provider-youtube")]
                    ActiveWorkspace::YouTube => &app.yt_playlists[..],
                    ActiveWorkspace::LocalAndRadio => &[],
                };
                let covers = &app.playlist_covers;
                if playlists.is_empty() {
                    render_empty_state(ui, p, scale, left_inset, "Keine Playlists vorhanden.");
                } else {
                    ScrollArea::vertical()
                        .id_salt(("cloud_lib_pl_rows", ws as u8))
                        .max_height(list_h)
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show_rows(ui, row_h, playlists.len(), |ui, range| {
                            for idx in range {
                                let pl = &playlists[idx];
                                let (rect, resp) = ui.allocate_exact_size(
                                    vec2(left_inset + usable_w, row_h),
                                    Sense::click(),
                                );
                                resp.widget_info(|| {
                                    WidgetInfo::labeled(WidgetType::Button, true, &pl.name)
                                });
                                if ui.is_rect_visible(rect) {
                                    let painter = ui.painter();
                                    if resp.is_pointer_button_down_on() {
                                        painter.rect_filled(rect, CornerRadius::ZERO, p.surface_1);
                                    }
                                    let art_r = Rect::from_min_size(
                                        pos2(
                                            rect.left() + left_inset + 16.0,
                                            rect.top() + (row_h - 52.0) * 0.5,
                                        ),
                                        vec2(52.0, 52.0),
                                    );
                                    let cover = covers
                                        .get(&(pl.id.provider, pl.id.opaque_id.clone()))
                                        .map(String::as_str);
                                    let art = app.artwork.get_or_fetch(
                                        pl.id.provider,
                                        cover,
                                        rt,
                                        Some(ctx),
                                        reduced_motion,
                                    );
                                    paint_cover_art(painter, art_r, 6, art.as_ref(), &pl.name);
                                    let tx = art_r.right() + 12.0;
                                    let tw = (rect.right() - tx - 32.0).max(80.0);
                                    paint_single_line_ellipsis(
                                        painter,
                                        pos2(tx, rect.top() + row_h * 0.20),
                                        tw,
                                        &pl.name,
                                        sfont_semibold(15.0, scale),
                                        p.text_primary,
                                    );
                                    paint_single_line_ellipsis(
                                        painter,
                                        pos2(tx, rect.top() + row_h * 0.56),
                                        tw,
                                        pl.owner.as_deref().unwrap_or("Playlist"),
                                        sfont_regular(12.5, scale),
                                        p.text_secondary,
                                    );
                                    if resp.has_focus() {
                                        paint_focus_ring(
                                            painter,
                                            rect.shrink(2.0),
                                            CornerRadius::same(6),
                                            p.focus_ring,
                                        );
                                    }
                                }
                                if resp.clicked() {
                                    deferred = Some(DeferredAction::OpenPlaylist(idx));
                                }
                            }
                        });
                }
            }
            CloudLibraryView::Tracks => {
                let row_h = (62.0 * scale.max(1.0)).clamp(62.0, 78.0);
                let active_id = app.active_track_id.as_deref();
                let tracks: &[Track] = match ws {
                    #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
                    ActiveWorkspace::Spotify => &app.spotify_tracks[..],
                    #[cfg(feature = "provider-youtube")]
                    ActiveWorkspace::YouTube => &app.yt_tracks[..],
                    ActiveWorkspace::LocalAndRadio => &[],
                };
                if tracks.is_empty() {
                    render_empty_state(ui, p, scale, left_inset, "Keine Titel synchronisiert.");
                } else {
                    ScrollArea::vertical()
                        .id_salt(("cloud_lib_tr_rows", ws as u8))
                        .max_height(list_h)
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show_rows(ui, row_h, tracks.len(), |ui, range| {
                            for idx in range {
                                let track = &tracks[idx];
                                if render_track_row_borrowed(
                                    &mut app.artwork,
                                    rt,
                                    ctx,
                                    reduced_motion,
                                    active_id,
                                    ui,
                                    p,
                                    scale,
                                    usable_w,
                                    left_inset,
                                    row_h,
                                    48.0,
                                    track,
                                    show_mono,
                                ) {
                                    deferred = Some(DeferredAction::PlayWorkspaceTrack(idx));
                                }
                            }
                        });
                }
            }
        }

        apply_deferred_action(app, deferred);
    }
}

#[allow(clippy::too_many_arguments)]
fn render_playlist_detail(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    pl_idx: usize,
    insets: SafeInsets,
    bottom_reserved: f32,
) {
    let Some((pl_name, pl_id, pl_provider)) = app
        .workspace_playlists()
        .get(pl_idx)
        .map(|pl| (pl.name.clone(), pl.id.opaque_id.clone(), pl.id.provider))
    else {
        app.open_playlist_index = None;
        return;
    };

    let usable_w = (ui.available_width() - insets.left - insets.right).max(240.0);
    let compact_hdr = ui.available_height() < 520.0;
    let cover_owned = app
        .playlist_cover_url(pl_provider, &pl_id)
        .map(ToString::to_string);
    let dom = app
        .artwork
        .dominant_for(pl_provider, cover_owned.as_deref())
        .unwrap_or_else(|| crate::theme::fallback_art_colors(&pl_name).0);

    let hero_h = insets.top + if compact_hdr { 132.0 } else { 220.0 };
    let hero_rect = Rect::from_min_size(ui.cursor().left_top(), vec2(ui.available_width(), hero_h));
    if !p.is_high_contrast {
        paint_vertical_gradient_3(
            ui.painter(),
            hero_rect,
            blend_color(p.bg, dom, if p.is_dark { 0.42 } else { 0.16 }),
            blend_color(p.bg, dom, if p.is_dark { 0.16 } else { 0.06 }),
            0.60,
            p.bg,
        );
    }

    vspace(ui, insets.top + 6.0);
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(insets.left + 8.0, MIN_TOUCH_TARGET_DP), Sense::hover());
        if circle_icon_button(
            ui,
            40.0,
            Color32::TRANSPARENT,
            Icon::ChevronLeft,
            22.0,
            p.text_primary,
            "Zurück",
            p.focus_ring,
        )
        .clicked()
        {
            app.open_playlist_index = None;
        }
    });

    let art_size = if compact_hdr { 64.0 } else { 96.0 };
    let mut play_first = false;
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(insets.left + 16.0, art_size), Sense::hover());
        let (art_rect, _) = ui.allocate_exact_size(vec2(art_size, art_size), Sense::hover());
        let art = app.artwork.get_or_fetch(
            pl_provider,
            cover_owned.as_deref(),
            app.rt.as_ref(),
            Some(ctx),
            app.reduced_motion,
        );
        paint_cover_art(ui.painter(), art_rect, 8, art.as_ref(), &pl_name);
        ui.allocate_exact_size(vec2(14.0, 1.0), Sense::hover());
        let meta_w = (usable_w - art_size - 116.0).max(100.0);
        ui.allocate_ui(vec2(meta_w, art_size), |ui| {
            ui.vertical(|ui| {
                vspace(ui, (art_size * 0.18).max(4.0));
                let (tr, _) =
                    ui.allocate_exact_size(vec2(meta_w, 28.0 * scale.max(1.0)), Sense::hover());
                paint_single_line_ellipsis(
                    ui.painter(),
                    tr.left_top(),
                    meta_w,
                    &pl_name,
                    sfont_bold(19.0, scale),
                    p.text_primary,
                );
                ui.label(
                    egui::RichText::new(format!("{} Titel", app.active_playlist_tracks.len()))
                        .font(sfont_regular(13.0, scale))
                        .color(p.text_secondary),
                );
            });
        });
        if circle_icon_button(
            ui,
            50.0,
            p.accent,
            Icon::Play,
            20.0,
            p.on_accent,
            "Playlist abspielen",
            p.focus_ring,
        )
        .clicked()
        {
            play_first = true;
        }
    });
    if play_first && !app.active_playlist_tracks.is_empty() {
        app.play_playlist_track_at(0);
    }

    vspace(ui, 8.0);
    render_loading_banner(app, ui, p, scale, usable_w, insets.left);

    let list_h = (ui.available_height() - bottom_reserved).max(120.0);
    let row_h = (62.0 * scale.max(1.0)).clamp(62.0, 78.0);
    let show_mono = app.layout == LayoutMode::Classic;
    let mut deferred = None;

    let active_id = app.active_track_id.as_deref();
    let reduced_motion = app.reduced_motion;
    let rt = app.rt.as_ref();
    let tracks = &app.active_playlist_tracks[..];

    if tracks.is_empty() {
        render_empty_state(
            ui,
            p,
            scale,
            insets.left,
            "Keine Titel in dieser Playlist geladen.",
        );
    } else {
        ScrollArea::vertical()
            .id_salt(("playlist_detail_rows", pl_idx))
            .max_height(list_h)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show_rows(ui, row_h, tracks.len(), |ui, range| {
                for idx in range {
                    let track = &tracks[idx];
                    if render_track_row_borrowed(
                        &mut app.artwork,
                        rt,
                        ctx,
                        reduced_motion,
                        active_id,
                        ui,
                        p,
                        scale,
                        usable_w,
                        insets.left,
                        row_h,
                        48.0,
                        track,
                        show_mono,
                    ) {
                        deferred = Some(DeferredAction::PlayPlaylistTrack(idx));
                    }
                }
            });
    }
    apply_deferred_action(app, deferred);
}

/// Zero-clone track row renderer operating directly on borrowed `&Track` inside `show_rows`.
#[allow(clippy::too_many_arguments)]
fn render_track_row_borrowed(
    artwork: &mut ArtworkPipeline,
    rt: Option<&tokio::runtime::Runtime>,
    ctx: &egui::Context,
    reduced_motion: bool,
    active_track_id: Option<&str>,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    usable_w: f32,
    left_inset: f32,
    row_h: f32,
    art_size: f32,
    track: &Track,
    show_mono_meta: bool,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(left_inset + usable_w, row_h), Sense::click());
    resp.widget_info(|| {
        WidgetInfo::labeled(
            WidgetType::Button,
            true,
            format!("{} — {}", track.title, track.artist),
        )
    });
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if resp.is_pointer_button_down_on() {
            painter.rect_filled(rect, CornerRadius::ZERO, p.surface_1);
        }
        let left_pad = left_inset + if usable_w < 360.0 { 4.0 } else { 16.0 };
        let art_y = rect.top() + (row_h - art_size) * 0.5;
        let art_rect = Rect::from_min_size(
            pos2(rect.left() + left_pad, art_y),
            vec2(art_size, art_size),
        );
        let cover = crate::track_artwork_url(track);
        let art = artwork.get_or_fetch(track.id.provider, cover, rt, Some(ctx), reduced_motion);
        paint_cover_art(
            painter,
            art_rect,
            if show_mono_meta { 4 } else { 6 },
            art.as_ref(),
            &track.title,
        );

        let is_active = active_track_id == Some(track.id.opaque_id.as_str());
        let title_col = if is_active { p.accent } else { p.text_primary };
        let right_reserve = if show_mono_meta { 92.0 } else { 24.0 };
        let text_x = art_rect.right() + 12.0;
        let text_w = (rect.right() - text_x - right_reserve).max(80.0);

        paint_single_line_ellipsis(
            painter,
            pos2(text_x, rect.top() + row_h * 0.17),
            text_w,
            &track.title,
            sfont_medium(14.5, scale),
            title_col,
        );
        paint_single_line_ellipsis(
            painter,
            pos2(text_x, rect.top() + row_h * 0.54),
            text_w,
            &track.artist,
            sfont_regular(12.5, scale),
            p.text_secondary,
        );

        if show_mono_meta {
            let dur = if track.duration_ms > 0 {
                format_duration_ms(track.duration_ms)
            } else {
                "--:--".to_string()
            };
            painter.text(
                pos2(rect.right() - 16.0, rect.top() + row_h * 0.32),
                Align2::RIGHT_CENTER,
                dur,
                sfont_mono_medium(11.5, scale),
                p.text_secondary,
            );
            let badge = match track.id.provider {
                #[cfg(feature = "provider-youtube")]
                ProviderId::YouTubeMusic => "YT",
                #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
                ProviderId::Spotify => "SPOT",
                ProviderId::Local => track.codec.as_deref().unwrap_or("PCM"),
                _ => "AUDIO",
            };
            // Enforces >= 11.5 dp * font_scale minimum readable text size!
            painter.text(
                pos2(rect.right() - 16.0, rect.top() + row_h * 0.68),
                Align2::RIGHT_CENTER,
                badge,
                sfont_mono(11.5, scale),
                p.text_muted,
            );
        }

        if resp.has_focus() {
            paint_focus_ring(
                painter,
                rect.shrink(2.0),
                CornerRadius::same(6),
                p.focus_ring,
            );
        }
    }
    resp.clicked()
}

fn render_section_heading(
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    left_inset: f32,
    title: &str,
    eyebrow: Option<&str>,
) {
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(left_inset + 16.0, 1.0), Sense::hover());
        ui.vertical(|ui| {
            if let Some(ey) = eyebrow {
                ui.label(
                    egui::RichText::new(ey)
                        .font(sfont_semibold(11.5, scale))
                        .color(p.text_muted),
                );
            }
            ui.label(
                egui::RichText::new(title)
                    .font(sfont_bold(20.0, scale))
                    .color(p.text_primary),
            );
        });
    });
}

// ============================================================================
// 7. BOTTOM CHROME + RESPONSIVE NOW PLAYING (Landscape 2-Col + Up Next Queue)
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn render_bottom_chrome(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    p: LookPalette,
    scale: f32,
    screen: Rect,
    insets: SafeInsets,
    nav_h: f32,
    mini_h: f32,
) {
    let total_h = nav_h + mini_h;
    let bar_rect = Rect::from_min_max(
        pos2(screen.left(), screen.bottom() - total_h),
        screen.right_bottom(),
    );

    egui::Area::new(Id::new("mobile_bottom_chrome"))
        .order(Order::Middle)
        .fixed_pos(bar_rect.left_top())
        .show(ctx, |ui| {
            let (full, _) = ui.allocate_exact_size(bar_rect.size(), Sense::hover());
            let painter = ui.painter();

            let nr = Rect::from_min_max(
                pos2(full.left(), full.bottom() - nav_h),
                full.right_bottom(),
            );
            painter.rect_filled(nr, CornerRadius::ZERO, p.nav_bg);
            painter.line_segment(
                [pos2(nr.left(), nr.top()), pos2(nr.right(), nr.top())],
                Stroke::new(1.0_f32, p.divider),
            );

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
                let cover = app.active_artwork_uri.clone();
                let domain_prov = app.active_domain_provider();

                let (mp_rect, mp_r, mp_fill) = match app.layout {
                    LayoutMode::Library => (
                        Rect::from_min_max(
                            pos2(full.left() + insets.left + 8.0, full.top() + 4.0),
                            pos2(full.right() - insets.right - 8.0, full.top() + mini_h - 4.0),
                        ),
                        10u8,
                        if p.is_high_contrast {
                            p.mini_bg_default
                        } else {
                            blend_color(
                                p.mini_bg_default,
                                app.ambient_dominant_color(),
                                if p.is_dark { 0.28 } else { 0.12 },
                            )
                        },
                    ),
                    _ => (
                        Rect::from_min_max(
                            pos2(full.left() + insets.left, full.top()),
                            pos2(full.right() - insets.right, full.top() + mini_h),
                        ),
                        0u8,
                        p.mini_bg_default,
                    ),
                };

                painter.rect(
                    mp_rect,
                    CornerRadius::same(mp_r),
                    mp_fill,
                    p.border_stroke(),
                    StrokeKind::Inside,
                );
                let art_s = 42.0;
                let ar = Rect::from_min_size(
                    pos2(mp_rect.left() + 10.0, mp_rect.center().y - art_s * 0.5),
                    vec2(art_s, art_s),
                );
                let art = app.artwork.get_or_fetch(
                    domain_prov,
                    cover.as_deref(),
                    app.rt.as_ref(),
                    Some(ctx),
                    app.reduced_motion,
                );
                paint_cover_art(painter, ar, 6, art.as_ref(), &title);

                let tx = ar.right() + 10.0;
                let tw = (mp_rect.right() - tx - 62.0).max(80.0);
                paint_single_line_ellipsis(
                    painter,
                    pos2(tx, mp_rect.top() + 10.0),
                    tw,
                    &title,
                    sfont_semibold(13.5, scale),
                    p.text_primary,
                );
                paint_single_line_ellipsis(
                    painter,
                    pos2(tx, mp_rect.top() + 30.0),
                    tw,
                    &sub,
                    sfont_regular(12.0, scale),
                    p.text_secondary,
                );

                let body_hit = Rect::from_min_max(
                    mp_rect.left_top(),
                    pos2(mp_rect.right() - 56.0, mp_rect.bottom()),
                );
                let expand_resp = ui.interact(body_hit, Id::new("mini_expand"), Sense::click());
                expand_resp.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Button, true, "Aktuelle Wiedergabe öffnen")
                });
                if expand_resp.clicked() {
                    app.now_playing_open = true;
                }

                let play_r = Rect::from_center_size(
                    pos2(mp_rect.right() - 28.0, mp_rect.center().y),
                    vec2(MIN_TOUCH_TARGET_DP, MIN_TOUCH_TARGET_DP),
                );
                let play_resp = ui.interact(play_r, Id::new("mini_play"), Sense::click());
                play_resp.widget_info(|| {
                    WidgetInfo::labeled(
                        WidgetType::Button,
                        true,
                        if playing { "Pause" } else { "Abspielen" },
                    )
                });
                paint_icon(
                    painter,
                    play_r.center(),
                    20.0,
                    if playing { Icon::Pause } else { Icon::Play },
                    p.text_primary,
                );
                if play_resp.has_focus() {
                    paint_focus_ring(
                        painter,
                        play_r.shrink(4.0),
                        CornerRadius::same(24),
                        p.focus_ring,
                    );
                }
                if play_resp.clicked() {
                    app.toggle_play_pause();
                }

                let py = if app.layout == LayoutMode::Classic {
                    mp_rect.top()
                } else {
                    mp_rect.bottom() - 3.0
                };
                painter.rect_filled(
                    Rect::from_min_max(
                        pos2(mp_rect.left() + 8.0, py),
                        pos2(
                            mp_rect.left() + 8.0 + (mp_rect.width() - 16.0) * frac,
                            py + 3.0,
                        ),
                    ),
                    CornerRadius::same(1),
                    p.accent,
                );
            }

            let nav_top = full.bottom() - nav_h;
            let nav_row_h = (nav_h - insets.bottom).max(MIN_TOUCH_TARGET_DP);
            let tabs = [
                (MobileNavTab::Home, "Start", Icon::Home, Icon::HomeFilled),
                (MobileNavTab::Search, "Suche", Icon::Search, Icon::Search),
                (
                    MobileNavTab::Library,
                    "Bibliothek",
                    Icon::Library,
                    Icon::LibraryFilled,
                ),
            ];
            let usable_nav_w = (full.width() - insets.left - insets.right).max(180.0);
            let col_w = usable_nav_w / 3.0;
            for (i, (tab, label, ii, ia)) in tabs.iter().enumerate() {
                let r = Rect::from_min_size(
                    pos2(full.left() + insets.left + col_w * i as f32, nav_top),
                    vec2(col_w, nav_row_h),
                );
                let sel = app.nav_tab == *tab && app.open_playlist_index.is_none();
                let col = if sel { p.accent } else { p.text_secondary };
                let resp = ui.interact(r, Id::new(("nav_tab", i)), Sense::click());
                resp.widget_info(|| {
                    WidgetInfo::selected(WidgetType::SelectableLabel, true, sel, *label)
                });
                paint_icon(
                    painter,
                    pos2(r.center().x, r.top() + 19.0),
                    20.0,
                    if sel { *ia } else { *ii },
                    col,
                );
                painter.text(
                    pos2(r.center().x, r.top() + 42.0),
                    Align2::CENTER_CENTER,
                    *label,
                    sfont_medium(11.5, scale.min(1.2)),
                    col,
                );
                if resp.has_focus() {
                    paint_focus_ring(painter, r.shrink(3.0), CornerRadius::same(8), p.focus_ring);
                }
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

#[allow(clippy::too_many_arguments)]
fn render_now_playing_sheet(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    p: LookPalette,
    scale: f32,
    screen: Rect,
    insets: SafeInsets,
) {
    let usable_w = (screen.width() - insets.left - insets.right).max(240.0);
    let is_landscape = usable_w >= 580.0 && usable_w > screen.height() * 1.05;
    let title = app
        .active_title
        .clone()
        .unwrap_or_else(|| "Nichts aktiv".to_string());
    let subtitle = app.active_subtitle.clone().unwrap_or_default();
    let cover_url = app.active_artwork_uri.clone();
    let ext_url = app.active_external_url.clone();
    let domain_prov = app.active_domain_provider();
    let (playing, pos_ms, dur_ms) = app.playback_progress();
    let dom = app.ambient_dominant_color();
    #[cfg(feature = "provider-youtube")]
    let is_yt = app.active_domain == PlaybackDomain::YouTube && app.active_yt_video_id.is_some();

    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(p.bg))
        .show(ctx, |ui| {
            let full = ui.max_rect();
            if !p.is_high_contrast {
                paint_vertical_gradient_3(
                    ui.painter(),
                    full,
                    blend_color(p.bg, dom, if p.is_dark { 0.36 } else { 0.14 }),
                    blend_color(p.bg, dom, if p.is_dark { 0.14 } else { 0.05 }),
                    0.56,
                    p.bg,
                );
            }

            vspace(ui, insets.top + 4.0);

            // Top Bar (Close ChevronDown + Domain Label + optional EQ button, all >= 48x48 dp)
            let (top_r, _) =
                ui.allocate_exact_size(vec2(screen.width(), MIN_TOUCH_TARGET_DP), Sense::hover());
            let down_hit = Rect::from_center_size(
                pos2(top_r.left() + insets.left + 28.0, top_r.center().y),
                vec2(MIN_TOUCH_TARGET_DP, MIN_TOUCH_TARGET_DP),
            );
            let down_resp = ui.interact(down_hit, Id::new("np_close"), Sense::click());
            down_resp.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, true, "Aktuelle Wiedergabe schließen")
            });
            paint_icon(
                ui.painter(),
                down_hit.center(),
                20.0,
                Icon::ChevronDown,
                p.text_primary,
            );
            if down_resp.has_focus() {
                paint_focus_ring(
                    ui.painter(),
                    down_hit.shrink(4.0),
                    CornerRadius::same(24),
                    p.focus_ring,
                );
            }
            if down_resp.clicked() {
                app.now_playing_open = false;
            }

            let domain_lbl = match app.active_domain {
                PlaybackDomain::Local => "ZEROLOG AUDIO ENGINE",
                #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
                PlaybackDomain::Spotify => "SPOTIFY",
                #[cfg(feature = "provider-youtube")]
                PlaybackDomain::YouTube => "YOUTUBE (OFFIZIELLER PLAYER)",
            };
            ui.painter().text(
                top_r.center(),
                Align2::CENTER_CENTER,
                domain_lbl,
                sfont_semibold(11.5, scale),
                p.text_secondary,
            );

            if app.is_local_dsp_allowed() {
                let eq_hit = Rect::from_center_size(
                    pos2(top_r.right() - insets.right - 28.0, top_r.center().y),
                    vec2(MIN_TOUCH_TARGET_DP, MIN_TOUCH_TARGET_DP),
                );
                let eq_resp = ui.interact(eq_hit, Id::new("np_eq_btn"), Sense::click());
                eq_resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Equalizer"));
                paint_icon(
                    ui.painter(),
                    eq_hit.center(),
                    19.0,
                    Icon::Equalizer,
                    if app.eq_enabled {
                        p.accent
                    } else {
                        p.text_primary
                    },
                );
                if eq_resp.has_focus() {
                    paint_focus_ring(
                        ui.painter(),
                        eq_hit.shrink(4.0),
                        CornerRadius::same(24),
                        p.focus_ring,
                    );
                }
                if eq_resp.clicked() {
                    app.eq_sheet_open = true;
                }
            }

            let remaining_h = (ui.available_height() - insets.bottom - 8.0).max(200.0);

            if is_landscape {
                // Responsive 2-Column Landscape Now Playing:
                // Left = artwork (or visible >= 240x240 dp embedded video surface when enabled); Right = Controls + Up Next Queue
                let col_gap = 20.0;
                let left_w = ((usable_w - 32.0) * 0.44).clamp(256.0, 380.0);
                let right_w = (usable_w - 32.0 - left_w - col_gap).max(240.0);
                let art_size = (left_w - 16.0).min(remaining_h - 12.0).clamp(240.0, 340.0);
                #[cfg(feature = "provider-youtube")]
                let mut art_rect_screen = Rect::NOTHING;

                ui.horizontal(|ui| {
                    ui.allocate_exact_size(vec2(insets.left + 16.0, remaining_h), Sense::hover());

                    // Left Column: Art / Visible Player Box (>= 240x240 dp)
                    ui.allocate_ui(vec2(left_w, remaining_h), |ui| {
                        ui.vertical_centered(|ui| {
                            vspace(ui, ((remaining_h - art_size) * 0.5).max(4.0));
                            let (art_r, _) =
                                ui.allocate_exact_size(vec2(art_size, art_size), Sense::hover());
                            #[cfg(feature = "provider-youtube")]
                            {
                                art_rect_screen = art_r;
                            }
                            #[cfg(feature = "provider-youtube")]
                            let show_video_box = is_yt;
                            #[cfg(not(feature = "provider-youtube"))]
                            let show_video_box = false;
                            if show_video_box {
                                ui.painter().rect_filled(
                                    art_r,
                                    CornerRadius::same(10),
                                    Color32::BLACK,
                                );
                            } else {
                                let art = app.artwork.get_or_fetch(
                                    domain_prov,
                                    cover_url.as_deref(),
                                    app.rt.as_ref(),
                                    Some(ctx),
                                    app.reduced_motion,
                                );
                                paint_cover_art(ui.painter(), art_r, 10, art.as_ref(), &title);
                            }
                        });
                    });

                    ui.allocate_exact_size(vec2(col_gap, 1.0), Sense::hover());

                    // Right Column: Tab switcher + Controls / Up Next Queue
                    ui.allocate_ui(vec2(right_w, remaining_h), |ui| {
                        ui.vertical(|ui| {
                            render_now_playing_tab_bar(app, ui, p, scale);
                            vspace(ui, 8.0);
                            let right_rem_h = (ui.available_height() - 4.0).max(120.0);
                            match app.now_playing_tab {
                                NowPlayingTab::Player => {
                                    ScrollArea::vertical()
                                        .id_salt("np_land_ctrl")
                                        .max_height(right_rem_h)
                                        .scroll_bar_visibility(
                                            egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                                        )
                                        .show(ui, |ui| {
                                            render_now_playing_controls_body(
                                                app,
                                                ui,
                                                p,
                                                scale,
                                                right_w,
                                                &title,
                                                &subtitle,
                                                ext_url.as_deref(),
                                                playing,
                                                pos_ms,
                                                dur_ms,
                                            );
                                        });
                                }
                                NowPlayingTab::UpNext => {
                                    render_up_next_queue_list(
                                        app,
                                        ctx,
                                        ui,
                                        p,
                                        scale,
                                        right_w,
                                        0.0,
                                        right_rem_h,
                                    );
                                }
                            }
                        });
                    });
                });

                // Compliance: YouTube IFrame stays visible >= 240x240 dp on the left column!
                #[cfg(feature = "provider-youtube")]
                app.sync_yt_video_surface(is_yt, art_rect_screen, ctx.pixels_per_point());
            } else {
                // Portrait Now Playing with Player / Up Next Queue Tabs
                ui.horizontal(|ui| {
                    ui.allocate_exact_size(vec2(insets.left + 20.0, 1.0), Sense::hover());
                    render_now_playing_tab_bar(app, ui, p, scale);
                });
                vspace(ui, 8.0);

                match app.now_playing_tab {
                    NowPlayingTab::Player => {
                        #[cfg(feature = "provider-youtube")]
                        let mut art_rect_screen = Rect::NOTHING;
                        let side = 24.0;
                        let body_w = (usable_w - side * 2.0).max(220.0);
                        let art_size = body_w.clamp(240.0, 348.0);

                        ScrollArea::vertical()
                            .id_salt("np_portrait_scroll")
                            .scroll_bar_visibility(
                                egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                            )
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.allocate_exact_size(
                                        vec2(
                                            insets.left + ((usable_w - art_size) * 0.5).max(16.0),
                                            art_size,
                                        ),
                                        Sense::hover(),
                                    );
                                    let (art_r, _) = ui.allocate_exact_size(
                                        vec2(art_size, art_size),
                                        Sense::hover(),
                                    );
                                    #[cfg(feature = "provider-youtube")]
                                    {
                                        art_rect_screen = art_r;
                                    }
                                    #[cfg(feature = "provider-youtube")]
                                    let show_video_box = is_yt;
                                    #[cfg(not(feature = "provider-youtube"))]
                                    let show_video_box = false;
                                    if show_video_box {
                                        ui.painter().rect_filled(
                                            art_r,
                                            CornerRadius::same(10),
                                            Color32::BLACK,
                                        );
                                    } else {
                                        let art = app.artwork.get_or_fetch(
                                            domain_prov,
                                            cover_url.as_deref(),
                                            app.rt.as_ref(),
                                            Some(ctx),
                                            app.reduced_motion,
                                        );
                                        paint_cover_art(
                                            ui.painter(),
                                            art_r,
                                            10,
                                            art.as_ref(),
                                            &title,
                                        );
                                    }
                                });

                                vspace(ui, 18.0);
                                ui.horizontal(|ui| {
                                    ui.allocate_exact_size(
                                        vec2(insets.left + side, 1.0),
                                        Sense::hover(),
                                    );
                                    ui.allocate_ui(vec2(body_w, 260.0), |ui| {
                                        ui.vertical(|ui| {
                                            render_now_playing_controls_body(
                                                app,
                                                ui,
                                                p,
                                                scale,
                                                body_w,
                                                &title,
                                                &subtitle,
                                                ext_url.as_deref(),
                                                playing,
                                                pos_ms,
                                                dur_ms,
                                            );
                                        });
                                    });
                                });
                                vspace(ui, insets.bottom + 24.0);
                            });

                        #[cfg(feature = "provider-youtube")]
                        app.sync_yt_video_surface(is_yt, art_rect_screen, ctx.pixels_per_point());
                    }
                    NowPlayingTab::UpNext => {
                        // Compliance: pause hidden YouTube viewport when Up Next replaces player view
                        #[cfg(feature = "provider-youtube")]
                        app.sync_yt_video_surface(false, Rect::NOTHING, ctx.pixels_per_point());
                        let list_h = (ui.available_height() - insets.bottom - 12.0).max(160.0);
                        render_up_next_queue_list(
                            app,
                            ctx,
                            ui,
                            p,
                            scale,
                            usable_w,
                            insets.left,
                            list_h,
                        );
                    }
                }
            }
        });
}

fn render_now_playing_tab_bar(app: &mut MobileMusicApp, ui: &mut Ui, p: LookPalette, scale: f32) {
    let queue_lbl = format!("Nächste Titel ({})", app.queue.len());
    ui.horizontal(|ui| {
        if filter_chip(
            ui,
            "Wiedergabe",
            app.now_playing_tab == NowPlayingTab::Player,
            ChipStyle::SolidPill,
            p,
            scale,
        )
        .clicked()
        {
            app.now_playing_tab = NowPlayingTab::Player;
        }
        ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
        if filter_chip(
            ui,
            &queue_lbl,
            app.now_playing_tab == NowPlayingTab::UpNext,
            ChipStyle::SolidPill,
            p,
            scale,
        )
        .clicked()
        {
            app.now_playing_tab = NowPlayingTab::UpNext;
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn render_now_playing_controls_body(
    app: &mut MobileMusicApp,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    body_w: f32,
    title: &str,
    subtitle: &str,
    ext_url: Option<&str>,
    playing: bool,
    pos_ms: u64,
    dur_ms: u64,
) {
    let (tr, _) = ui.allocate_exact_size(vec2(body_w, 54.0 * scale.max(1.0)), Sense::hover());
    paint_single_line_ellipsis(
        ui.painter(),
        pos2(tr.left(), tr.top() + 2.0),
        body_w,
        title,
        sfont_bold(21.0, scale),
        p.text_primary,
    );
    paint_single_line_ellipsis(
        ui.painter(),
        pos2(tr.left(), tr.top() + 30.0 * scale.max(1.0)),
        body_w,
        subtitle,
        sfont_regular(14.5, scale),
        p.text_secondary,
    );

    if let Some(u) = ext_url {
        vspace(ui, 4.0);
        let lbl = match app.active_domain {
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            PlaybackDomain::Spotify => "In Spotify öffnen",
            #[cfg(feature = "provider-youtube")]
            PlaybackDomain::YouTube => "Audio-Only in YouTube Music öffnen",
            PlaybackDomain::Local => "Quelle öffnen",
        };
        if small_pill_button(
            ui,
            lbl,
            p.surface_2,
            p.text_primary,
            Some(p.border_stroke()),
            p.focus_ring,
            scale,
        )
        .clicked()
        {
            open_external_url(u);
        }
    }

    vspace(ui, 6.0);
    let frac = if dur_ms > 0 {
        (pos_ms as f32 / dur_ms as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    if let Some(nf) = interactive_scrubber(
        ui,
        body_w,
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

    let (ts_rect, _) = ui.allocate_exact_size(vec2(body_w, 18.0 * scale.max(1.0)), Sense::hover());
    ui.painter().text(
        ts_rect.left_center(),
        Align2::LEFT_CENTER,
        format_duration_ms(pos_ms),
        sfont_mono(11.5, scale),
        p.text_secondary,
    );
    ui.painter().text(
        ts_rect.right_center(),
        Align2::RIGHT_CENTER,
        if dur_ms > 0 {
            format_duration_ms(dur_ms)
        } else {
            "LIVE".to_string()
        },
        sfont_mono(11.5, scale),
        p.text_secondary,
    );

    vspace(ui, 12.0);
    let play_d = 60.0;
    let gap = ((body_w - (48.0 * 4.0 + play_d)) / 4.0).clamp(4.0, 16.0);
    let total_ctrl_w = 48.0 * 4.0 + play_d + gap * 4.0;
    ui.horizontal(|ui| {
        ui.allocate_exact_size(
            vec2(((body_w - total_ctrl_w) * 0.5).max(0.0), play_d),
            Sense::hover(),
        );
        if circle_icon_button(
            ui,
            48.0,
            Color32::TRANSPARENT,
            Icon::Shuffle,
            20.0,
            if app.shuffle {
                p.accent
            } else {
                p.text_primary
            },
            "Zufallswiedergabe",
            p.focus_ring,
        )
        .clicked()
        {
            app.toggle_shuffle();
        }
        ui.allocate_exact_size(vec2(gap, 1.0), Sense::hover());
        if circle_icon_button(
            ui,
            48.0,
            Color32::TRANSPARENT,
            Icon::Prev,
            24.0,
            p.text_primary,
            "Vorheriger Titel",
            p.focus_ring,
        )
        .clicked()
        {
            app.prev_track();
        }
        ui.allocate_exact_size(vec2(gap, 1.0), Sense::hover());
        if circle_icon_button(
            ui,
            play_d,
            p.accent,
            if playing { Icon::Pause } else { Icon::Play },
            26.0,
            p.on_accent,
            if playing { "Pause" } else { "Abspielen" },
            p.focus_ring,
        )
        .clicked()
        {
            app.toggle_play_pause();
        }
        ui.allocate_exact_size(vec2(gap, 1.0), Sense::hover());
        if circle_icon_button(
            ui,
            48.0,
            Color32::TRANSPARENT,
            Icon::Next,
            24.0,
            p.text_primary,
            "Nächster Titel",
            p.focus_ring,
        )
        .clicked()
        {
            app.next_track();
        }
        ui.allocate_exact_size(vec2(gap, 1.0), Sense::hover());
        if circle_icon_button(
            ui,
            48.0,
            Color32::TRANSPARENT,
            Icon::Repeat,
            20.0,
            if app.repeat_mode != RepeatMode::Off {
                p.accent
            } else {
                p.text_primary
            },
            "Wiederholen",
            p.focus_ring,
        )
        .clicked()
        {
            app.cycle_repeat();
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn render_up_next_queue_list(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    usable_w: f32,
    left_inset: f32,
    list_h: f32,
) {
    if app.queue.is_empty() {
        render_empty_state(
            ui,
            p,
            scale,
            left_inset,
            "Die Warteschlange ist leer. Starte einen Titel oder eine Playlist.",
        );
        return;
    }

    let row_h = (60.0 * scale.max(1.0)).clamp(60.0, 76.0);
    let mut deferred = None;
    let active_idx = app.queue_index;
    let reduced_motion = app.reduced_motion;
    let rt = app.rt.as_ref();
    let queue = &app.queue[..];

    ScrollArea::vertical()
        .id_salt("np_up_next_rows")
        .max_height(list_h)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show_rows(ui, row_h, queue.len(), |ui, range| {
            for idx in range {
                let track = &queue[idx];
                let is_cur = idx == active_idx;
                let (rect, resp) =
                    ui.allocate_exact_size(vec2(left_inset + usable_w, row_h), Sense::click());
                resp.widget_info(|| {
                    WidgetInfo::selected(
                        WidgetType::SelectableLabel,
                        true,
                        is_cur,
                        format!("{}. {} — {}", idx + 1, track.title, track.artist),
                    )
                });
                if ui.is_rect_visible(rect) {
                    let painter = ui.painter();
                    if is_cur {
                        painter.rect_filled(rect, CornerRadius::same(6), p.surface_2);
                    } else if resp.is_pointer_button_down_on() {
                        painter.rect_filled(rect, CornerRadius::same(6), p.surface_1);
                    }
                    let num_x = rect.left() + left_inset + 16.0;
                    painter.text(
                        pos2(num_x, rect.center().y),
                        Align2::LEFT_CENTER,
                        format!("{:>2}", idx + 1),
                        sfont_mono_medium(12.0, scale),
                        if is_cur { p.accent } else { p.text_muted },
                    );
                    let art_r = Rect::from_min_size(
                        pos2(num_x + 28.0, rect.top() + (row_h - 42.0) * 0.5),
                        vec2(42.0, 42.0),
                    );
                    let cover = crate::track_artwork_url(track);
                    let art = app.artwork.get_or_fetch(
                        track.id.provider,
                        cover,
                        rt,
                        Some(ctx),
                        reduced_motion,
                    );
                    paint_cover_art(painter, art_r, 5, art.as_ref(), &track.title);
                    let tx = art_r.right() + 10.0;
                    let tw = (rect.right() - tx - 64.0).max(80.0);
                    paint_single_line_ellipsis(
                        painter,
                        pos2(tx, rect.top() + row_h * 0.18),
                        tw,
                        &track.title,
                        sfont_semibold(14.0, scale),
                        if is_cur { p.accent } else { p.text_primary },
                    );
                    paint_single_line_ellipsis(
                        painter,
                        pos2(tx, rect.top() + row_h * 0.54),
                        tw,
                        &track.artist,
                        sfont_regular(12.0, scale),
                        p.text_secondary,
                    );
                    if track.duration_ms > 0 {
                        painter.text(
                            pos2(rect.right() - 14.0, rect.center().y),
                            Align2::RIGHT_CENTER,
                            format_duration_ms(track.duration_ms),
                            sfont_mono(11.5, scale),
                            p.text_muted,
                        );
                    }
                    if resp.has_focus() {
                        paint_focus_ring(
                            painter,
                            rect.shrink(2.0),
                            CornerRadius::same(6),
                            p.focus_ring,
                        );
                    }
                }
                if resp.clicked() {
                    deferred = Some(DeferredAction::PlayQueueIndex(idx));
                }
            }
        });
    apply_deferred_action(app, deferred);
}

// ============================================================================
// 8. LANDSCAPE-SAFE BOTTOM SHEETS (Order::Foreground, Explicit Close `×`)
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn render_modal_sheet<F>(
    ctx: &egui::Context,
    p: LookPalette,
    scale: f32,
    screen: Rect,
    insets: SafeInsets,
    id_base: &str,
    title: &str,
    height_ratio: f32,
    preferred_max_h: f32,
    on_close: &mut bool,
    body: F,
) where
    F: FnOnce(&mut Ui, f32),
{
    // Scrim on Order::Foreground (NOT Order::Tooltip, so snackbars never collide!)
    egui::Area::new(Id::new((id_base, "scrim")))
        .order(Order::Foreground)
        .fixed_pos(screen.left_top())
        .show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(r, CornerRadius::ZERO, p.scrim);
            if resp.clicked() {
                *on_close = false;
            }
        });

    let max_sheet_h = (screen.height() - insets.top - 24.0).max(160.0);
    let sheet_h = (screen.height() * height_ratio)
        .min(preferred_max_h)
        .min(max_sheet_h);
    let usable_w = (screen.width() - insets.left - insets.right).max(260.0);
    let sheet_w = usable_w.min(640.0);
    let sheet_left = screen.left() + insets.left + (usable_w - sheet_w) * 0.5;
    let sheet_rect = Rect::from_min_max(
        pos2(sheet_left, screen.bottom() - sheet_h),
        pos2(sheet_left + sheet_w, screen.bottom()),
    );

    let area_resp = egui::Area::new(Id::new((id_base, "sheet")))
        .order(Order::Foreground)
        .fixed_pos(sheet_rect.left_top())
        .show(ctx, |ui| {
            let cr = CornerRadius {
                nw: 20,
                ne: 20,
                sw: 0,
                se: 0,
            };
            ui.painter().rect(
                sheet_rect,
                cr,
                p.sheet_bg,
                p.border_stroke(),
                StrokeKind::Inside,
            );
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(sheet_rect), |ui| {
                let w = sheet_rect.width();
                // Grab handle
                let (hr, _) = ui.allocate_exact_size(vec2(w, 16.0), Sense::hover());
                ui.painter().rect_filled(
                    Rect::from_center_size(hr.center(), vec2(36.0, 4.0)),
                    CornerRadius::same(2),
                    p.border,
                );

                // Pinned Sheet Header with explicit 48x48 Close (`×`) button
                ui.horizontal(|ui| {
                    ui.allocate_exact_size(vec2(20.0, MIN_TOUCH_TARGET_DP), Sense::hover());
                    let title_w = (w - 84.0).max(120.0);
                    let (tr, _) =
                        ui.allocate_exact_size(vec2(title_w, MIN_TOUCH_TARGET_DP), Sense::hover());
                    paint_single_line_ellipsis(
                        ui.painter(),
                        pos2(tr.left(), tr.center().y - 11.0 * scale.min(1.2)),
                        title_w,
                        title,
                        sfont_bold(18.5, scale),
                        p.text_primary,
                    );
                    if circle_icon_button(
                        ui,
                        40.0,
                        p.surface_2,
                        Icon::Close,
                        16.0,
                        p.text_primary,
                        "Schließen",
                        p.focus_ring,
                    )
                    .clicked()
                    {
                        *on_close = false;
                    }
                });

                let body_h = (sheet_rect.height() - 16.0 - MIN_TOUCH_TARGET_DP).max(80.0);
                ScrollArea::vertical()
                    .id_salt((id_base, "scroll"))
                    .max_height(body_h)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        body(ui, w);
                        vspace(ui, insets.bottom + 20.0);
                    });
            });
        });
    // Guarantee sheet always paints strictly above its own scrim inside Order::Foreground
    ctx.move_to_top(area_resp.response.layer_id);
}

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
    scale: f32,
    screen: Rect,
    insets: SafeInsets,
) {
    let mut open = app.profile_sheet_open;
    render_modal_sheet(
        ctx,
        p,
        scale,
        screen,
        insets,
        "profile",
        "Layout & Konten",
        0.78,
        620.0,
        &mut open,
        |ui, w| {
            vspace(ui, 8.0);
            let gap = 10.0;
            let cw = ((w - 40.0 - gap * 2.0) / 3.0).max(80.0);
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(20.0, 88.0), Sense::hover());
                let themes = [
                    (LayoutMode::Library, "Library"),
                    (LayoutMode::Discovery, "Discovery"),
                    (LayoutMode::Classic, "Classic"),
                ];
                for (i, (mode, label)) in themes.iter().enumerate() {
                    let sel = app.layout == *mode;
                    let (acc, _) = mode_accent(*mode, app.theme_mode);
                    let (r, resp) = ui.allocate_exact_size(vec2(cw, 84.0), Sense::click());
                    resp.widget_info(|| {
                        WidgetInfo::selected(WidgetType::SelectableLabel, true, sel, *label)
                    });
                    let stroke = if sel {
                        Stroke::new(2.0_f32, acc)
                    } else {
                        p.border_stroke()
                    };
                    ui.painter().rect(
                        r,
                        CornerRadius::same(12),
                        p.surface_2,
                        stroke,
                        StrokeKind::Inside,
                    );
                    ui.painter()
                        .circle_filled(pos2(r.center().x, r.top() + 26.0), 8.0, acc);
                    ui.painter().text(
                        pos2(r.center().x, r.bottom() - 24.0),
                        Align2::CENTER_CENTER,
                        *label,
                        if sel {
                            sfont_bold(13.5, scale)
                        } else {
                            sfont_medium(13.0, scale)
                        },
                        if sel {
                            p.text_primary
                        } else {
                            p.text_secondary
                        },
                    );
                    if resp.has_focus() {
                        paint_focus_ring(ui.painter(), r, CornerRadius::same(12), p.focus_ring);
                    }
                    if resp.clicked() {
                        app.switch_layout(*mode);
                    }
                    if i < 2 {
                        ui.allocate_exact_size(vec2(gap, 1.0), Sense::hover());
                    }
                }
            });

            vspace(ui, 16.0);
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                #[cfg(any(
                    feature = "provider-youtube",
                    feature = "provider-spotify-gated",
                    feature = "provider-spotify-live"
                ))]
                let accounts_heading = "Konten";
                #[cfg(not(any(
                    feature = "provider-youtube",
                    feature = "provider-spotify-gated",
                    feature = "provider-spotify-live"
                )))]
                let accounts_heading = "Quellen";
                ui.label(
                    egui::RichText::new(accounts_heading)
                        .font(sfont_semibold(13.0, scale))
                        .color(p.text_secondary),
                );
            });
            vspace(ui, 6.0);

            #[cfg(feature = "provider-youtube")]
            {
                let (yt_dot, _) = mode_accent(LayoutMode::Discovery, app.theme_mode);
                let yt_sub = match &app.youtube_state {
                    ConnectionState::Connected => {
                        format!("Verbunden · {} Playlists", app.yt_playlists.len())
                    }
                    ConnectionState::Expired => "Sitzung abgelaufen — neu anmelden".to_string(),
                    ConnectionState::Unavailable(_) => "Freigabe ausstehend".to_string(),
                    ConnectionState::Cancelled => "Anmeldung abgebrochen".to_string(),
                    ConnectionState::Denied(_) => "Zugriff verweigert".to_string(),
                    ConnectionState::Disconnected => {
                        "Offizielles Google OAuth / YouTube".to_string()
                    }
                };
                match render_account_row(
                    ui,
                    w,
                    p,
                    scale,
                    "YouTube Music",
                    &yt_sub,
                    yt_dot,
                    app.is_youtube_connected(),
                ) {
                    Some(AccountAction::Connect) => app.start_youtube_one_click_login(),
                    Some(AccountAction::Sync) => app.sync_youtube_library(),
                    Some(AccountAction::Disconnect) => app.disconnect_youtube(),
                    None => {}
                }
            }

            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            {
                let (sp_dot, _) = mode_accent(LayoutMode::Library, app.theme_mode);
                let sp_sub = match &app.spotify_state {
                    ConnectionState::Connected if SPOTIFY_LIVE_API_ENABLED => {
                        format!("Verbunden · {} Playlists", app.spotify_playlists.len())
                    }
                    ConnectionState::Expired => "Sitzung abgelaufen — neu anmelden".to_string(),
                    ConnectionState::Unavailable(_) => {
                        "Freigabe ausstehend (Policy III.5)".to_string()
                    }
                    ConnectionState::Cancelled => "Anmeldung abgebrochen".to_string(),
                    ConnectionState::Denied(_) => "Zugriff verweigert".to_string(),
                    _ => "Offizielles Spotify OAuth 2.0 PKCE".to_string(),
                };
                match render_account_row(
                    ui,
                    w,
                    p,
                    scale,
                    "Spotify",
                    &sp_sub,
                    sp_dot,
                    app.is_spotify_connected(),
                ) {
                    Some(AccountAction::Connect) => app.start_spotify_one_click_login(),
                    Some(AccountAction::Sync) => app.sync_spotify_library(),
                    Some(AccountAction::Disconnect) => app.disconnect_spotify(),
                    None => {}
                }
            }

            let (loc_dot, _) = mode_accent(LayoutMode::Classic, app.theme_mode);
            let loc_sub = format!("{} Titel auf diesem Gerät", app.local_tracks.len());
            if let Some(AccountAction::Connect | AccountAction::Sync) = render_account_row(
                ui,
                w,
                p,
                scale,
                "Gerätemusik",
                &loc_sub,
                loc_dot,
                !app.local_tracks.is_empty(),
            ) {
                app.request_and_scan_local();
            }

            vspace(ui, 10.0);

            if render_sheet_nav_row(
                ui,
                w,
                p,
                scale,
                Icon::Transfer,
                "Import / Export (JSON, CSV, M3U8, Takeout)",
            ) {
                app.profile_sheet_open = false;
                app.transfer_sheet_open = true;
            }
            if render_sheet_nav_row(
                ui,
                w,
                p,
                scale,
                Icon::Download,
                "Downloads (Offline-Vault & Speicher)",
            ) {
                app.profile_sheet_open = false;
                app.offline_sheet_open = true;
            }
            #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
            let settings_nav_label = "Einstellungen (OAuth Client ID, Design, Leistung)";
            #[cfg(not(any(feature = "provider-youtube", feature = "provider-spotify-live")))]
            let settings_nav_label = "Einstellungen (Design, Textgröße, Leistung)";
            if render_sheet_nav_row(ui, w, p, scale, Icon::Settings, settings_nav_label) {
                app.profile_sheet_open = false;
                app.settings_sheet_open = true;
            }
            if render_sheet_nav_row(
                ui,
                w,
                p,
                scale,
                Icon::Equalizer,
                "10-Band Equalizer (Lokal & Radio)",
            ) {
                app.profile_sheet_open = false;
                app.eq_sheet_open = true;
            }
            #[cfg(any(
                feature = "provider-youtube",
                feature = "provider-spotify-gated",
                feature = "provider-spotify-live"
            ))]
            let privacy_nav_label = "Datenschutz, Lizenzen & Drittanbieter";
            #[cfg(not(any(
                feature = "provider-youtube",
                feature = "provider-spotify-gated",
                feature = "provider-spotify-live"
            )))]
            let privacy_nav_label = "Datenschutz & Lizenzen";
            if render_sheet_nav_row(ui, w, p, scale, Icon::Library, privacy_nav_label) {
                app.profile_sheet_open = false;
                app.privacy_sheet_open = true;
            }
        },
    );
    if !open {
        app.profile_sheet_open = false;
    }
}

fn render_sheet_nav_row(
    ui: &mut Ui,
    w: f32,
    p: LookPalette,
    scale: f32,
    icon: Icon,
    label: &str,
) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(w, 52.0), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
    if ui.is_rect_visible(r) {
        if resp.is_pointer_button_down_on() {
            ui.painter().rect_filled(r, CornerRadius::ZERO, p.surface_2);
        }
        paint_icon(
            ui.painter(),
            pos2(r.left() + 30.0, r.center().y),
            18.0,
            icon,
            p.accent,
        );
        paint_single_line_ellipsis(
            ui.painter(),
            pos2(r.left() + 54.0, r.center().y - 9.0 * scale.min(1.2)),
            (w - 92.0).max(120.0),
            label,
            sfont_medium(14.0, scale),
            p.text_primary,
        );
        paint_icon(
            ui.painter(),
            pos2(r.right() - 26.0, r.center().y),
            14.0,
            Icon::ChevronRight,
            p.text_muted,
        );
        if resp.has_focus() {
            paint_focus_ring(
                ui.painter(),
                r.shrink(2.0),
                CornerRadius::same(8),
                p.focus_ring,
            );
        }
    }
    resp.clicked()
}

fn render_settings_sheet(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    p: LookPalette,
    scale: f32,
    screen: Rect,
    insets: SafeInsets,
) {
    let mut open = app.settings_sheet_open;
    #[cfg(feature = "provider-youtube")]
    let mut save_and_connect_youtube = false;
    #[cfg(feature = "provider-youtube")]
    let mut clear_youtube_client_id = false;
    #[cfg(feature = "provider-spotify-live")]
    let mut save_and_connect_spotify = false;
    #[cfg(feature = "provider-spotify-live")]
    let mut clear_spotify_client_id = false;
    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    let mut copied_redirect_uri = false;
    let mut open_transfer_from_settings = false;
    let mut open_offline_from_settings = false;

    render_modal_sheet(
        ctx,
        p,
        scale,
        screen,
        insets,
        "settings",
        "Einstellungen",
        0.82,
        640.0,
        &mut open,
        |ui, w| {
            let content_w = (w - 40.0).max(200.0);
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                ui.vertical(|ui| {
                    ui.set_width(content_w);

                    // 0. Developer / Internal Test OAuth (PKCE S256) — Android Keystore only
                    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
                    {
                        let card_stroke = if app.oauth_setup_highlight {
                            Stroke::new(2.0_f32, p.accent)
                        } else {
                            p.border_stroke()
                        };
                        egui::Frame::new()
                            .fill(p.surface_2)
                            .stroke(card_stroke)
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(egui::Margin::symmetric(12, 12))
                            .show(ui, |ui| {
                                let card_w = (content_w - 24.0).max(160.0);
                                ui.set_width(card_w);
                                ui.label(
                                    egui::RichText::new("Developer / Internal Test OAuth (PKCE S256)")
                                        .font(sfont_semibold(14.0, scale))
                                        .color(p.text_primary),
                                );
                                vspace(ui, 6.0);
                                ui.label(
                                    egui::RichText::new("Redirect URI:")
                                        .font(sfont_medium(12.0, scale))
                                        .color(p.text_secondary),
                                );
                                vspace(ui, 4.0);
                                ui.horizontal_wrapped(|ui| {
                                    egui::Frame::new()
                                        .fill(p.surface_1)
                                        .stroke(p.border_stroke())
                                        .corner_radius(CornerRadius::same(8))
                                        .inner_margin(egui::Margin::symmetric(10, 8))
                                        .show(ui, |ui| {
                                            ui.label(
                                                egui::RichText::new(MOBILE_OAUTH_REDIRECT_URI)
                                                    .font(sfont_mono(12.5, scale))
                                                    .color(p.text_primary),
                                            );
                                        });
                                    ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                                    if small_pill_button(
                                        ui,
                                        "Copy Redirect URI",
                                        p.surface_1,
                                        p.text_primary,
                                        Some(p.border_stroke()),
                                        p.focus_ring,
                                        scale,
                                    )
                                    .clicked()
                                    {
                                        ui.ctx().copy_text(MOBILE_OAUTH_REDIRECT_URI.to_string());
                                        copied_redirect_uri = true;
                                    }
                                });

                                #[cfg(feature = "provider-youtube")]
                                {
                                    vspace(ui, 12.0);
                                    ui.label(
                                        egui::RichText::new(
                                            "Google OAuth Client ID (*.apps.googleusercontent.com)",
                                        )
                                        .font(sfont_medium(12.5, scale))
                                        .color(p.text_primary),
                                    );
                                    vspace(ui, 6.0);
                                    egui::Frame::new()
                                        .fill(p.surface_1)
                                        .stroke(p.border_stroke())
                                        .corner_radius(CornerRadius::same(10))
                                        .inner_margin(egui::Margin::symmetric(10, 10))
                                        .show(ui, |ui| {
                                            ui.set_min_height((MIN_TOUCH_TARGET_DP - 20.0).max(28.0));
                                            ui.add(
                                                TextEdit::singleline(
                                                    &mut app.youtube_client_id_input,
                                                )
                                                .id_salt("mobile_youtube_client_id")
                                                .frame(false)
                                                .font(sfont_mono(12.5, scale))
                                                .text_color(p.text_primary)
                                                .hint_text(
                                                    "1234567890-xxxx.apps.googleusercontent.com",
                                                )
                                                .min_size(vec2(
                                                    (card_w - 24.0).max(140.0),
                                                    (MIN_TOUCH_TARGET_DP - 20.0).max(28.0),
                                                )),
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
                                            scale,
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
                                            Some(p.border_stroke()),
                                            p.focus_ring,
                                            scale,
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
                                        .font(sfont_medium(12.5, scale))
                                        .color(p.text_primary),
                                    );
                                    vspace(ui, 6.0);
                                    egui::Frame::new()
                                        .fill(p.surface_1)
                                        .stroke(p.border_stroke())
                                        .corner_radius(CornerRadius::same(10))
                                        .inner_margin(egui::Margin::symmetric(10, 10))
                                        .show(ui, |ui| {
                                            ui.set_min_height((MIN_TOUCH_TARGET_DP - 20.0).max(28.0));
                                            ui.add(
                                                TextEdit::singleline(
                                                    &mut app.spotify_client_id_input,
                                                )
                                                .id_salt("mobile_spotify_client_id")
                                                .frame(false)
                                                .font(sfont_mono(12.5, scale))
                                                .text_color(p.text_primary)
                                                .hint_text("32-char hex Client ID")
                                                .min_size(vec2(
                                                    (card_w - 24.0).max(140.0),
                                                    (MIN_TOUCH_TARGET_DP - 20.0).max(28.0),
                                                )),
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
                                            scale,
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
                                            Some(p.border_stroke()),
                                            p.focus_ring,
                                            scale,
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
                                            "Public OAuth PKCE Client ID (no client secret). Stored in Android Keystore (AES-256-GCM). Required for personal Developer Mode testing prior to public provider approval.",
                                        )
                                        .font(sfont_regular(11.5, scale))
                                        .color(p.text_muted),
                                    )
                                    .wrap(),
                                );
                            });

                        vspace(ui, 16.0);
                    }

                    // 1. Theme Mode (Dark / Light / High Contrast)
                    ui.label(
                        egui::RichText::new("Erscheinungsbild (WCAG AA/AAA)")
                            .font(sfont_semibold(13.5, scale))
                            .color(p.text_secondary),
                    );
                    vspace(ui, 8.0);
                    ui.horizontal_wrapped(|ui| {
                        for mode in MobileThemeMode::all() {
                            if filter_chip(
                                ui,
                                mode.display_name(),
                                app.theme_mode == mode,
                                ChipStyle::SolidPill,
                                p,
                                scale,
                            )
                            .clicked()
                            {
                                app.set_theme_mode(mode);
                            }
                            ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                        }
                    });

                    vspace(ui, 16.0);

                    // 2. Font Scale
                    ui.label(
                        egui::RichText::new(format!(
                            "Textgröße (Aktiv: {:.0}% · System: {:.0}%)",
                            app.effective_font_scale() * 100.0,
                            app.system_font_scale * 100.0
                        ))
                        .font(sfont_semibold(13.5, scale))
                        .color(p.text_secondary),
                    );
                    vspace(ui, 8.0);
                    ui.horizontal_wrapped(|ui| {
                        for (val, label) in [
                            (0.85_f32, "85%"),
                            (1.00, "100%"),
                            (1.15, "115%"),
                            (1.30, "130%"),
                            (1.50, "150%"),
                        ] {
                            let selected = (app.user_font_scale - val).abs() < 0.03;
                            if filter_chip(
                                ui,
                                label,
                                selected,
                                ChipStyle::OutlinedSurface,
                                p,
                                scale,
                            )
                            .clicked()
                            {
                                app.set_user_font_scale(val);
                            }
                            ui.allocate_exact_size(vec2(6.0, 1.0), Sense::hover());
                        }
                    });

                    vspace(ui, 16.0);

                    // 3. Reduced Motion
                    ui.label(
                        egui::RichText::new("Bewegung reduzieren")
                            .font(sfont_semibold(13.5, scale))
                            .color(p.text_secondary),
                    );
                    vspace(ui, 6.0);
                    ui.horizontal_wrapped(|ui| {
                        if filter_chip(
                            ui,
                            if app.reduced_motion {
                                "Aktiviert (Keine Übergangsanimationen)"
                            } else {
                                "Deaktiviert (Sanfte Übergänge)"
                            },
                            app.reduced_motion,
                            ChipStyle::OutlinedSurface,
                            p,
                            scale,
                        )
                        .clicked()
                        {
                            app.set_reduced_motion(!app.reduced_motion);
                        }
                    });

                    vspace(ui, 16.0);

                    // 3b. Adaptive Performance Profiles & Opt-In Local Perf HUD (`music-power`)
                    ui.label(
                        egui::RichText::new("Leistung & Energieprofil (Adaptive Performance)")
                            .font(sfont_semibold(13.5, scale))
                            .color(p.text_secondary),
                    );
                    vspace(ui, 8.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        for (prof, lbl) in [
                            (PerformanceProfile::Automatic, "Automatisch"),
                            (PerformanceProfile::Balanced, "Ausgewogen"),
                            (PerformanceProfile::Eco, "Eco"),
                            (PerformanceProfile::ExtremePerformance, "Extreme Performance"),
                        ] {
                            if filter_chip(
                                ui,
                                lbl,
                                app.performance_profile == prof,
                                ChipStyle::OutlinedSurface,
                                p,
                                scale,
                            )
                            .clicked()
                            {
                                app.set_performance_profile(prof);
                            }
                        }
                    });
                    vspace(ui, 6.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(format!(
                                "Aktiv: {} · RAM: {} MiB ({}) · Cover-Budget: {} MiB · Static Idle: 0 Hz",
                                app.resource_budget.effective_profile.display_name(),
                                app.system_capabilities.total_ram_mib,
                                app.system_capabilities.memory_tier.as_str(),
                                app.resource_budget.artwork_gpu_cache_mib,
                            ))
                            .font(sfont_mono(11.5, scale))
                            .color(p.text_secondary),
                        )
                        .wrap(),
                    );
                    if let Some(warn) = app.performance_profile.warning() {
                        vspace(ui, 8.0);
                        egui::Frame::new()
                            .fill(blend_color(p.surface_2, p.warning, 0.16))
                            .stroke(Stroke::new(1.25_f32, p.warning))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(egui::Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.set_width((content_w - 20.0).max(160.0));
                                ui.label(
                                    egui::RichText::new(format!("⚠ {}", warn.title))
                                        .font(sfont_semibold(12.5, scale))
                                        .color(p.warning),
                                );
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(format!(
                                            "{} {}",
                                            warn.battery_warning, warn.thermal_warning
                                        ))
                                        .font(sfont_regular(11.5, scale))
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
                            "Diagnose-Perf-HUD (Lokal): EIN (0 Telemetrie)"
                        } else {
                            "Diagnose-Perf-HUD (Lokal): AUS (Opt-In)"
                        },
                        hud_on,
                        ChipStyle::OutlinedSurface,
                        p,
                        scale,
                    )
                    .clicked()
                    {
                        app.set_perf_hud_enabled(!hud_on);
                    }

                    vspace(ui, 16.0);

                    // 3c. Direct entry points for Import / Export & Downloads
                    ui.label(
                        egui::RichText::new("Portabilität & Offline-Downloads")
                            .font(sfont_semibold(13.5, scale))
                            .color(p.text_secondary),
                    );
                    vspace(ui, 8.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                        if small_pill_button(
                            ui,
                            "Import / Export",
                            p.surface_2,
                            p.text_primary,
                            Some(p.border_stroke()),
                            p.focus_ring,
                            scale,
                        )
                        .clicked()
                        {
                            open_transfer_from_settings = true;
                        }
                        if small_pill_button(
                            ui,
                            "Downloads",
                            p.surface_2,
                            p.text_primary,
                            Some(p.border_stroke()),
                            p.focus_ring,
                            scale,
                        )
                        .clicked()
                        {
                            open_offline_from_settings = true;
                        }
                    });

                    vspace(ui, 16.0);

                    // 4. Artwork Cache Purge
                    let mb = app.artwork.current_bytes() as f64 / (1024.0 * 1024.0);
                    ui.label(
                        egui::RichText::new(format!(
                            "Artwork-Cache ({} Cover · {:.1} MiB / 16.0 MiB)",
                            app.artwork.cached_count(),
                            mb
                        ))
                        .font(sfont_semibold(13.5, scale))
                        .color(p.text_secondary),
                    );
                    vspace(ui, 8.0);
                    if small_pill_button(
                        ui,
                        "Artwork-Cache leeren",
                        p.surface_2,
                        p.text_primary,
                        Some(p.border_stroke()),
                        p.focus_ring,
                        scale,
                    )
                    .clicked()
                    {
                        app.purge_artwork_cache();
                    }
                });
            });
        },
    );
    if !open {
        app.settings_sheet_open = false;
        #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
        {
            app.oauth_setup_highlight = false;
        }
    }
    if open_transfer_from_settings {
        app.settings_sheet_open = false;
        #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
        {
            app.oauth_setup_highlight = false;
        }
        app.transfer_sheet_open = true;
    } else if open_offline_from_settings {
        app.settings_sheet_open = false;
        #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
        {
            app.oauth_setup_highlight = false;
        }
        app.offline_sheet_open = true;
    }
    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    if copied_redirect_uri {
        app.notify(format!("Redirect URI kopiert: {MOBILE_OAUTH_REDIRECT_URI}"));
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
}

fn render_privacy_sheet(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    p: LookPalette,
    scale: f32,
    screen: Rect,
    insets: SafeInsets,
) {
    let mut open = app.privacy_sheet_open;
    #[cfg(any(
        feature = "provider-youtube",
        feature = "provider-spotify-gated",
        feature = "provider-spotify-live"
    ))]
    let sheet_title = "Datenschutz & Drittanbieter";
    #[cfg(not(any(
        feature = "provider-youtube",
        feature = "provider-spotify-gated",
        feature = "provider-spotify-live"
    )))]
    let sheet_title = "Datenschutz & Lizenzen";

    render_modal_sheet(
        ctx,
        p,
        scale,
        screen,
        insets,
        "privacy",
        sheet_title,
        0.74,
        580.0,
        &mut open,
        |ui, w| {
            let content_w = (w - 40.0).max(200.0);
            ui.horizontal(|ui| {
                ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                ui.vertical(|ui| {
                    ui.set_width(content_w);
                    #[cfg(all(
                        feature = "provider-youtube",
                        any(
                            feature = "provider-spotify-gated",
                            feature = "provider-spotify-live"
                        )
                    ))]
                    let privacy_copy = "• Keine ZeroLog-Telemetrie, kein ZeroLog-Konto, kein Tracking.\n\
                        • OAuth-Tokens werden ausschliesslich im Android Keystore (AES-256-GCM) gespeichert — niemals im Klartext.\n\
                        • Beim Trennen oder bei Sitzungsablauf (HTTP 401) werden lokale Tokens, Cover-Caches & Metadaten sofort gelöscht.\n\
                        • Drittanbieter (Spotify, Google/YouTube) erheben gemäss ihren eigenen Richtlinien Daten, wenn du dein Konto verbindest.\n\
                        • Kontakt für Rechteinhaber, Compliance & Sicherheit: info@zerolog.ch\n\
                        • Lizenz: MIT (ZeroLog-Code); Schriften: Figtree & JetBrains Mono (SIL OFL 1.1).";
                    #[cfg(all(
                        feature = "provider-youtube",
                        not(any(
                            feature = "provider-spotify-gated",
                            feature = "provider-spotify-live"
                        ))
                    ))]
                    let privacy_copy = "• Keine ZeroLog-Telemetrie, kein ZeroLog-Konto, kein Tracking.\n\
                        • OAuth-Tokens werden ausschliesslich im Android Keystore (AES-256-GCM) gespeichert — niemals im Klartext.\n\
                        • Beim Trennen oder bei Sitzungsablauf (HTTP 401) werden lokale Tokens, Cover-Caches & Metadaten sofort gelöscht.\n\
                        • Drittanbieter (Google/YouTube) erheben gemäss ihren eigenen Richtlinien Daten, wenn du dein Konto verbindest.\n\
                        • Kontakt für Rechteinhaber, Compliance & Sicherheit: info@zerolog.ch\n\
                        • Lizenz: MIT (ZeroLog-Code); Schriften: Figtree & JetBrains Mono (SIL OFL 1.1).";
                    #[cfg(all(
                        not(feature = "provider-youtube"),
                        any(
                            feature = "provider-spotify-gated",
                            feature = "provider-spotify-live"
                        )
                    ))]
                    let privacy_copy = "• Keine ZeroLog-Telemetrie, kein ZeroLog-Konto, kein Tracking.\n\
                        • OAuth-Tokens werden ausschliesslich im Android Keystore (AES-256-GCM) gespeichert — niemals im Klartext.\n\
                        • Beim Trennen oder bei Sitzungsablauf (HTTP 401) werden lokale Tokens, Cover-Caches & Metadaten sofort gelöscht.\n\
                        • Drittanbieter (Spotify) erheben gemäss ihren eigenen Richtlinien Daten, wenn du dein Konto verbindest.\n\
                        • Kontakt für Rechteinhaber, Compliance & Sicherheit: info@zerolog.ch\n\
                        • Lizenz: MIT (ZeroLog-Code); Schriften: Figtree & JetBrains Mono (SIL OFL 1.1).";
                    #[cfg(not(any(
                        feature = "provider-youtube",
                        feature = "provider-spotify-gated",
                        feature = "provider-spotify-live"
                    )))]
                    let privacy_copy = "• Keine ZeroLog-Telemetrie, kein ZeroLog-Konto, kein Tracking.\n\
                        • Core Edition: 100% lokal (Gerätemusik, Live-Radio, Offline-Portabilität) — keine kommerziellen Cloud-Provider einkompiliert.\n\
                        • Kontakt für Rechteinhaber, Compliance & Sicherheit: info@zerolog.ch\n\
                        • Lizenz: MIT (ZeroLog-Code); Schriften: Figtree & JetBrains Mono (SIL OFL 1.1).";

                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(privacy_copy)
                                .font(sfont_regular(13.0, scale))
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
                        vspace(ui, 14.0);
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
                                    Some(p.border_stroke()),
                                    p.focus_ring,
                                    scale,
                                )
                                .clicked()
                                {
                                    open_external_url("https://www.spotify.com/account/apps/");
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
                                    Some(p.border_stroke()),
                                    p.focus_ring,
                                    scale,
                                )
                                .clicked()
                                {
                                    open_external_url("https://myaccount.google.com/permissions");
                                }
                            }
                        });
                    }
                });
            });
        },
    );
    if !open {
        app.privacy_sheet_open = false;
    }
}

#[allow(clippy::too_many_arguments)]
fn render_account_row(
    ui: &mut Ui,
    w: f32,
    p: LookPalette,
    scale: f32,
    name: &str,
    subtitle: &str,
    dot_color: Color32,
    connected: bool,
) -> Option<AccountAction> {
    let mut action = None;
    let row_h = (64.0 * scale.max(1.0)).clamp(64.0, 80.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, row_h), Sense::hover());
    ui.painter()
        .circle_filled(pos2(rect.left() + 30.0, rect.center().y), 6.0, dot_color);
    let right_w = if connected { 164.0 } else { 126.0 };
    let tw = (w - right_w - 52.0).max(80.0);
    paint_single_line_ellipsis(
        ui.painter(),
        pos2(rect.left() + 48.0, rect.top() + row_h * 0.18),
        tw,
        name,
        sfont_semibold(15.0, scale),
        p.text_primary,
    );
    paint_single_line_ellipsis(
        ui.painter(),
        pos2(rect.left() + 48.0, rect.top() + row_h * 0.54),
        tw,
        subtitle,
        sfont_regular(12.0, scale),
        p.text_secondary,
    );

    let btn_box = Rect::from_min_max(
        pos2(
            rect.right() - right_w,
            rect.top() + (row_h - MIN_TOUCH_TARGET_DP) * 0.5,
        ),
        pos2(
            rect.right() - 12.0,
            rect.bottom() - (row_h - MIN_TOUCH_TARGET_DP) * 0.5,
        ),
    );
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(btn_box), |ui| {
        ui.horizontal(|ui| {
            if !connected {
                if small_pill_button(
                    ui,
                    "Verbinden",
                    p.accent,
                    p.on_accent,
                    None,
                    p.focus_ring,
                    scale,
                )
                .clicked()
                {
                    action = Some(AccountAction::Connect);
                }
            } else {
                if circle_icon_button(
                    ui,
                    40.0,
                    p.surface_2,
                    Icon::Refresh,
                    16.0,
                    p.text_primary,
                    "Synchronisieren",
                    p.focus_ring,
                )
                .clicked()
                {
                    action = Some(AccountAction::Sync);
                }
                ui.allocate_exact_size(vec2(4.0, 1.0), Sense::hover());
                if small_pill_button(
                    ui,
                    "Trennen",
                    p.surface_2,
                    p.text_primary,
                    Some(p.border_stroke()),
                    p.focus_ring,
                    scale,
                )
                .clicked()
                {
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
    scale: f32,
    screen: Rect,
    insets: SafeInsets,
) {
    let mut open = app.eq_sheet_open;
    render_modal_sheet(
        ctx,
        p,
        scale,
        screen,
        insets,
        "eq",
        "10-Band Equalizer",
        0.74,
        580.0,
        &mut open,
        |ui, w| {
            let allowed = app.is_local_dsp_allowed();
            if !allowed {
                ui.horizontal(|ui| {
                    ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                    ui.allocate_ui(vec2((w - 40.0).max(160.0), 64.0), |ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(
                                    "Deaktiviert für Drittanbieter-Streams (nur lokale Dateien & Radio).",
                                )
                                .font(sfont_regular(13.0, scale))
                                .color(p.text_secondary),
                            )
                            .wrap(),
                        );
                    });
                });
                return;
            }

            ui.horizontal_wrapped(|ui| {
                ui.allocate_exact_size(vec2(20.0, 1.0), Sense::hover());
                if small_pill_button(
                    ui,
                    if app.eq_enabled { "EQ Aktiv" } else { "EQ Aus" },
                    if app.eq_enabled {
                        p.accent
                    } else {
                        p.surface_2
                    },
                    if app.eq_enabled {
                        p.on_accent
                    } else {
                        p.text_primary
                    },
                    if app.eq_enabled {
                        None
                    } else {
                        Some(p.border_stroke())
                    },
                    p.focus_ring,
                    scale,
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
                    Some(p.border_stroke()),
                    p.focus_ring,
                    scale,
                )
                .clicked()
                {
                    app.apply_eq_preset([0.0; 10]);
                }
                ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                if small_pill_button(
                    ui,
                    "Bass",
                    p.surface_2,
                    p.text_primary,
                    Some(p.border_stroke()),
                    p.focus_ring,
                    scale,
                )
                .clicked()
                {
                    app.apply_eq_preset([5.0, 4.0, 2.5, 1.0, 0.0, 0.0, 0.5, 1.0, 1.5, 1.0]);
                }
                ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                if small_pill_button(
                    ui,
                    "Studio",
                    p.surface_2,
                    p.text_primary,
                    Some(p.border_stroke()),
                    p.focus_ring,
                    scale,
                )
                .clicked()
                {
                    app.apply_eq_preset([2.5, 1.5, 0.0, 0.0, 0.5, 1.5, 2.0, 2.5, 2.0, 1.5]);
                }
            });

            vspace(ui, 8.0);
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
                    ui.allocate_exact_size(vec2(20.0, MIN_TOUCH_TARGET_DP), Sense::hover());
                    let (lr, _) =
                        ui.allocate_exact_size(vec2(60.0, MIN_TOUCH_TARGET_DP), Sense::hover());
                    ui.painter().text(
                        lr.left_center(),
                        Align2::LEFT_CENTER,
                        &lbl,
                        sfont_mono(11.5, scale),
                        p.text_secondary,
                    );
                    let sw = (w - 160.0).max(100.0);
                    if let Some(nf) = interactive_scrubber(
                        ui,
                        sw,
                        frac,
                        p.accent,
                        p.surface_3,
                        p.focus_ring,
                        &lbl,
                    ) {
                        app.eq_gains_db[idx] =
                            EQ_MIN_GAIN_DB + nf * (EQ_MAX_GAIN_DB - EQ_MIN_GAIN_DB);
                        app.eq_enabled = true;
                        app.push_eq_to_audio();
                    }
                    let (vr, _) =
                        ui.allocate_exact_size(vec2(56.0, MIN_TOUCH_TARGET_DP), Sense::hover());
                    ui.painter().text(
                        vr.right_center(),
                        Align2::RIGHT_CENTER,
                        format!("{:+.1}", app.eq_gains_db[idx]),
                        sfont_mono(11.5, scale),
                        p.text_primary,
                    );
                });
            }
        },
    );
    if !open {
        app.eq_sheet_open = false;
    }
}

#[allow(clippy::too_many_arguments)]
fn render_snackbar(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    p: LookPalette,
    scale: f32,
    screen: Rect,
    insets: SafeInsets,
    bottom_offset: f32,
) {
    let Some((msg, shown_at)) = &app.snackbar else {
        return;
    };
    if shown_at.elapsed().as_secs_f32() > 4.0 {
        app.snackbar = None;
        return;
    }
    let msg = msg.clone();
    let usable_w = (screen.width() - insets.left - insets.right).max(200.0);
    let bar_w = (usable_w - 32.0).clamp(200.0, 420.0);
    let cx = screen.left() + insets.left + usable_w * 0.5;
    let pos = pos2(
        cx - bar_w * 0.5,
        (screen.bottom() - bottom_offset - 46.0).max(insets.top + 8.0),
    );

    // Only snackbars live on Order::Tooltip so they NEVER collide with bottom sheets on Order::Foreground!
    egui::Area::new(Id::new("mobile_snackbar"))
        .order(Order::Tooltip)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(bar_w, 44.0), Sense::hover());
            ui.painter().rect(
                r,
                CornerRadius::same(10),
                p.surface_3,
                p.border_stroke(),
                StrokeKind::Inside,
            );
            paint_single_line_ellipsis(
                ui.painter(),
                pos2(r.left() + 14.0, r.top() + 13.0),
                bar_w - 28.0,
                &msg,
                sfont_medium(13.0, scale),
                p.text_primary,
            );
        });
}

/// Strictly opt-in local diagnostic Perf HUD pill (top-right, respecting `insets.top` & `insets.right`).
///
/// Displays active performance profile, frame time ms / smoothed FPS, and `/proc/self/status` `VmRSS` MiB.
/// Zero telemetry egress, `interactable(false)` so touch input always passes through cleanly.
fn render_local_perf_hud_pill(
    app: &MobileMusicApp,
    ctx: &egui::Context,
    p: LookPalette,
    scale: f32,
    screen: Rect,
    insets: SafeInsets,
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
    let press_col = match snap.memory_pressure {
        MemoryPressureLevel::Normal => p.success,
        MemoryPressureLevel::Elevated => p.warning,
        MemoryPressureLevel::Critical => p.danger,
    };
    let hud_text = format!(
        "{prof_short} · {:.1}ms ({:.0}fps) · {:.1}MiB",
        snap.mean_ms, snap.live_fps, snap.current_rss_mib
    );

    let usable_w = (screen.width() - insets.left - insets.right).max(180.0);
    let pill_w = (usable_w - 24.0).clamp(160.0, 286.0);
    let pill_h = 26.0;
    let pos = pos2(
        (screen.right() - insets.right - 12.0 - pill_w).max(screen.left() + insets.left + 8.0),
        screen.top() + insets.top + 6.0,
    );

    let area_resp = egui::Area::new(Id::new("mobile_local_perf_hud_pill"))
        .order(Order::Foreground)
        .interactable(false)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(vec2(pill_w, pill_h), Sense::hover());
            resp.widget_info(|| {
                WidgetInfo::labeled(
                    WidgetType::Label,
                    true,
                    format!("Lokales Diagnose-Perf-HUD (0 Telemetrie): {hud_text}"),
                )
            });
            ui.painter().rect(
                r,
                CornerRadius::same(13),
                Color32::from_rgba_unmultiplied(p.surface_2.r(), p.surface_2.g(), p.surface_2.b(), 236),
                Stroke::new(1.0_f32, press_col),
                StrokeKind::Inside,
            );
            ui.painter()
                .circle_filled(pos2(r.left() + 10.0, r.center().y), 3.5, press_col);
            paint_single_line_ellipsis(
                ui.painter(),
                pos2(r.left() + 19.0, r.top() + 5.5),
                (pill_w - 28.0).max(80.0),
                &hud_text,
                sfont_mono(11.5, scale.min(1.05)),
                p.text_primary,
            );
        });
    ctx.move_to_top(area_resp.response.layer_id);
}
