//! Dedicated configuration and transparency panels:
//! - **Accounts**: per-provider status, honest backend/policy summary, privacy notes,
//!   Disconnect, and Clear Cache actions.
//! - **Settings**: Appearance (Layout, Theme, Density, Font Scale), Audio (ReplayGain
//!   and 10-Band EQ disabled with policy notice when `!dsp_allowed`), and GPU Preference.
//! - **Diagnostics**: selected wgpu adapter, all available adapters, texture cache usage,
//!   and render-on-demand repaint state.

use egui::{Color32, CornerRadius, Frame, Margin, RichText, Stroke};
use nmp_core::{
    AccountStatus, CapabilitySet, LayoutMode, PolicyGate, ProviderId, ThemePreference, UiDensity,
};
use nmp_gpu::GpuPreference;

use crate::theme::{backend_badge_colors, layout_accent_for_theme};
use crate::viewmodel::{
    default_backend_for_provider, layout_mode_label, playback_backend_badge, policy_status_label,
    AppViewModel, ProviderAccountView, UiAction,
};

/// Center frequencies (Hz) for the 10-band equalizer matching `nmp-audio::TenBandEq`.
pub const EQ_BAND_LABELS: [&str; 10] = [
    "31 Hz", "62 Hz", "125 Hz", "250 Hz", "500 Hz", "1 kHz", "2 kHz", "4 kHz", "8 kHz", "16 kHz",
];

/// Renders the Accounts & Provider Policy panel.
pub fn render_accounts_panel(
    ui: &mut egui::Ui,
    vm: &mut AppViewModel,
    actions: &mut Vec<UiAction>,
) {
    let dark_mode = ui.visuals().dark_mode;
    let accent = layout_accent_for_theme(vm.layout, dark_mode);

    egui::ScrollArea::vertical()
        .id_salt("nmp_accounts_scroll")
        .show(ui, |ui| {
            ui.heading(RichText::new("Accounts & Provider Compliance").color(accent));
            ui.add_space(4.0);
            ui.label(
                "Each music provider is strictly partitioned by account credentials, storage tables, \
                 and compliance policy. Disconnecting an account purges its tokens and cached metadata.",
            );
            ui.add_space(10.0);

            let entries: Vec<ProviderAccountView> = if !vm.accounts.is_empty() {
                vm.accounts.clone()
            } else {
                ProviderId::all()
                    .iter()
                    .copied()
                    .map(|provider| {
                        let policy = PolicyGate::default_for(provider);
                        let backend = default_backend_for_provider(provider);
                        let status = if policy.is_blocked() {
                            AccountStatus::Blocked {
                                reason: policy.notes.clone(),
                                adr_ref: policy.adr_ref.clone(),
                            }
                        } else if provider == ProviderId::Local || provider == ProviderId::Radio {
                            AccountStatus::Connected {
                                display_name: "Built-in".to_string(),
                            }
                        } else {
                            AccountStatus::Disconnected
                        };
                        let capabilities = CapabilitySet {
                            search: !policy.is_blocked(),
                            library: provider == ProviderId::Local,
                            playlists: provider == ProviderId::Local,
                            seek: backend == nmp_core::PlaybackBackend::NativeAuthorized
                                && provider != ProviderId::Radio,
                            dsp_allowed: policy.allows_dsp_pipeline,
                            playback_backend: backend,
                            ..CapabilitySet::default()
                        };
                        ProviderAccountView {
                            provider,
                            status,
                            capabilities,
                            policy,
                        }
                    })
                    .collect()
            };

            for account in &entries {
                render_account_card(ui, vm, account, dark_mode, accent, actions);
                ui.add_space(8.0);
            }

            ui.add_space(6.0);
            Frame::new()
                .fill(ui.visuals().faint_bg_color)
                .stroke(Stroke::new(1.0_f32, ui.visuals().widgets.noninteractive.bg_stroke.color))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.label(RichText::new("Subscription & Privacy Notes").strong());
                    ui.add_space(4.0);
                    ui.label(
                        "• Zero telemetry or analytics: ZeroLog Native Music Player never tracks listening history remotely.",
                    );
                    ui.label(
                        "• Provider isolation: OAuth tokens are stored per provider/account in the OS keyring and purged immediately on Disconnect.",
                    );
                    ui.label(
                        "• Subscription boundaries: Commercial streaming services require an official user subscription and provider-approved playback backend; DRM or ToS restrictions are never bypassed.",
                    );
                    ui.label(
                        "• External handoff: External-only providers open verified https:// links directly in your system browser.",
                    );
                });
        });
}

fn render_account_card(
    ui: &mut egui::Ui,
    vm: &mut AppViewModel,
    account: &ProviderAccountView,
    dark_mode: bool,
    accent: Color32,
    actions: &mut Vec<UiAction>,
) {
    let is_active = vm.active_provider == account.provider;
    let border_color = if is_active {
        accent
    } else {
        ui.visuals().widgets.noninteractive.bg_stroke.color
    };

    Frame::new()
        .fill(ui.visuals().window_fill)
        .stroke(Stroke::new(
            if is_active { 1.5_f32 } else { 1.0_f32 },
            border_color,
        ))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(account.provider.display_name()).strong());

                let (badge_bg, badge_fg) =
                    backend_badge_colors(account.capabilities.playback_backend, dark_mode);
                render_pill(
                    ui,
                    playback_backend_badge(account.capabilities.playback_backend),
                    badge_bg,
                    badge_fg,
                );

                let (status_text, status_color) =
                    account_status_summary(&account.status, dark_mode);
                ui.label(RichText::new(status_text).color(status_color).small());

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Clear Cache").clicked() {
                        actions.push(UiAction::ClearProviderCache(account.provider));
                    }

                    let can_disconnect = matches!(
                        account.status,
                        AccountStatus::Connected { .. }
                            | AccountStatus::NeedsRefresh { .. }
                            | AccountStatus::Restricted { .. }
                    ) && account.provider != ProviderId::Local;

                    if ui
                        .add_enabled(can_disconnect, egui::Button::new("Disconnect"))
                        .clicked()
                    {
                        actions.push(UiAction::DisconnectAccount(account.provider));
                    }

                    if is_active {
                        ui.label(RichText::new("Active").strong().color(accent));
                    } else if ui.button("Select").clicked() {
                        vm.active_provider = account.provider;
                        actions.push(UiAction::SwitchProvider(account.provider));
                    }
                });
            });

            ui.add_space(4.0);
            ui.label(
                RichText::new(format!(
                    "Policy: {}  |  ADR: {}",
                    policy_status_label(account.policy.status),
                    account.policy.adr_ref
                ))
                .small()
                .monospace(),
            );
            ui.label(RichText::new(&account.policy.notes).small());

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                policy_flag(ui, "DSP/EQ", account.dsp_allowed());
                policy_flag(ui, "Audio Cache", account.policy.allows_audio_cache);
                policy_flag(ui, "Multi-Queue", account.policy.allows_multi_service_queue);
                policy_flag(
                    ui,
                    "Multi-Search",
                    account.policy.allows_multi_service_search,
                );
                if account.policy.requires_attribution {
                    ui.label(RichText::new("Attribution required").small().italics());
                }
                if account.policy.requires_written_approval {
                    ui.label(
                        RichText::new("Partner approval required")
                            .small()
                            .color(ui.visuals().warn_fg_color),
                    );
                }
            });

            if let AccountStatus::Blocked { reason, adr_ref } = &account.status {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!("Blocked ({adr_ref}): {reason}"))
                        .small()
                        .color(ui.visuals().error_fg_color),
                );
            } else if let AccountStatus::NeedsRefresh { reason } = &account.status {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!("Needs Refresh: {reason}"))
                        .small()
                        .color(ui.visuals().warn_fg_color),
                );
            } else if let AccountStatus::Restricted { reason } = &account.status {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!("Restricted: {reason}"))
                        .small()
                        .color(ui.visuals().warn_fg_color),
                );
            }
        });
}

fn policy_flag(ui: &mut egui::Ui, label: &str, allowed: bool) {
    let text = if allowed {
        format!("{label}: Yes")
    } else {
        format!("{label}: No")
    };
    let color = if allowed {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    ui.label(RichText::new(text).small().color(color));
}

fn account_status_summary(status: &AccountStatus, dark_mode: bool) -> (String, Color32) {
    match status {
        AccountStatus::Disconnected => (
            "Disconnected".to_string(),
            if dark_mode {
                Color32::from_rgb(168, 174, 186)
            } else {
                Color32::from_rgb(92, 98, 110)
            },
        ),
        AccountStatus::Connected { display_name } => (
            format!("Connected ({display_name})"),
            if dark_mode {
                Color32::from_rgb(112, 232, 158)
            } else {
                Color32::from_rgb(16, 112, 52)
            },
        ),
        AccountStatus::NeedsRefresh { .. } => (
            "Needs Refresh".to_string(),
            if dark_mode {
                Color32::from_rgb(255, 200, 92)
            } else {
                Color32::from_rgb(156, 86, 0)
            },
        ),
        AccountStatus::Restricted { .. } => (
            "Restricted".to_string(),
            if dark_mode {
                Color32::from_rgb(255, 180, 96)
            } else {
                Color32::from_rgb(156, 78, 0)
            },
        ),
        AccountStatus::Blocked { .. } => (
            "Blocked".to_string(),
            if dark_mode {
                Color32::from_rgb(255, 128, 128)
            } else {
                Color32::from_rgb(172, 24, 24)
            },
        ),
    }
}

/// Renders the Settings panel (Appearance, Audio / 10-Band EQ, Graphics / GPU Preference).
pub fn render_settings_panel(
    ui: &mut egui::Ui,
    vm: &mut AppViewModel,
    actions: &mut Vec<UiAction>,
) {
    let dark_mode = ui.visuals().dark_mode;
    let accent = layout_accent_for_theme(vm.layout, dark_mode);

    egui::ScrollArea::vertical()
        .id_salt("nmp_settings_scroll")
        .show(ui, |ui| {
            ui.heading(RichText::new("Settings").color(accent));
            ui.add_space(8.0);

            // 1. Appearance
            section_card(ui, "Appearance", |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Layout:");
                    for mode in [LayoutMode::Library, LayoutMode::Discovery, LayoutMode::Classic] {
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
                });
                ui.label(
                    RichText::new(
                        "Shortcuts: Alt+1 Library, Alt+2 Discovery, Alt+3 Classic. \
                         Switching layouts preserves playback, queue, and search.",
                    )
                    .small()
                    .color(ui.visuals().weak_text_color()),
                );

                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label("Theme:");
                    for (pref, label) in [
                        (ThemePreference::System, "System"),
                        (ThemePreference::Dark, "Dark"),
                        (ThemePreference::Light, "Light"),
                    ] {
                        let selected = vm.theme == pref;
                        if ui.selectable_label(selected, label).clicked() && !selected {
                            vm.theme = pref;
                            actions.push(UiAction::SetTheme(pref));
                        }
                    }
                });

                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label("Density:");
                    for (density, label) in [
                        (UiDensity::Comfortable, "Comfortable"),
                        (UiDensity::Compact, "Compact"),
                    ] {
                        let selected = vm.density == density;
                        if ui.selectable_label(selected, label).clicked() && !selected {
                            vm.density = density;
                            actions.push(UiAction::SetDensity(density));
                        }
                    }
                });

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("Font Scale:");
                    let mut scale = vm.font_scale.clamp(0.75, 2.0);
                    let resp = ui.add(
                        egui::Slider::new(&mut scale, 0.8..=1.6)
                            .step_by(0.05)
                            .suffix("x"),
                    );
                    if resp.changed() {
                        vm.font_scale = scale;
                        actions.push(UiAction::SetFontScale(scale));
                    }
                    if ui.button("Reset (1.0x)").clicked() && (vm.font_scale - 1.0).abs() > 0.001 {
                        vm.font_scale = 1.0;
                        actions.push(UiAction::SetFontScale(1.0));
                    }
                });
            });

            ui.add_space(10.0);

            // 2. Audio & 10-Band EQ (policy gated)
            section_card(ui, "Audio & 10-Band Equalizer", |ui| {
                let dsp_allowed = vm.is_dsp_allowed();
                let policy = vm.active_policy();

                if !dsp_allowed {
                    Frame::new()
                        .fill(if dark_mode {
                            Color32::from_rgb(58, 38, 16)
                        } else {
                            Color32::from_rgb(254, 240, 214)
                        })
                        .stroke(Stroke::new(1.0_f32, ui.visuals().warn_fg_color))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "DSP / Equalizer disabled by provider policy for {} ({})",
                                    vm.active_provider.display_name(),
                                    policy.adr_ref
                                ))
                                .strong()
                                .color(ui.visuals().warn_fg_color),
                            );
                            ui.label(RichText::new(&policy.notes).small());
                        });
                    ui.add_space(6.0);
                }

                ui.add_enabled_ui(dsp_allowed, |ui| {
                    ui.horizontal(|ui| {
                        let mut eq_on = vm.eq_enabled;
                        if ui.checkbox(&mut eq_on, "Enable 10-Band Equalizer").changed() {
                            vm.eq_enabled = eq_on;
                            actions.push(UiAction::SetEqEnabled(eq_on));
                        }

                        ui.checkbox(&mut vm.replay_gain_enabled, "ReplayGain");

                        if ui.button("Reset Flat (0 dB)").clicked() {
                            for (band, gain) in vm.eq_gains_db.iter_mut().enumerate() {
                                if gain.abs() > 0.001 {
                                    *gain = 0.0;
                                    actions.push(UiAction::SetEqBand { band, gain_db: 0.0 });
                                }
                            }
                        }
                    });

                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        for (band, label) in EQ_BAND_LABELS.iter().enumerate() {
                            ui.vertical(|ui| {
                                ui.set_min_width(52.0);
                                let mut gain_db = vm.eq_gains_db[band].clamp(-12.0, 12.0);
                                let slider = egui::Slider::new(&mut gain_db, -12.0..=12.0)
                                    .vertical()
                                    .step_by(0.5)
                                    .show_value(false);
                                if ui.add_enabled(vm.eq_enabled, slider).changed() {
                                    vm.eq_gains_db[band] = gain_db;
                                    actions.push(UiAction::SetEqBand { band, gain_db });
                                }
                                ui.label(RichText::new(format!("{gain_db:+.1}")).small().monospace());
                                ui.label(RichText::new(*label).small());
                            });
                        }
                    });
                });
            });

            ui.add_space(10.0);

            // 3. Graphics / GPU Preference
            section_card(ui, "Graphics & GPU Preference", |ui| {
                ui.label(
                    "By default, ZeroLog Native Music Player prefers your integrated GPU (iGPU) \
                     on a native backend (DX12 / Vulkan / Metal) to avoid waking discrete GPUs on laptops.",
                );
                ui.add_space(6.0);

                for pref in GpuPreference::all() {
                    let selected = vm.gpu_diagnostics.preference == *pref;
                    if ui.radio(selected, pref.display_name()).clicked() && !selected {
                        vm.gpu_diagnostics.preference = *pref;
                        actions.push(UiAction::SetGpuPreference(*pref));
                    }
                }
            });
        });
}

/// Renders the GPU, texture cache, and render-on-demand Diagnostics panel.
pub fn render_diagnostics_panel(ui: &mut egui::Ui, vm: &AppViewModel) {
    let dark_mode = ui.visuals().dark_mode;
    let accent = layout_accent_for_theme(vm.layout, dark_mode);
    let diag = &vm.gpu_diagnostics;

    egui::ScrollArea::vertical()
        .id_salt("nmp_diagnostics_scroll")
        .show(ui, |ui| {
            ui.heading(RichText::new("GPU & Rendering Diagnostics").color(accent));
            ui.add_space(8.0);

            section_card(ui, "Selected wgpu Adapter", |ui| {
                egui::Grid::new("nmp_diag_selected_adapter")
                    .num_columns(2)
                    .spacing([16.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new("GPU Preference:").strong());
                        ui.label(diag.preference.display_name());
                        ui.end_row();

                        if let Some(adapter) = &diag.selected_adapter {
                            ui.label(RichText::new("Adapter Name:").strong());
                            ui.label(&adapter.name);
                            ui.end_row();

                            ui.label(RichText::new("Device Kind:").strong());
                            ui.label(adapter.device_kind.display_name());
                            ui.end_row();

                            ui.label(RichText::new("Graphics Backend:").strong());
                            ui.label(adapter.backend.display_name());
                            ui.end_row();

                            ui.label(RichText::new("Vendor / Device ID:").strong());
                            ui.label(
                                RichText::new(format!(
                                    "0x{:04X} / 0x{:04X}",
                                    adapter.vendor_id, adapter.device_id
                                ))
                                .monospace(),
                            );
                            ui.end_row();

                            ui.label(RichText::new("Driver:").strong());
                            let driver_desc =
                                if adapter.driver.is_empty() && adapter.driver_info.is_empty() {
                                    "Not reported".to_string()
                                } else if adapter.driver_info.is_empty() {
                                    adapter.driver.clone()
                                } else {
                                    format!("{} ({})", adapter.driver, adapter.driver_info)
                                };
                            ui.label(driver_desc);
                            ui.end_row();
                        } else {
                            ui.label(RichText::new("Adapter:").strong());
                            ui.label("None detected (headless or software fallback)");
                            ui.end_row();
                        }
                    });
            });

            ui.add_space(10.0);

            section_card(ui, "Render-on-Demand & Texture Cache", |ui| {
                egui::Grid::new("nmp_diag_runtime_metrics")
                    .num_columns(2)
                    .spacing([16.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new("Render-on-Demand:").strong());
                        let rod_text = if diag.render_on_demand_active {
                            "Active (0 FPS idle / sparse playback ticks)"
                        } else {
                            "Inactive (continuous repaint)"
                        };
                        ui.label(rod_text);
                        ui.end_row();

                        ui.label(RichText::new("Total Repaints:").strong());
                        ui.label(RichText::new(diag.total_repaints.to_string()).monospace());
                        ui.end_row();

                        ui.label(RichText::new("Texture Cache Entries:").strong());
                        ui.label(RichText::new(diag.texture_cache_entries.to_string()).monospace());
                        ui.end_row();

                        ui.label(RichText::new("Texture Cache Bytes:").strong());
                        let used = format_bytes(diag.texture_cache_bytes);
                        let cap = if diag.texture_cache_max_bytes > 0 {
                            format_bytes(diag.texture_cache_max_bytes)
                        } else {
                            "unbounded".to_string()
                        };
                        ui.label(RichText::new(format!("{used} / {cap}")).monospace());
                        ui.end_row();
                    });

                if diag.texture_cache_max_bytes > 0 {
                    ui.add_space(6.0);
                    let fraction = (diag.texture_cache_bytes as f32
                        / diag.texture_cache_max_bytes as f32)
                        .clamp(0.0, 1.0);
                    ui.add(
                        egui::ProgressBar::new(fraction)
                            .text(format!("Artwork Cache: {:.1}%", fraction * 100.0)),
                    );
                }
            });

            ui.add_space(10.0);

            section_card(
                ui,
                &format!("Available Adapters ({})", diag.available_adapters.len()),
                |ui| {
                    if diag.available_adapters.is_empty() {
                        ui.label("No wgpu adapters enumerated.");
                    } else {
                        egui::Grid::new("nmp_diag_available_adapters")
                            .num_columns(5)
                            .striped(true)
                            .spacing([12.0, 4.0])
                            .show(ui, |ui| {
                                ui.label(RichText::new("Active").strong());
                                ui.label(RichText::new("Name").strong());
                                ui.label(RichText::new("Kind").strong());
                                ui.label(RichText::new("Backend").strong());
                                ui.label(RichText::new("Driver").strong());
                                ui.end_row();

                                for adapter in &diag.available_adapters {
                                    let is_selected =
                                        diag.selected_adapter.as_ref() == Some(adapter);
                                    if is_selected {
                                        ui.label(RichText::new("Selected").strong().color(accent));
                                    } else {
                                        ui.label("—");
                                    }
                                    ui.label(&adapter.name);
                                    ui.label(adapter.device_kind.display_name());
                                    ui.label(adapter.backend.display_name());
                                    ui.label(if adapter.driver.is_empty() {
                                        "—"
                                    } else {
                                        adapter.driver.as_str()
                                    });
                                    ui.end_row();
                                }
                            });
                    }
                },
            );
        });
}

/// Renders a styled pill badge (shared with `layouts.rs`).
pub(crate) fn render_pill(ui: &mut egui::Ui, label: &str, bg: Color32, fg: Color32) {
    Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(label).color(fg).small().strong());
        });
}

fn section_card(ui: &mut egui::Ui, title: &str, add_contents: impl FnOnce(&mut egui::Ui)) {
    Frame::new()
        .fill(ui.visuals().window_fill)
        .stroke(Stroke::new(
            1.0_f32,
            ui.visuals().widgets.noninteractive.bg_stroke.color,
        ))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.label(RichText::new(title).strong());
            ui.separator();
            ui.add_space(4.0);
            add_contents(ui);
        });
}

fn format_bytes(bytes: usize) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    if bytes as f64 >= MIB {
        format!("{:.2} MiB ({bytes} B)", bytes as f64 / MIB)
    } else if bytes as f64 >= KIB {
        format!("{:.1} KiB ({bytes} B)", bytes as f64 / KIB)
    } else {
        format!("{bytes} B")
    }
}
