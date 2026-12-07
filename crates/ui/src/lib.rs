//! Unified `egui` desktop user interface crate (`nmp-ui`) for ZeroLog Native
//! Music Player.
//!
//! All three UI layouts ([`nmp_core::LayoutMode::Library`],
//! [`nmp_core::LayoutMode::Discovery`], and [`nmp_core::LayoutMode::Classic`])
//! render from a single [`AppViewModel`] and emit a single [`UiAction`] event
//! stream. Switching layouts never resets playback state, queue, or search.

pub mod layouts;
pub mod panels;
pub mod theme;
pub mod viewmodel;

pub use layouts::render_app;
pub use panels::{
    render_accounts_panel, render_diagnostics_panel, render_settings_panel, EQ_BAND_LABELS,
};
pub use theme::{
    apply_theme, backend_badge_colors, layout_accent, layout_accent_for_theme, ACCENT_CLASSIC,
    ACCENT_DISCOVERY, ACCENT_LIBRARY,
};
pub use viewmodel::{
    format_duration_ms, layout_mode_label, next_repeat_mode, playback_backend_badge,
    policy_status_label, AppViewModel, NavSection, ProviderAccountView, UiAction,
};

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use nmp_core::{
        AccountId, AccountStatus, ArtworkRef, CapabilitySet, LayoutMode, PlaybackBackend,
        PlayerState, Playlist, PolicyGate, ProviderId, RepeatMode, ThemePreference, Track,
        TrackRef, UiDensity,
    };
    use nmp_gpu::{AdapterInfoSummary, DeviceKind, GpuDiagnostics, GpuPreference, GraphicsBackend};

    use super::*;

    fn make_track(idx: usize, provider: ProviderId) -> Track {
        Track {
            id: TrackRef::new(provider, AccountId::local_default(), format!("track-{idx}")),
            title: format!("Track Title {idx}"),
            artist: format!("Artist {}", idx % 200),
            album: format!("Album {}", idx % 500),
            album_artist: None,
            track_number: Some((idx % 20 + 1) as u32),
            disc_number: Some(1),
            duration_ms: 180_000 + (idx as u64 % 120) * 1_000,
            year: Some(2024),
            genre: Some(if idx % 3 == 0 {
                "Electronic".to_string()
            } else {
                "Classical".to_string()
            }),
            artwork: ArtworkRef::None,
            codec: Some("FLAC".to_string()),
            sample_rate_hz: Some(44_100),
            bitrate_kbps: Some(950),
            external_url: if provider == ProviderId::Bandcamp {
                Some(format!("https://example.bandcamp.com/track/track-{idx}"))
            } else {
                None
            },
            attribution: None,
            replay_gain_db: Some(-4),
        }
    }

    fn make_account(
        provider: ProviderId,
        backend: PlaybackBackend,
        status: AccountStatus,
        dsp_allowed: bool,
    ) -> ProviderAccountView {
        ProviderAccountView {
            provider,
            status,
            capabilities: CapabilitySet {
                search: true,
                library: true,
                playlists: true,
                seek: backend == PlaybackBackend::NativeAuthorized,
                dsp_allowed,
                playback_backend: backend,
                ..CapabilitySet::default()
            },
            policy: PolicyGate::default_for(provider),
        }
    }

    #[test]
    fn layout_switching_preserves_playback_queue_and_search_state() {
        let track0 = make_track(0, ProviderId::Local);
        let track1 = make_track(1, ProviderId::Local);
        let track2 = make_track(2, ProviderId::Local);

        let mut vm = AppViewModel {
            layout: LayoutMode::Library,
            tracks: vec![track0.clone(), track1.clone(), track2.clone()],
            queue: vec![track1.clone(), track2.clone()],
            current_track: Some(track0.clone()),
            player_state: PlayerState::Playing,
            position_ms: 74_250,
            duration_ms: track0.duration_ms,
            search_query: "Artist 1".to_string(),
            repeat: RepeatMode::All,
            shuffle: true,
            ..AppViewModel::default()
        };

        let ctx = egui::Context::default();

        for target_layout in [
            LayoutMode::Discovery,
            LayoutMode::Classic,
            LayoutMode::Library,
            LayoutMode::Classic,
        ] {
            vm.switch_layout(target_layout);
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                let _ = render_app(ctx, &mut vm);
            });

            assert_eq!(vm.layout, target_layout);
            assert_eq!(vm.current_track, Some(track0.clone()));
            assert_eq!(vm.position_ms, 74_250);
            assert_eq!(vm.queue, vec![track1.clone(), track2.clone()]);
            assert_eq!(vm.search_query, "Artist 1");
            assert_eq!(vm.player_state, PlayerState::Playing);
        }
    }

    #[test]
    fn keyboard_shortcuts_switch_layouts_without_mutating_playback_state() {
        let track = make_track(7, ProviderId::Local);
        let queued = make_track(8, ProviderId::Local);

        let mut vm = AppViewModel {
            layout: LayoutMode::Library,
            tracks: vec![track.clone(), queued.clone()],
            queue: vec![queued.clone()],
            current_track: Some(track.clone()),
            player_state: PlayerState::Playing,
            position_ms: 42_000,
            duration_ms: track.duration_ms,
            search_query: "Electronic".to_string(),
            ..AppViewModel::default()
        };

        let ctx = egui::Context::default();

        // Alt+2 -> Discovery
        let mut raw_input = egui::RawInput::default();
        raw_input.events.push(egui::Event::Key {
            key: egui::Key::Num2,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::ALT,
        });
        let mut emitted = Vec::new();
        let _ = ctx.run(raw_input, |ctx| {
            emitted = render_app(ctx, &mut vm);
        });
        assert_eq!(vm.layout, LayoutMode::Discovery);
        assert!(emitted.contains(&UiAction::SwitchLayout(LayoutMode::Discovery)));
        assert_eq!(vm.current_track, Some(track.clone()));
        assert_eq!(vm.position_ms, 42_000);
        assert_eq!(vm.queue, vec![queued.clone()]);
        assert_eq!(vm.search_query, "Electronic");

        // Alt+3 -> Classic
        let mut raw_input = egui::RawInput::default();
        raw_input.events.push(egui::Event::Key {
            key: egui::Key::Num3,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::ALT,
        });
        let _ = ctx.run(raw_input, |ctx| {
            emitted = render_app(ctx, &mut vm);
        });
        assert_eq!(vm.layout, LayoutMode::Classic);
        assert!(emitted.contains(&UiAction::SwitchLayout(LayoutMode::Classic)));
        assert_eq!(vm.current_track, Some(track.clone()));
        assert_eq!(vm.position_ms, 42_000);
        assert_eq!(vm.queue, vec![queued.clone()]);
        assert_eq!(vm.search_query, "Electronic");

        // Alt+1 -> Library
        let mut raw_input = egui::RawInput::default();
        raw_input.events.push(egui::Event::Key {
            key: egui::Key::Num1,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::ALT,
        });
        let _ = ctx.run(raw_input, |ctx| {
            emitted = render_app(ctx, &mut vm);
        });
        assert_eq!(vm.layout, LayoutMode::Library);
        assert!(emitted.contains(&UiAction::SwitchLayout(LayoutMode::Library)));
        assert_eq!(vm.current_track, Some(track));
        assert_eq!(vm.position_ms, 42_000);
        assert_eq!(vm.queue, vec![queued]);
        assert_eq!(vm.search_query, "Electronic");
    }

    #[test]
    fn ten_thousand_track_filter_is_accurate_and_fast() {
        let mut vm = AppViewModel {
            tracks: (0..10_000)
                .map(|i| make_track(i, ProviderId::Local))
                .collect(),
            ..AppViewModel::default()
        };

        // Empty query returns all 10,000 tracks
        let all_indices = vm.filtered_track_indices();
        assert_eq!(all_indices.len(), 10_000);

        // Multi-term case-insensitive search across 10,000 tracks
        vm.search_query = "artist 42 electronic".to_string();
        let start = Instant::now();
        let filtered = vm.filtered_track_indices();
        let elapsed = start.elapsed();

        assert!(!filtered.is_empty());
        for &idx in &filtered {
            let t = &vm.tracks[idx];
            let haystack = format!(
                "{} {} {} {}",
                t.title,
                t.artist,
                t.album,
                t.genre.as_deref().unwrap_or_default()
            )
            .to_ascii_lowercase();
            assert!(haystack.contains("artist"));
            assert!(haystack.contains("42"));
            assert!(haystack.contains("electronic"));
        }
        assert!(
            elapsed.as_millis() < 250,
            "10,000-track filter took too long: {elapsed:?}"
        );

        // Specific exact track match
        vm.search_query = "Track Title 9999".to_string();
        assert_eq!(vm.filtered_track_indices(), vec![9_999]);

        // Unmatched query
        vm.search_query = "nonexistent-xyz-term".to_string();
        assert!(vm.filtered_track_indices().is_empty());
    }

    #[test]
    fn capability_gating_and_all_panels_render_cleanly() {
        let ctx = egui::Context::default();
        let adapter = AdapterInfoSummary {
            name: "Intel Iris Xe Graphics".to_string(),
            vendor_id: 0x8086,
            device_id: 0x46a6,
            device_kind: DeviceKind::IntegratedGpu,
            backend: GraphicsBackend::Vulkan,
            driver: "Mesa".to_string(),
            driver_info: "24.2".to_string(),
        };

        let mut vm = AppViewModel {
            tracks: vec![
                make_track(0, ProviderId::Bandcamp),
                make_track(1, ProviderId::YouTubeMusic),
            ],
            playlists: vec![Playlist {
                id: TrackRef::local("pl-1"),
                name: "Favorites".to_string(),
                description: Some("Test playlist".to_string()),
                owner: Some("User".to_string()),
                track_count: 2,
                tracks: vec![make_track(0, ProviderId::Local)],
                editable: true,
            }],
            accounts: vec![
                make_account(
                    ProviderId::Local,
                    PlaybackBackend::NativeAuthorized,
                    AccountStatus::Connected {
                        display_name: "Local Disk".to_string(),
                    },
                    true,
                ),
                make_account(
                    ProviderId::Bandcamp,
                    PlaybackBackend::ExternalLink,
                    AccountStatus::Disconnected,
                    false,
                ),
                make_account(
                    ProviderId::YouTubeMusic,
                    PlaybackBackend::Unavailable,
                    AccountStatus::Blocked {
                        reason: "ToS violation".to_string(),
                        adr_ref: "docs/adr/ADR-005-youtube-music-blocked.md".to_string(),
                    },
                    false,
                ),
                make_account(
                    ProviderId::Spotify,
                    PlaybackBackend::RemoteControl,
                    AccountStatus::Connected {
                        display_name: "Demo".to_string(),
                    },
                    false,
                ),
            ],
            gpu_diagnostics: GpuDiagnostics {
                selected_adapter: Some(adapter.clone()),
                available_adapters: vec![adapter],
                preference: GpuPreference::Auto,
                texture_cache_bytes: 512 * 1024,
                texture_cache_max_bytes: 32 * 1024 * 1024,
                texture_cache_entries: 4,
                render_on_demand_active: true,
                total_repaints: 12,
            },
            show_queue: true,
            status_banner: Some("Ready".to_string()),
            ..AppViewModel::default()
        };

        // Blocked provider must never claim in-app playback or DSP
        vm.active_provider = ProviderId::YouTubeMusic;
        assert!(!vm.active_provider_can_play_in_app());
        assert!(!vm.is_dsp_allowed());

        // External-only provider must never claim in-app playback or DSP
        vm.active_provider = ProviderId::Bandcamp;
        assert!(!vm.active_provider_can_play_in_app());
        assert!(!vm.is_dsp_allowed());

        // Spotify remote-control prohibits DSP
        vm.active_provider = ProviderId::Spotify;
        assert!(vm.active_provider_can_play_in_app());
        assert!(!vm.is_dsp_allowed());

        // Local native provider permits both playback and DSP
        vm.active_provider = ProviderId::Local;
        assert!(vm.active_provider_can_play_in_app());
        assert!(vm.is_dsp_allowed());

        // Render every section and theme without panicking
        for theme in [
            ThemePreference::Dark,
            ThemePreference::Light,
            ThemePreference::System,
        ] {
            vm.theme = theme;
            for density in [UiDensity::Comfortable, UiDensity::Compact] {
                vm.density = density;
                for section in NavSection::all() {
                    vm.active_section = *section;
                    let _ = ctx.run(egui::RawInput::default(), |ctx| {
                        let _ = render_app(ctx, &mut vm);
                    });
                }
            }
        }
    }

    #[test]
    fn space_and_ctrl_f_shortcuts_work_cleanly() {
        let ctx = egui::Context::default();
        let mut vm = AppViewModel {
            active_section: NavSection::Settings,
            ..AppViewModel::default()
        };

        // Space toggles play/pause when no text input is focused
        let mut raw_input = egui::RawInput::default();
        raw_input.events.push(egui::Event::Key {
            key: egui::Key::Space,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        let mut emitted = Vec::new();
        let _ = ctx.run(raw_input, |ctx| {
            emitted = render_app(ctx, &mut vm);
        });
        assert!(emitted.contains(&UiAction::TogglePlayPause));

        // Ctrl+F switches from Settings to Search and requests search focus
        let mut raw_input = egui::RawInput::default();
        raw_input.events.push(egui::Event::Key {
            key: egui::Key::F,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        });
        let _ = ctx.run(raw_input, |ctx| {
            let _ = render_app(ctx, &mut vm);
        });
        assert_eq!(vm.active_section, NavSection::Search);
    }

    #[test]
    fn format_duration_formats_minutes_and_hours() {
        assert_eq!(format_duration_ms(0), "0:00");
        assert_eq!(format_duration_ms(5_000), "0:05");
        assert_eq!(format_duration_ms(65_000), "1:05");
        assert_eq!(format_duration_ms(3_661_000), "1:01:01");
    }
}
