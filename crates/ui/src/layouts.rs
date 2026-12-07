//! Unified multi-layout desktop UI renderer (`Library`, `Discovery`, `Classic`).
//!
//! All three layouts consume the exact same [`AppViewModel`] and emit the same
//! [`UiAction`] stream with zero duplicated business logic. Switching layouts
//! NEVER touches `current_track`, `position_ms`, `queue`, or `search_query`.

use std::collections::HashSet;

use egui::{Color32, CornerRadius, Frame, Id, Key, Layout, Margin, Modifiers, RichText, Stroke};
use nmp_core::{
    AccountStatus, LayoutMode, PlaybackBackend, PlayerState, PolicyGate, PolicyStatus, ProviderId,
    RepeatMode, Track, UiDensity,
};

use crate::panels::{
    render_accounts_panel, render_diagnostics_panel, render_pill, render_settings_panel,
};
use crate::theme::{apply_theme, backend_badge_colors, layout_accent_for_theme};
use crate::viewmodel::{
    format_duration_ms, layout_mode_label, next_repeat_mode, playback_backend_badge,
    policy_status_label, AppViewModel, NavSection, UiAction,
};

const FOCUS_SEARCH_KEY: &str = "nmp_ui_focus_search";
const CLASSIC_SORT_KEY: &str = "nmp_ui_classic_sort";

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum ClassicSortColumn {
    Index,
    Title,
    Artist,
    Album,
    Duration,
    Codec,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct ClassicSortState {
    column: ClassicSortColumn,
    ascending: bool,
}

impl Default for ClassicSortState {
    fn default() -> Self {
        Self {
            column: ClassicSortColumn::Index,
            ascending: true,
        }
    }
}

/// Renders the entire ZeroLog Native Music Player desktop interface over a
/// single unified [`AppViewModel`] and returns all [`UiAction`]s triggered during
/// this frame.
pub fn render_app(ctx: &egui::Context, vm: &mut AppViewModel) -> Vec<UiAction> {
    apply_theme(ctx, vm.theme, vm.layout, vm.density, vm.font_scale);

    let mut actions = Vec::new();
    handle_keyboard_shortcuts(ctx, vm, &mut actions);

    // 1. Top bar
    render_top_bar(ctx, vm, &mut actions);

    // 2. Fixed bottom transport bar
    render_transport_bar(ctx, vm, &mut actions);

    // 3. Left resizable sidebar
    render_sidebar(ctx, vm, &mut actions);

    // 4. Optional right queue panel
    if vm.show_queue {
        render_queue_panel(ctx, vm, &mut actions);
    }

    // 5. Center workspace
    egui::CentralPanel::default().show(ctx, |ui| {
        if let Some(banner) = vm.status_banner.clone() {
            render_status_banner(ui, &banner, &mut vm.status_banner);
            ui.add_space(6.0);
        }

        match vm.active_section {
            NavSection::Accounts => render_accounts_panel(ui, vm, &mut actions),
            NavSection::Settings => render_settings_panel(ui, vm, &mut actions),
            NavSection::Diagnostics => render_diagnostics_panel(ui, vm),
            NavSection::Home
            | NavSection::Search
            | NavSection::Library
            | NavSection::Playlists
            | NavSection::Local => render_media_workspace(ctx, ui, vm, &mut actions),
        }
    });

    actions
}

fn handle_keyboard_shortcuts(
    ctx: &egui::Context,
    vm: &mut AppViewModel,
    actions: &mut Vec<UiAction>,
) {
    let wants_text = ctx.wants_keyboard_input();
    let mut focus_search = false;

    ctx.input_mut(|input| {
        // Alt+1/2/3 switches layout without touching playback, queue, or search.
        if input.consume_key(Modifiers::ALT, Key::Num1) {
            if vm.layout != LayoutMode::Library {
                vm.switch_layout(LayoutMode::Library);
                actions.push(UiAction::SwitchLayout(LayoutMode::Library));
            }
        } else if input.consume_key(Modifiers::ALT, Key::Num2) {
            if vm.layout != LayoutMode::Discovery {
                vm.switch_layout(LayoutMode::Discovery);
                actions.push(UiAction::SwitchLayout(LayoutMode::Discovery));
            }
        } else if input.consume_key(Modifiers::ALT, Key::Num3) && vm.layout != LayoutMode::Classic {
            vm.switch_layout(LayoutMode::Classic);
            actions.push(UiAction::SwitchLayout(LayoutMode::Classic));
        }

        // Ctrl+F / Cmd+F focuses search input.
        if input.consume_key(Modifiers::COMMAND, Key::F) {
            focus_search = true;
        }

        // Space toggles play/pause only when no text widget is focused.
        if !wants_text && input.consume_key(Modifiers::NONE, Key::Space) {
            actions.push(UiAction::TogglePlayPause);
        }
    });

    if focus_search {
        ctx.data_mut(|data| data.insert_temp(Id::new(FOCUS_SEARCH_KEY), true));
        if !vm.active_section.is_media_view() {
            vm.active_section = NavSection::Search;
        }
    }
}

fn render_top_bar(ctx: &egui::Context, vm: &mut AppViewModel, actions: &mut Vec<UiAction>) {
    let dark_mode = ctx.style().visuals.dark_mode;
    let accent = layout_accent_for_theme(vm.layout, dark_mode);
    let backend = vm.active_backend();
    let (badge_bg, badge_fg) = backend_badge_colors(backend, dark_mode);

    egui::TopBottomPanel::top("nmp_top_bar").show(ctx, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("ZeroLog Music").strong().color(accent));
            ui.separator();

            for mode in [
                LayoutMode::Library,
                LayoutMode::Discovery,
                LayoutMode::Classic,
            ] {
                let selected = vm.layout == mode;
                if ui
                    .selectable_label(selected, layout_mode_label(mode))
                    .clicked()
                    && !selected
                {
                    vm.switch_layout(mode);
                    actions.push(UiAction::SwitchLayout(mode));
                }
            }

            ui.separator();
            ui.label(RichText::new(vm.active_provider.display_name()).strong());
            render_pill(ui, playback_backend_badge(backend), badge_bg, badge_fg);

            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                let queue_label = if vm.queue.is_empty() {
                    "Queue".to_string()
                } else {
                    format!("Queue ({})", vm.queue.len())
                };
                if ui.selectable_label(vm.show_queue, queue_label).clicked() {
                    vm.show_queue = !vm.show_queue;
                    actions.push(UiAction::ToggleQueue);
                }
            });
        });
    });
}

fn render_sidebar(ctx: &egui::Context, vm: &mut AppViewModel, actions: &mut Vec<UiAction>) {
    let dark_mode = ctx.style().visuals.dark_mode;
    let accent = layout_accent_for_theme(vm.layout, dark_mode);

    let panel_response = egui::SidePanel::left("nmp_sidebar")
        .resizable(true)
        .default_width(vm.sidebar_width.clamp(160.0, 360.0))
        .width_range(160.0..=360.0)
        .show(ctx, |ui| {
            ui.add_space(4.0);
            ui.label(RichText::new("Provider").small().strong());

            let provider_list: Vec<ProviderId> = if !vm.accounts.is_empty() {
                vm.accounts.iter().map(|acc| acc.provider).collect()
            } else {
                ProviderId::all().to_vec()
            };

            egui::ComboBox::from_id_salt("nmp_provider_selector")
                .width(ui.available_width())
                .selected_text(vm.active_provider.display_name())
                .show_ui(ui, |ui| {
                    for provider in provider_list {
                        let backend = vm
                            .accounts
                            .iter()
                            .find(|a| a.provider == provider)
                            .map(|a| a.capabilities.playback_backend)
                            .unwrap_or_else(|| {
                                crate::viewmodel::default_backend_for_provider(provider)
                            });
                        let label = format!(
                            "{} [{}]",
                            provider.display_name(),
                            playback_backend_badge(backend)
                        );
                        let selected = vm.active_provider == provider;
                        if ui.selectable_label(selected, label).clicked() && !selected {
                            vm.active_provider = provider;
                            actions.push(UiAction::SwitchProvider(provider));
                        }
                    }
                });

            ui.add_space(10.0);
            ui.label(RichText::new("Navigation").small().strong());
            ui.add_space(2.0);

            for section in NavSection::all() {
                let selected = vm.active_section == *section;
                let text = if selected {
                    RichText::new(section.display_name()).strong().color(accent)
                } else {
                    RichText::new(section.display_name())
                };
                if ui.selectable_label(selected, text).clicked() {
                    vm.active_section = *section;
                }
            }

            if vm.active_provider == ProviderId::Local || vm.active_section == NavSection::Local {
                ui.add_space(12.0);
                ui.separator();
                ui.add_space(6.0);
                if ui.button("Scan Local Folder").clicked() {
                    actions.push(UiAction::ScanLocalFolder);
                }
            }
        });

    let width = panel_response.response.rect.width();
    if width.is_finite() && width >= 160.0 {
        vm.sidebar_width = width;
    }
}

fn render_queue_panel(ctx: &egui::Context, vm: &mut AppViewModel, actions: &mut Vec<UiAction>) {
    let can_play = vm.active_provider_can_play_in_app();
    let backend = vm.active_backend();
    let row_height = row_height_for_density(vm.density, vm.font_scale);

    egui::SidePanel::right("nmp_queue_panel")
        .resizable(true)
        .default_width(260.0)
        .width_range(200.0..=420.0)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Queue ({})", vm.queue.len())).strong());
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Close").clicked() {
                        vm.show_queue = false;
                        actions.push(UiAction::ToggleQueue);
                    }
                });
            });
            ui.separator();

            if vm.queue.is_empty() {
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Queue is empty.")
                        .small()
                        .color(ui.visuals().weak_text_color()),
                );
                return;
            }

            egui::ScrollArea::vertical()
                .id_salt("nmp_queue_scroll")
                .show_rows(ui, row_height, vm.queue.len(), |ui, row_range| {
                    for idx in row_range {
                        let track = &vm.queue[idx];
                        let is_current = vm
                            .current_track
                            .as_ref()
                            .is_some_and(|cur| cur.id == track.id);

                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("{}.", idx + 1)).small().monospace());
                            let title = if is_current {
                                RichText::new(&track.title).strong()
                            } else {
                                RichText::new(&track.title)
                            };
                            let sense = if can_play {
                                egui::Sense::click()
                            } else {
                                egui::Sense::hover()
                            };
                            let resp = ui.add(egui::Label::new(title).truncate().sense(sense));
                            if resp.clicked() && can_play {
                                actions.push(UiAction::PlayTrack(track.id.clone()));
                            }
                            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(
                                    RichText::new(format_duration_ms(track.duration_ms))
                                        .small()
                                        .monospace(),
                                );
                                if !can_play && backend == PlaybackBackend::ExternalLink {
                                    if let Some(url) = &track.external_url {
                                        if ui.small_button("Open").clicked() {
                                            actions.push(UiAction::OpenExternalUrl(url.clone()));
                                        }
                                    }
                                }
                            });
                        });
                    }
                });
        });
}

fn render_transport_bar(ctx: &egui::Context, vm: &mut AppViewModel, actions: &mut Vec<UiAction>) {
    let dark_mode = ctx.style().visuals.dark_mode;
    let backend = vm.active_backend();
    let (badge_bg, badge_fg) = backend_badge_colors(backend, dark_mode);
    let can_play = vm.active_provider_can_play_in_app() || vm.current_track.is_some();
    let can_seek = vm.active_provider_can_seek() && vm.duration_ms > 0;

    egui::TopBottomPanel::bottom("nmp_transport_bar").show(ctx, |ui| {
        ui.add_space(4.0);
        ui.columns(3, |columns| {
            // Left: current track metadata & attribution
            columns[0].vertical(|ui| {
                if let Some(track) = &vm.current_track {
                    ui.add(egui::Label::new(RichText::new(&track.title).strong()).truncate());
                    let subtitle = if let Some(attr) = &track.attribution {
                        format!("{}  •  {}", track.artist, attr)
                    } else {
                        track.artist.clone()
                    };
                    ui.add(
                        egui::Label::new(
                            RichText::new(subtitle)
                                .small()
                                .color(ui.visuals().weak_text_color()),
                        )
                        .truncate(),
                    );
                } else {
                    ui.label(RichText::new("No track playing").strong());
                    ui.label(
                        RichText::new(player_state_label(&vm.player_state))
                            .small()
                            .color(ui.visuals().weak_text_color()),
                    );
                }
            });

            // Center: transport controls + seek bar
            columns[1].vertical_centered(|ui| {
                ui.horizontal(|ui| {
                    let shuffle_text = if vm.shuffle { "Shuffle: On" } else { "Shuffle" };
                    if ui.selectable_label(vm.shuffle, shuffle_text).clicked() {
                        vm.shuffle = !vm.shuffle;
                        actions.push(UiAction::ToggleShuffle);
                    }

                    if ui
                        .add_enabled(can_play, egui::Button::new("Prev"))
                        .clicked()
                    {
                        actions.push(UiAction::Previous);
                    }

                    let play_label = match vm.player_state {
                        PlayerState::Playing => "Pause",
                        PlayerState::Loading | PlayerState::Buffering => "Loading…",
                        _ => "Play",
                    };
                    let play_resp = ui.add_enabled(can_play, egui::Button::new(play_label));
                    if play_resp.clicked() {
                        actions.push(UiAction::TogglePlayPause);
                    } else if !can_play {
                        play_resp.on_disabled_hover_text(
                            "In-app playback is unavailable for the active provider.",
                        );
                    }

                    if ui
                        .add_enabled(can_play, egui::Button::new("Next"))
                        .clicked()
                    {
                        actions.push(UiAction::Next);
                    }

                    let repeat_label = match vm.repeat {
                        RepeatMode::Off => "Repeat: Off",
                        RepeatMode::All => "Repeat: All",
                        RepeatMode::One => "Repeat: One",
                    };
                    if ui
                        .selectable_label(vm.repeat != RepeatMode::Off, repeat_label)
                        .clicked()
                    {
                        vm.repeat = next_repeat_mode(vm.repeat);
                        actions.push(UiAction::CycleRepeat);
                    }
                });

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format_duration_ms(vm.position_ms))
                            .small()
                            .monospace(),
                    );

                    let max_dur = vm.duration_ms.max(1);
                    let mut pos = vm.position_ms.min(max_dur);
                    let slider = egui::Slider::new(&mut pos, 0..=max_dur).show_value(false);
                    if ui.add_enabled(can_seek, slider).changed() {
                        vm.position_ms = pos;
                        actions.push(UiAction::SeekMs(pos));
                    }

                    ui.label(
                        RichText::new(format_duration_ms(vm.duration_ms))
                            .small()
                            .monospace(),
                    );
                });
            });

            // Right: active backend indicator + volume / mute
            columns[2].with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                let mut vol = vm.volume.clamp(0.0, 1.0);
                let slider = egui::Slider::new(&mut vol, 0.0..=1.0)
                    .show_value(false)
                    .max_decimals(2);
                if ui.add(slider).changed() {
                    vm.volume = vol;
                    actions.push(UiAction::SetVolume(vol));
                }

                let mute_label = if vm.muted { "Unmute" } else { "Mute" };
                if ui.selectable_label(vm.muted, mute_label).clicked() {
                    vm.muted = !vm.muted;
                    actions.push(UiAction::ToggleMute);
                }

                render_pill(ui, playback_backend_badge(backend), badge_bg, badge_fg);
            });
        });
        ui.add_space(4.0);
    });
}

fn render_status_banner(ui: &mut egui::Ui, banner: &str, status_banner: &mut Option<String>) {
    Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .stroke(Stroke::new(1.0_f32, ui.visuals().hyperlink_color))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(banner);
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Dismiss").clicked() {
                        *status_banner = None;
                    }
                });
            });
        });
}

fn render_media_workspace(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    vm: &mut AppViewModel,
    actions: &mut Vec<UiAction>,
) {
    let policy = vm.active_policy();
    let backend = vm.active_backend();
    let account_status = vm.active_account().map(|a| a.status.clone());

    render_provider_capability_banner(ui, vm, backend, &policy, account_status.as_ref(), actions);

    if vm.active_section == NavSection::Local {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Local Library").strong());
            if ui.button("Scan Local Folder").clicked() {
                actions.push(UiAction::ScanLocalFolder);
            }
        });
        ui.add_space(4.0);
    }

    let filtered_indices = vm.filtered_track_indices();

    match vm.layout {
        LayoutMode::Library => render_library_layout(ctx, ui, vm, &filtered_indices, actions),
        LayoutMode::Discovery => render_discovery_layout(ctx, ui, vm, &filtered_indices, actions),
        LayoutMode::Classic => render_classic_layout(ctx, ui, vm, &filtered_indices, actions),
    }
}

/// Renders an honest capability/policy banner whenever the active provider
/// cannot perform native in-app playback (Blocked, External Only, Preview, or Remote Control),
/// plus the explicit opt-in "Connect at your own risk (BYO yt-dlp)" control for YouTube Music.
fn render_provider_capability_banner(
    ui: &mut egui::Ui,
    vm: &mut AppViewModel,
    backend: PlaybackBackend,
    policy: &PolicyGate,
    account_status: Option<&AccountStatus>,
    actions: &mut Vec<UiAction>,
) {
    let provider = vm.active_provider;
    let dark_mode = ui.visuals().dark_mode;

    let is_blocked = backend == PlaybackBackend::Unavailable
        || policy.is_blocked()
        || matches!(account_status, Some(AccountStatus::Blocked { .. }));

    let is_external =
        backend == PlaybackBackend::ExternalLink || policy.status == PolicyStatus::ExternalOnly;

    if provider == ProviderId::YouTubeMusic && vm.youtube_opt_in_enabled && !is_blocked {
        Frame::new()
            .fill(if dark_mode {
                Color32::from_rgb(62, 40, 18)
            } else {
                Color32::from_rgb(254, 238, 214)
            })
            .stroke(Stroke::new(1.0_f32, ui.visuals().warn_fg_color))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("YouTube Music — Connected at Your Own Risk (BYO yt-dlp)")
                            .strong()
                            .color(ui.visuals().warn_fg_color),
                    );
                    if ui.button("Disconnect").clicked() {
                        vm.youtube_opt_in_enabled = false;
                        actions.push(UiAction::SetYouTubeOptIn {
                            enabled: false,
                            risk_acknowledged: false,
                            resolver_binary: vm.youtube_resolver_binary.clone(),
                        });
                    }
                });
                ui.label(
                    RichText::new(format!(
                        "Using local resolver '{}' at your sole responsibility. ZeroLog bundles zero DRM/ad bypass.",
                        vm.youtube_resolver_binary
                    ))
                    .small(),
                );
            });
        ui.add_space(8.0);
        return;
    }

    if is_blocked {
        let (reason, adr_ref) = match account_status {
            Some(AccountStatus::Blocked { reason, adr_ref }) => (reason.as_str(), adr_ref.as_str()),
            _ => (policy.notes.as_str(), policy.adr_ref.as_str()),
        };

        Frame::new()
            .fill(if dark_mode {
                Color32::from_rgb(66, 20, 22)
            } else {
                Color32::from_rgb(254, 226, 226)
            })
            .stroke(Stroke::new(1.0_f32, ui.visuals().error_fg_color))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!(
                        "{} — Blocked / Roadmap ({})",
                        provider.display_name(),
                        policy_status_label(policy.status)
                    ))
                    .strong()
                    .color(ui.visuals().error_fg_color),
                );
                ui.label(RichText::new(reason).small());
                ui.label(
                    RichText::new(format!(
                        "Reference: {adr_ref}  •  Native playback disabled by default."
                    ))
                    .small()
                    .monospace(),
                );
                if provider == ProviderId::YouTubeMusic {
                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Local resolver binary:").small());
                        ui.text_edit_singleline(&mut vm.youtube_resolver_binary);
                    });
                    ui.checkbox(
                        &mut vm.youtube_opt_in_risk_checked,
                        "I understand YouTube ToS prohibits audio extraction and connect at my own risk using my local yt-dlp binary.",
                    );
                    let can_connect =
                        vm.youtube_opt_in_risk_checked && !vm.youtube_resolver_binary.trim().is_empty();
                    if ui
                        .add_enabled(can_connect, egui::Button::new("Connect at your own risk"))
                        .clicked()
                    {
                        actions.push(UiAction::SetYouTubeOptIn {
                            enabled: true,
                            risk_acknowledged: true,
                            resolver_binary: vm.youtube_resolver_binary.clone(),
                        });
                    }
                }
            });
        ui.add_space(8.0);
    } else if is_external {
        Frame::new()
            .fill(if dark_mode {
                Color32::from_rgb(62, 40, 18)
            } else {
                Color32::from_rgb(254, 238, 214)
            })
            .stroke(Stroke::new(1.0_f32, ui.visuals().warn_fg_color))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!(
                        "{} — External Only (Open in Browser)",
                        provider.display_name()
                    ))
                    .strong()
                    .color(ui.visuals().warn_fg_color),
                );
                ui.label(RichText::new(&policy.notes).small());
                ui.label(
                    RichText::new(format!(
                        "Reference: {}  •  Use \"Open in Browser\" on any item.",
                        policy.adr_ref
                    ))
                    .small()
                    .monospace(),
                );
            });
        ui.add_space(8.0);
    } else if backend == PlaybackBackend::Preview {
        Frame::new()
            .fill(ui.visuals().faint_bg_color)
            .stroke(Stroke::new(1.0_f32, ui.visuals().warn_fg_color))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!(
                        "{}: Preview playback only (short authorized clips).",
                        provider.display_name()
                    ))
                    .small(),
                );
            });
        ui.add_space(6.0);
    } else if backend == PlaybackBackend::RemoteControl {
        Frame::new()
            .fill(ui.visuals().faint_bg_color)
            .stroke(Stroke::new(1.0_f32, ui.visuals().hyperlink_color))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!(
                        "{}: Remote Control backend (controls an authorized external playback device).",
                        provider.display_name()
                    ))
                    .small(),
                );
            });
        ui.add_space(6.0);
    }
}

/// **Library layout** (emerald accent): compact header + quick-pick album/playlist
/// cards + O(visible rows) virtualized track list.
fn render_library_layout(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    vm: &mut AppViewModel,
    filtered_indices: &[usize],
    actions: &mut Vec<UiAction>,
) {
    let dark_mode = ui.visuals().dark_mode;
    let accent = layout_accent_for_theme(LayoutMode::Library, dark_mode);

    // Compact header with inline search
    ui.horizontal_wrapped(|ui| {
        ui.heading(RichText::new(vm.active_section.display_name()).color(accent));
        ui.label(
            RichText::new(format!(
                "{} / {} tracks",
                filtered_indices.len(),
                vm.tracks.len()
            ))
            .small()
            .color(ui.visuals().weak_text_color()),
        );
        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
            render_search_input(ctx, ui, vm, 240.0, actions);
        });
    });

    ui.add_space(6.0);

    // Quick-pick album / playlist cards
    let cards = collect_quick_picks(vm, 6);
    if !cards.is_empty() {
        ui.label(
            RichText::new(if vm.active_section == NavSection::Playlists {
                "Playlists"
            } else {
                "Quick Picks"
            })
            .small()
            .strong(),
        );
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for (title, subtitle, filter_value) in cards {
                Frame::new()
                    .fill(ui.visuals().window_fill)
                    .stroke(Stroke::new(
                        1.0_f32,
                        ui.visuals().widgets.noninteractive.bg_stroke.color,
                    ))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_min_width(150.0);
                        ui.set_max_width(210.0);
                        ui.vertical(|ui| {
                            if ui
                                .add(
                                    egui::Label::new(RichText::new(&title).strong())
                                        .truncate()
                                        .sense(egui::Sense::click()),
                                )
                                .clicked()
                            {
                                vm.search_query = filter_value.clone();
                                actions.push(UiAction::SearchChanged(filter_value));
                            }
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&subtitle)
                                        .small()
                                        .color(ui.visuals().weak_text_color()),
                                )
                                .truncate(),
                            );
                        });
                    });
            }
        });
        ui.add_space(8.0);
    }

    ui.separator();
    ui.add_space(4.0);

    // Virtualized track list: O(visible rows)
    render_virtualized_track_list(ui, vm, filtered_indices, "nmp_library_tracks", actions);
}

/// **Discovery layout** (crimson accent): prominent top search bar + horizontal
/// album/playlist shelf + O(visible rows) virtualized track list.
fn render_discovery_layout(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    vm: &mut AppViewModel,
    filtered_indices: &[usize],
    actions: &mut Vec<UiAction>,
) {
    let dark_mode = ui.visuals().dark_mode;
    let accent = layout_accent_for_theme(LayoutMode::Discovery, dark_mode);

    // Prominent full-width search bar at top
    Frame::new()
        .fill(ui.visuals().window_fill)
        .stroke(Stroke::new(1.0_f32, accent))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Search").strong().color(accent));
                let search_width = (ui.available_width() - 120.0).max(160.0);
                render_search_input(ctx, ui, vm, search_width, actions);
                ui.label(
                    RichText::new(format!("{} results", filtered_indices.len()))
                        .small()
                        .color(ui.visuals().weak_text_color()),
                );
            });
        });

    ui.add_space(10.0);

    // Horizontal album / playlist shelf
    let shelf_items = collect_quick_picks(vm, 12);
    if !shelf_items.is_empty() {
        ui.label(
            RichText::new(if vm.active_section == NavSection::Playlists {
                "Featured Playlists"
            } else {
                "Albums & Playlists"
            })
            .strong()
            .color(accent),
        );
        ui.add_space(4.0);

        egui::ScrollArea::horizontal()
            .id_salt("nmp_discovery_shelf")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (title, subtitle, filter_value) in shelf_items {
                        Frame::new()
                            .fill(ui.visuals().window_fill)
                            .stroke(Stroke::new(
                                1.0_f32,
                                ui.visuals().widgets.noninteractive.bg_stroke.color,
                            ))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(12, 10))
                            .show(ui, |ui| {
                                ui.set_width(160.0);
                                ui.vertical(|ui| {
                                    // Subtle accent bar representing album cover slot
                                    Frame::new()
                                        .fill(Color32::from_rgba_unmultiplied(
                                            accent.r(),
                                            accent.g(),
                                            accent.b(),
                                            38,
                                        ))
                                        .corner_radius(CornerRadius::same(4))
                                        .inner_margin(Margin::symmetric(6, 12))
                                        .show(ui, |ui| {
                                            ui.centered_and_justified(|ui| {
                                                let initial = title
                                                    .chars()
                                                    .next()
                                                    .unwrap_or('#')
                                                    .to_uppercase()
                                                    .to_string();
                                                ui.label(
                                                    RichText::new(initial).strong().color(accent),
                                                );
                                            });
                                        });
                                    ui.add_space(6.0);
                                    if ui
                                        .add(
                                            egui::Label::new(RichText::new(&title).strong())
                                                .truncate()
                                                .sense(egui::Sense::click()),
                                        )
                                        .clicked()
                                    {
                                        vm.search_query = filter_value.clone();
                                        actions.push(UiAction::SearchChanged(filter_value));
                                    }
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&subtitle)
                                                .small()
                                                .color(ui.visuals().weak_text_color()),
                                        )
                                        .truncate(),
                                    );
                                });
                            });
                    }
                });
            });
        ui.add_space(10.0);
    }

    ui.label(RichText::new("Tracks").strong());
    ui.add_space(4.0);

    // Virtualized tracks list
    render_virtualized_track_list(ui, vm, filtered_indices, "nmp_discovery_tracks", actions);
}

/// **Classic layout** (VLC-inspired amber accent): ultra-compact sortable table
/// (`# | Title | Artist | Album | Time | Codec`) with zero decorative cards.
fn render_classic_layout(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    vm: &mut AppViewModel,
    filtered_indices: &[usize],
    actions: &mut Vec<UiAction>,
) {
    let dark_mode = ui.visuals().dark_mode;
    let accent = layout_accent_for_theme(LayoutMode::Classic, dark_mode);
    let can_play = vm.active_provider_can_play_in_app();
    let backend = vm.active_backend();

    // Compact filter bar
    ui.horizontal(|ui| {
        ui.label(RichText::new("Filter:").small().strong());
        render_search_input(ctx, ui, vm, 220.0, actions);
        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format!(
                    "{} / {} items",
                    filtered_indices.len(),
                    vm.tracks.len()
                ))
                .small()
                .monospace(),
            );
        });
    });
    ui.separator();

    // Read / update transient sort state in egui context memory
    let mut sort_state = ctx.data_mut(|d| {
        d.get_temp::<ClassicSortState>(Id::new(CLASSIC_SORT_KEY))
            .unwrap_or_default()
    });

    let avail_w = ui.available_width().max(480.0);
    let col_num = 46.0;
    let col_action = 84.0;
    let col_time = 64.0;
    let col_codec = 68.0;
    let flex = (avail_w - col_num - col_action - col_time - col_codec - 48.0).max(180.0);
    let col_title = flex * 0.42;
    let col_artist = flex * 0.30;
    let col_album = flex * 0.28;

    // Sortable column header row
    ui.horizontal(|ui| {
        sort_header(
            ui,
            "#",
            ClassicSortColumn::Index,
            col_num,
            &mut sort_state,
            accent,
        );
        ui.allocate_ui(egui::vec2(col_action, 18.0), |ui| {
            ui.label(RichText::new("Action").small().strong());
        });
        sort_header(
            ui,
            "Title",
            ClassicSortColumn::Title,
            col_title,
            &mut sort_state,
            accent,
        );
        sort_header(
            ui,
            "Artist",
            ClassicSortColumn::Artist,
            col_artist,
            &mut sort_state,
            accent,
        );
        sort_header(
            ui,
            "Album",
            ClassicSortColumn::Album,
            col_album,
            &mut sort_state,
            accent,
        );
        sort_header(
            ui,
            "Time",
            ClassicSortColumn::Duration,
            col_time,
            &mut sort_state,
            accent,
        );
        sort_header(
            ui,
            "Codec",
            ClassicSortColumn::Codec,
            col_codec,
            &mut sort_state,
            accent,
        );
    });
    ctx.data_mut(|d| d.insert_temp(Id::new(CLASSIC_SORT_KEY), sort_state));
    ui.separator();

    // Sort filtered index vector without mutating vm.tracks
    let mut sorted_indices = filtered_indices.to_vec();
    sort_track_indices(&vm.tracks, &mut sorted_indices, sort_state);

    let row_height = (18.0 * vm.font_scale.clamp(0.75, 2.0)).max(16.0);

    if sorted_indices.is_empty() {
        ui.add_space(8.0);
        ui.label(
            RichText::new("No matching tracks.")
                .small()
                .color(ui.visuals().weak_text_color()),
        );
        return;
    }

    egui::ScrollArea::vertical()
        .id_salt("nmp_classic_table")
        .show_rows(ui, row_height, sorted_indices.len(), |ui, row_range| {
            for row_idx in row_range {
                let track_idx = sorted_indices[row_idx];
                let track = &vm.tracks[track_idx];
                let is_current = vm
                    .current_track
                    .as_ref()
                    .is_some_and(|cur| cur.id == track.id);

                let row_bg = if is_current {
                    ui.visuals().selection.bg_fill
                } else if row_idx % 2 == 1 {
                    ui.visuals().faint_bg_color
                } else {
                    Color32::TRANSPARENT
                };

                Frame::new()
                    .fill(row_bg)
                    .inner_margin(Margin::symmetric(2, 1))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.allocate_ui(egui::vec2(col_num, row_height), |ui| {
                                let num = track.track_number.unwrap_or((track_idx + 1) as u32);
                                ui.label(RichText::new(format!("{num}")).small().monospace());
                            });

                            ui.allocate_ui(egui::vec2(col_action, row_height), |ui| {
                                render_honest_track_action(ui, track, can_play, backend, actions);
                            });

                            ui.allocate_ui(egui::vec2(col_title, row_height), |ui| {
                                let text = if is_current {
                                    RichText::new(&track.title).small().strong().color(accent)
                                } else {
                                    RichText::new(&track.title).small()
                                };
                                ui.add(egui::Label::new(text).truncate());
                            });

                            ui.allocate_ui(egui::vec2(col_artist, row_height), |ui| {
                                ui.add(
                                    egui::Label::new(RichText::new(&track.artist).small())
                                        .truncate(),
                                );
                            });

                            ui.allocate_ui(egui::vec2(col_album, row_height), |ui| {
                                ui.add(
                                    egui::Label::new(RichText::new(&track.album).small())
                                        .truncate(),
                                );
                            });

                            ui.allocate_ui(egui::vec2(col_time, row_height), |ui| {
                                ui.label(
                                    RichText::new(format_duration_ms(track.duration_ms))
                                        .small()
                                        .monospace(),
                                );
                            });

                            ui.allocate_ui(egui::vec2(col_codec, row_height), |ui| {
                                let codec = track.codec.as_deref().unwrap_or("—");
                                ui.add(
                                    egui::Label::new(RichText::new(codec).small().monospace())
                                        .truncate(),
                                );
                            });
                        });
                    });
            }
        });
}

fn sort_header(
    ui: &mut egui::Ui,
    label: &str,
    column: ClassicSortColumn,
    width: f32,
    state: &mut ClassicSortState,
    accent: Color32,
) {
    ui.allocate_ui(egui::vec2(width, 18.0), |ui| {
        let is_active = state.column == column;
        let text = if is_active {
            let arrow = if state.ascending { "▲" } else { "▼" };
            RichText::new(format!("{label} {arrow}"))
                .small()
                .strong()
                .color(accent)
        } else {
            RichText::new(label).small().strong()
        };
        if ui.selectable_label(is_active, text).clicked() {
            if is_active {
                state.ascending = !state.ascending;
            } else {
                state.column = column;
                state.ascending = true;
            }
        }
    });
}

fn sort_track_indices(tracks: &[Track], indices: &mut [usize], state: ClassicSortState) {
    match state.column {
        ClassicSortColumn::Index => {
            if !state.ascending {
                indices.reverse();
            }
        }
        ClassicSortColumn::Title => {
            indices.sort_by(|&a, &b| {
                let ord = tracks[a]
                    .title
                    .to_ascii_lowercase()
                    .cmp(&tracks[b].title.to_ascii_lowercase());
                if state.ascending {
                    ord
                } else {
                    ord.reverse()
                }
            });
        }
        ClassicSortColumn::Artist => {
            indices.sort_by(|&a, &b| {
                let ord = tracks[a]
                    .artist
                    .to_ascii_lowercase()
                    .cmp(&tracks[b].artist.to_ascii_lowercase());
                if state.ascending {
                    ord
                } else {
                    ord.reverse()
                }
            });
        }
        ClassicSortColumn::Album => {
            indices.sort_by(|&a, &b| {
                let ord = tracks[a]
                    .album
                    .to_ascii_lowercase()
                    .cmp(&tracks[b].album.to_ascii_lowercase());
                if state.ascending {
                    ord
                } else {
                    ord.reverse()
                }
            });
        }
        ClassicSortColumn::Duration => {
            indices.sort_by(|&a, &b| {
                let ord = tracks[a].duration_ms.cmp(&tracks[b].duration_ms);
                if state.ascending {
                    ord
                } else {
                    ord.reverse()
                }
            });
        }
        ClassicSortColumn::Codec => {
            indices.sort_by(|&a, &b| {
                let ord = tracks[a]
                    .codec
                    .as_deref()
                    .unwrap_or("")
                    .cmp(tracks[b].codec.as_deref().unwrap_or(""));
                if state.ascending {
                    ord
                } else {
                    ord.reverse()
                }
            });
        }
    }
}

/// Shared O(visible rows) virtualized track list used by `Library` and `Discovery` layouts.
fn render_virtualized_track_list(
    ui: &mut egui::Ui,
    vm: &AppViewModel,
    filtered_indices: &[usize],
    scroll_id: &str,
    actions: &mut Vec<UiAction>,
) {
    let dark_mode = ui.visuals().dark_mode;
    let accent = layout_accent_for_theme(vm.layout, dark_mode);
    let can_play = vm.active_provider_can_play_in_app();
    let backend = vm.active_backend();
    let row_height = row_height_for_density(vm.density, vm.font_scale);

    if filtered_indices.is_empty() {
        ui.add_space(12.0);
        ui.label(RichText::new("No tracks to display.").color(ui.visuals().weak_text_color()));
        return;
    }

    egui::ScrollArea::vertical().id_salt(scroll_id).show_rows(
        ui,
        row_height,
        filtered_indices.len(),
        |ui, row_range| {
            for row_idx in row_range {
                let track_idx = filtered_indices[row_idx];
                let track = &vm.tracks[track_idx];
                let is_current = vm
                    .current_track
                    .as_ref()
                    .is_some_and(|cur| cur.id == track.id);

                let row_bg = if is_current {
                    ui.visuals().selection.bg_fill
                } else if row_idx % 2 == 1 {
                    ui.visuals().faint_bg_color
                } else {
                    Color32::TRANSPARENT
                };

                Frame::new()
                    .fill(row_bg)
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(8, 2))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("{:>4}", row_idx + 1))
                                    .small()
                                    .monospace()
                                    .color(ui.visuals().weak_text_color()),
                            );

                            render_honest_track_action(ui, track, can_play, backend, actions);

                            let title_text = if is_current {
                                RichText::new(&track.title).strong().color(accent)
                            } else {
                                RichText::new(&track.title).strong()
                            };
                            ui.add(egui::Label::new(title_text).truncate());

                            ui.label(
                                RichText::new("—")
                                    .small()
                                    .color(ui.visuals().weak_text_color()),
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&track.artist)
                                        .color(ui.visuals().weak_text_color()),
                                )
                                .truncate(),
                            );

                            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(
                                    RichText::new(format_duration_ms(track.duration_ms))
                                        .small()
                                        .monospace(),
                                );
                                if !track.album.is_empty() {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&track.album)
                                                .small()
                                                .color(ui.visuals().weak_text_color()),
                                        )
                                        .truncate(),
                                    );
                                }
                            });
                        });
                    });
            }
        },
    );
}

/// Renders an honest per-track action control that NEVER shows a fake play
/// button when the active provider's backend is `Unavailable` or `ExternalLink`.
fn render_honest_track_action(
    ui: &mut egui::Ui,
    track: &Track,
    can_play: bool,
    backend: PlaybackBackend,
    actions: &mut Vec<UiAction>,
) {
    if can_play {
        let label = match backend {
            PlaybackBackend::Preview => "Preview",
            PlaybackBackend::RemoteControl => "Cast",
            _ => "Play",
        };
        if ui.small_button(label).clicked() {
            actions.push(UiAction::PlayTrack(track.id.clone()));
        }
    } else if backend == PlaybackBackend::ExternalLink {
        if let Some(url) = &track.external_url {
            if ui.small_button("Open in Browser").clicked() {
                actions.push(UiAction::OpenExternalUrl(url.clone()));
            }
        } else {
            ui.label(
                RichText::new("External Only")
                    .small()
                    .color(ui.visuals().warn_fg_color),
            );
        }
    } else {
        ui.label(
            RichText::new("Blocked")
                .small()
                .color(ui.visuals().error_fg_color),
        );
    }
}

fn render_search_input(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    vm: &mut AppViewModel,
    desired_width: f32,
    actions: &mut Vec<UiAction>,
) {
    let response = ui.add(
        egui::TextEdit::singleline(&mut vm.search_query)
            .hint_text("Search title, artist, album, genre… (Ctrl+F)")
            .desired_width(desired_width),
    );

    let should_focus = ctx.data_mut(|d| {
        let pending = d
            .get_temp::<bool>(Id::new(FOCUS_SEARCH_KEY))
            .unwrap_or(false);
        if pending {
            d.insert_temp(Id::new(FOCUS_SEARCH_KEY), false);
        }
        pending
    });
    if should_focus {
        response.request_focus();
    }

    if response.changed() {
        actions.push(UiAction::SearchChanged(vm.search_query.clone()));
    }

    if !vm.search_query.is_empty() && ui.small_button("Clear").clicked() {
        vm.search_query.clear();
        actions.push(UiAction::SearchChanged(String::new()));
    }
}

/// Collects up to `limit` quick-pick cards from playlists (preferred when on
/// Playlists or non-empty) and distinct albums in `vm.tracks`.
fn collect_quick_picks(vm: &AppViewModel, limit: usize) -> Vec<(String, String, String)> {
    let mut items = Vec::with_capacity(limit);

    for playlist in &vm.playlists {
        if items.len() >= limit {
            return items;
        }
        let subtitle = format!("{} tracks", playlist.track_count);
        let filter = playlist
            .tracks
            .first()
            .map(|t| t.album.clone())
            .filter(|a| !a.is_empty())
            .unwrap_or_else(|| playlist.name.clone());
        items.push((playlist.name.clone(), subtitle, filter));
    }

    if vm.active_section != NavSection::Playlists {
        let mut seen_albums: HashSet<&str> = HashSet::new();
        for track in &vm.tracks {
            if items.len() >= limit {
                break;
            }
            if !track.album.is_empty() && seen_albums.insert(track.album.as_str()) {
                items.push((
                    track.album.clone(),
                    track.artist.clone(),
                    track.album.clone(),
                ));
            }
        }
    }

    items
}

fn row_height_for_density(density: UiDensity, font_scale: f32) -> f32 {
    let scale = font_scale.clamp(0.75, 2.0);
    match density {
        UiDensity::Comfortable => (28.0 * scale).max(22.0),
        UiDensity::Compact => (21.0 * scale).max(17.0),
    }
}

fn player_state_label(state: &PlayerState) -> String {
    match state {
        PlayerState::Idle => "Idle".to_string(),
        PlayerState::Loading => "Loading".to_string(),
        PlayerState::Playing => "Playing".to_string(),
        PlayerState::Paused => "Paused".to_string(),
        PlayerState::Buffering => "Buffering".to_string(),
        PlayerState::Ended => "Ended".to_string(),
        PlayerState::Error(msg) => format!("Error: {msg}"),
    }
}
