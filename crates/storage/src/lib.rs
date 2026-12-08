//! `nmp-storage`: SQLite storage, transactional migrations, settings, playback session
//! persistence, and policy-aware cover cache for ZeroLog Native Music Player.

pub mod cover_cache;
pub mod db;
pub mod migrations;
pub mod settings;

use nmp_core::ProviderId;

pub use cover_cache::{
    CachedCover, CoverCachePolicy, CoverCacheStats, DEFAULT_COVER_CACHE_MAX_ITEM_BYTES,
    DEFAULT_COVER_CACHE_MAX_TOTAL_BYTES, DEFAULT_COVER_CACHE_TTL_SECS,
};
pub use db::{AccountRecord, Storage};
pub use migrations::{current_schema_version, run_migrations, Migration, MIGRATIONS};
pub use settings::{AppSettings, PlaybackSession};

/// Result alias returned by `nmp-storage` operations.
pub type StorageResult<T> = Result<T, StorageError>;

/// Errors produced by the SQLite storage layer.
#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("json serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("filesystem i/o error: {0}")]
    Io(#[from] std::io::Error),

    #[error("schema migration v{version} failed: {message}")]
    MigrationFailed { version: i64, message: String },

    #[error("cover image too large ({size_bytes} bytes exceeds limit of {max_item_bytes} bytes)")]
    CoverTooLarge {
        size_bytes: usize,
        max_item_bytes: usize,
    },

    #[error("invalid storage data: {0}")]
    InvalidData(String),
}

pub(crate) fn provider_from_str(value: &str) -> StorageResult<ProviderId> {
    ProviderId::all()
        .iter()
        .copied()
        .find(|p| p.as_str() == value)
        .ok_or_else(|| StorageError::InvalidData(format!("unknown provider_id: {value}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nmp_core::{
        AccountId, AccountStatus, ArtworkRef, LayoutMode, Playlist, ProviderId, ThemePreference,
        Track, TrackRef, UiDensity,
    };

    fn make_track(
        provider: ProviderId,
        account: &AccountId,
        opaque_id: &str,
        title: &str,
        artist: &str,
        album: &str,
    ) -> Track {
        Track {
            id: TrackRef {
                provider,
                account_scope: account.clone(),
                opaque_id: opaque_id.to_string(),
            },
            title: title.to_string(),
            artist: artist.to_string(),
            album: album.to_string(),
            album_artist: None,
            track_number: Some(1),
            disc_number: Some(1),
            duration_ms: 210_000,
            year: Some(2025),
            genre: Some("Electronic".to_string()),
            artwork: ArtworkRef::None,
            codec: Some("flac".to_string()),
            sample_rate_hz: Some(44_100),
            bitrate_kbps: Some(950),
            external_url: None,
            attribution: None,
            replay_gain_db: Some(-3),
        }
    }

    #[test]
    fn migrations_are_idempotent_and_unix_permissions_are_restrictive() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let db_path = dir.path().join("nested").join("player.db");

        {
            let storage = Storage::open(&db_path).expect("open disk storage");
            assert_eq!(storage.schema_version().expect("schema version"), 2);
            assert_eq!(
                storage.run_migrations().expect("idempotent re-run"),
                0,
                "re-running migrations must be a no-op"
            );
        }

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            let mode = std::fs::metadata(&db_path)
                .expect("stat db file")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "new DB file must have 0o600 permissions");
        }

        let reopened = Storage::open(&db_path).expect("reopen existing disk storage");
        assert_eq!(reopened.schema_version().expect("schema version"), 2);
        assert_eq!(reopened.run_migrations().expect("idempotent reopen"), 0);
    }

    #[test]
    fn strict_provider_and_account_isolation() {
        let storage = Storage::open_in_memory().expect("open in-memory storage");

        let local_acc = AccountId::local_default();
        let alice = AccountId("alice".to_string());
        let bob = AccountId("bob".to_string());

        let t_local = make_track(
            ProviderId::Local,
            &local_acc,
            "shared-id",
            "Midnight Echo",
            "Artist Alpha",
            "Album One",
        );
        let t_sub_alice = make_track(
            ProviderId::Subsonic,
            &alice,
            "shared-id",
            "Midnight Echo",
            "Artist Alpha",
            "Album One",
        );
        let t_sub_bob = make_track(
            ProviderId::Subsonic,
            &bob,
            "shared-id",
            "Midnight Echo",
            "Artist Alpha",
            "Album One",
        );
        let t_spot_alice = make_track(
            ProviderId::Spotify,
            &alice,
            "shared-id",
            "Midnight Echo",
            "Artist Alpha",
            "Album One",
        );

        storage
            .upsert_tracks(&[
                t_local.clone(),
                t_sub_alice.clone(),
                t_sub_bob.clone(),
                t_spot_alice.clone(),
            ])
            .expect("upsert tracks across partitions");

        let sub_alice_results = storage
            .search_tracks(ProviderId::Subsonic, &alice, "midnight", 50)
            .expect("search subsonic alice");
        assert_eq!(sub_alice_results, vec![t_sub_alice.clone()]);

        let sub_bob_results = storage
            .list_tracks(ProviderId::Subsonic, &bob, 0, 50)
            .expect("list subsonic bob");
        assert_eq!(sub_bob_results, vec![t_sub_bob.clone()]);

        let spot_alice_results = storage
            .search_tracks(ProviderId::Spotify, &alice, "alpha", 50)
            .expect("search spotify alice");
        assert_eq!(spot_alice_results, vec![t_spot_alice.clone()]);

        // Cross-provider playlist insertion must be rejected.
        let bad_playlist = Playlist {
            id: TrackRef {
                provider: ProviderId::Subsonic,
                account_scope: alice.clone(),
                opaque_id: "pl-bad".to_string(),
            },
            name: "Mixed".to_string(),
            description: None,
            owner: Some("alice".to_string()),
            track_count: 2,
            tracks: vec![t_sub_alice.clone(), t_spot_alice.clone()],
            editable: true,
        };
        assert!(matches!(
            storage.upsert_playlist(&bad_playlist),
            Err(StorageError::InvalidData(_))
        ));

        // Same cover cache key stored under different accounts must remain isolated.
        storage
            .put_cover(
                ProviderId::Subsonic,
                &alice,
                "album-cover-1",
                "image/png",
                b"alice-cover-bytes",
            )
            .expect("put alice cover");
        storage
            .put_cover(
                ProviderId::Subsonic,
                &bob,
                "album-cover-1",
                "image/jpeg",
                b"bob-cover-bytes",
            )
            .expect("put bob cover");

        let alice_cover = storage
            .get_cover(ProviderId::Subsonic, &alice, "album-cover-1")
            .expect("get alice cover")
            .expect("alice cover exists");
        let bob_cover = storage
            .get_cover(ProviderId::Subsonic, &bob, "album-cover-1")
            .expect("get bob cover")
            .expect("bob cover exists");
        let local_cover = storage
            .get_cover(ProviderId::Local, &local_acc, "album-cover-1")
            .expect("get local cover");

        assert_eq!(alice_cover.bytes, b"alice-cover-bytes");
        assert_eq!(bob_cover.bytes, b"bob-cover-bytes");
        assert!(local_cover.is_none());
    }

    #[test]
    fn bulk_insert_and_search_10k_tracks() {
        let storage = Storage::open_in_memory().expect("open in-memory storage");
        let local_acc = AccountId::local_default();
        let other_acc = AccountId("remote-user".to_string());

        let mut tracks = Vec::with_capacity(10_000);
        for i in 0..10_000usize {
            let title = if i == 4_242 {
                "QuantumNeedle_100% Special".to_string()
            } else {
                format!("Track Title {i:05}")
            };
            let artist = format!("Artist {:03}", i % 250);
            let album = format!("Album {:03}", i % 500);
            tracks.push(make_track(
                ProviderId::Local,
                &local_acc,
                &format!("trk-{i:05}"),
                &title,
                &artist,
                &album,
            ));
        }

        // Insert decoy tracks in another provider with the same unique token.
        let mut decoys = Vec::with_capacity(50);
        for i in 0..50usize {
            decoys.push(make_track(
                ProviderId::Jellyfin,
                &other_acc,
                &format!("decoy-{i:03}"),
                "QuantumNeedle_100% Decoy",
                "Decoy Artist",
                "Decoy Album",
            ));
        }

        assert_eq!(
            storage.upsert_tracks(&tracks).expect("bulk upsert 10k"),
            10_000
        );
        assert_eq!(storage.upsert_tracks(&decoys).expect("upsert decoys"), 50);

        assert_eq!(
            storage
                .count_tracks(ProviderId::Local, &local_acc)
                .expect("count local"),
            10_000
        );
        assert_eq!(
            storage
                .count_tracks(ProviderId::Jellyfin, &other_acc)
                .expect("count jellyfin"),
            50
        );

        // Case-insensitive search including SQL LIKE special chars (% and _).
        let hits = storage
            .search_tracks(ProviderId::Local, &local_acc, "quantumneedle_100%", 20)
            .expect("search 10k tracks");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id.opaque_id, "trk-04242");
        assert_eq!(hits[0].id.provider, ProviderId::Local);

        // Pagination check.
        let page = storage
            .list_tracks(ProviderId::Local, &local_acc, 100, 25)
            .expect("list paginated tracks");
        assert_eq!(page.len(), 25);
        assert!(page.iter().all(|t| t.id.provider == ProviderId::Local));
    }

    #[test]
    fn disconnect_purge_deletes_only_target_account_data() {
        let storage = Storage::open_in_memory().expect("open in-memory storage");

        let alice = AccountId("alice".to_string());
        let bob = AccountId("bob".to_string());
        let local_acc = AccountId::local_default();

        // Accounts (non-secret metadata only).
        storage
            .upsert_account(
                ProviderId::Subsonic,
                &alice,
                "Alice Server",
                &AccountStatus::Connected {
                    display_name: "Alice Server".to_string(),
                },
            )
            .expect("upsert alice account");
        storage
            .upsert_account(
                ProviderId::Subsonic,
                &bob,
                "Bob Server",
                &AccountStatus::Connected {
                    display_name: "Bob Server".to_string(),
                },
            )
            .expect("upsert bob account");

        // Tracks & playlists for Alice, Bob, and Local.
        let alice_track = make_track(
            ProviderId::Subsonic,
            &alice,
            "a1",
            "Alice Song",
            "Alice Artist",
            "Alice Album",
        );
        let bob_track = make_track(
            ProviderId::Subsonic,
            &bob,
            "b1",
            "Bob Song",
            "Bob Artist",
            "Bob Album",
        );
        let local_track = make_track(
            ProviderId::Local,
            &local_acc,
            "l1",
            "Local Song",
            "Local Artist",
            "Local Album",
        );

        storage
            .upsert_tracks(&[alice_track.clone(), bob_track.clone(), local_track.clone()])
            .expect("upsert tracks");

        storage
            .upsert_playlist(&Playlist {
                id: TrackRef {
                    provider: ProviderId::Subsonic,
                    account_scope: alice.clone(),
                    opaque_id: "pl-alice".to_string(),
                },
                name: "Alice Favorites".to_string(),
                description: Some("Private".to_string()),
                owner: Some("alice".to_string()),
                track_count: 1,
                tracks: vec![alice_track],
                editable: true,
            })
            .expect("upsert alice playlist");

        storage
            .upsert_playlist(&Playlist {
                id: TrackRef {
                    provider: ProviderId::Subsonic,
                    account_scope: bob.clone(),
                    opaque_id: "pl-bob".to_string(),
                },
                name: "Bob Favorites".to_string(),
                description: None,
                owner: Some("bob".to_string()),
                track_count: 1,
                tracks: vec![bob_track.clone()],
                editable: false,
            })
            .expect("upsert bob playlist");

        storage
            .put_cover(
                ProviderId::Subsonic,
                &alice,
                "c1",
                "image/jpeg",
                b"alice-img",
            )
            .expect("put alice cover");
        storage
            .put_cover(ProviderId::Subsonic, &bob, "c1", "image/jpeg", b"bob-img")
            .expect("put bob cover");
        storage
            .put_cover(
                ProviderId::Local,
                &local_acc,
                "c1",
                "image/png",
                b"local-img",
            )
            .expect("put local cover");

        // Session currently belongs to Alice -> must be cleared on Alice disconnect.
        storage
            .save_session(&PlaybackSession {
                provider_id: ProviderId::Subsonic,
                account_id: alice.clone(),
                queue_track_ids: vec!["a1".to_string()],
                current_index: Some(0),
                position_ms: 12_345,
                autoplay_on_restart: false,
            })
            .expect("save alice session");

        // Disconnect Alice.
        storage
            .purge_provider_account(ProviderId::Subsonic, &alice)
            .expect("purge alice");

        // Verify Alice is completely wiped.
        assert!(storage
            .get_account(ProviderId::Subsonic, &alice)
            .expect("get alice")
            .is_none());
        assert_eq!(
            storage
                .count_tracks(ProviderId::Subsonic, &alice)
                .expect("count alice"),
            0
        );
        assert!(storage
            .list_playlists(ProviderId::Subsonic, &alice)
            .expect("list alice playlists")
            .is_empty());
        assert!(storage
            .get_cover(ProviderId::Subsonic, &alice, "c1")
            .expect("get alice cover")
            .is_none());
        assert!(storage
            .load_session()
            .expect("load session after alice purge")
            .is_none());

        // Verify Bob and Local are completely untouched.
        assert!(storage
            .get_account(ProviderId::Subsonic, &bob)
            .expect("get bob")
            .is_some());
        assert_eq!(
            storage
                .list_tracks(ProviderId::Subsonic, &bob, 0, 10)
                .expect("list bob tracks"),
            vec![bob_track]
        );
        let bob_playlists = storage
            .list_playlists(ProviderId::Subsonic, &bob)
            .expect("list bob playlists");
        assert_eq!(bob_playlists.len(), 1);
        assert_eq!(bob_playlists[0].tracks.len(), 1);
        assert_eq!(
            storage
                .get_cover(ProviderId::Subsonic, &bob, "c1")
                .expect("get bob cover")
                .expect("bob cover present")
                .bytes,
            b"bob-img"
        );
        assert_eq!(
            storage
                .count_tracks(ProviderId::Local, &local_acc)
                .expect("count local"),
            1
        );
        assert_eq!(
            storage
                .get_cover(ProviderId::Local, &local_acc, "c1")
                .expect("get local cover")
                .expect("local cover present")
                .bytes,
            b"local-img"
        );

        // Save a session for Bob, purge Alice again -> Bob's session stays intact.
        storage
            .save_session(&PlaybackSession {
                provider_id: ProviderId::Subsonic,
                account_id: bob.clone(),
                queue_track_ids: vec!["b1".to_string()],
                current_index: Some(0),
                position_ms: 5_000,
                autoplay_on_restart: false,
            })
            .expect("save bob session");
        storage
            .purge_provider_account(ProviderId::Subsonic, &alice)
            .expect("re-purge alice");
        let bob_session = storage
            .load_session()
            .expect("load bob session")
            .expect("bob session preserved");
        assert_eq!(bob_session.account_id, bob);
    }

    #[test]
    fn cover_cache_enforces_ttl_item_limit_and_lru_byte_eviction() {
        let policy = CoverCachePolicy {
            max_total_bytes: 1_000,
            max_item_bytes: 500,
            default_ttl_secs: 60,
        };
        let storage = Storage::open_in_memory()
            .expect("open in-memory storage")
            .with_cover_policy(policy);
        let acc = AccountId::local_default();

        // Oversized single item is rejected.
        let oversized = vec![0xABu8; 501];
        assert!(matches!(
            storage.put_cover_at(
                ProviderId::Local,
                &acc,
                "too-big",
                "image/png",
                &oversized,
                1_000,
                60,
            ),
            Err(StorageError::CoverTooLarge {
                size_bytes: 501,
                max_item_bytes: 500
            })
        ));

        // Insert A (400B) and B (400B).
        let bytes_a = vec![1u8; 400];
        let bytes_b = vec![2u8; 400];
        let bytes_c = vec![3u8; 400];

        storage
            .put_cover_at(
                ProviderId::Local,
                &acc,
                "A",
                "image/jpeg",
                &bytes_a,
                1_000,
                60,
            )
            .expect("put A");
        storage
            .put_cover_at(
                ProviderId::Local,
                &acc,
                "B",
                "image/jpeg",
                &bytes_b,
                1_001,
                60,
            )
            .expect("put B");

        // Access A so B becomes least-recently-used.
        let hit_a = storage
            .get_cover_at(ProviderId::Local, &acc, "A", 1_002)
            .expect("get A")
            .expect("A present");
        assert_eq!(hit_a.bytes, bytes_a);

        // Insert C (400B): total 1200 > 1000 => B must be evicted, A and C remain.
        storage
            .put_cover_at(
                ProviderId::Local,
                &acc,
                "C",
                "image/jpeg",
                &bytes_c,
                1_003,
                60,
            )
            .expect("put C");

        let stats = storage.cover_cache_stats().expect("stats after eviction");
        assert_eq!(stats.entry_count, 2);
        assert_eq!(stats.total_bytes, 800);

        assert!(storage
            .get_cover_at(ProviderId::Local, &acc, "B", 1_004)
            .expect("get B")
            .is_none());
        assert!(storage
            .get_cover_at(ProviderId::Local, &acc, "A", 1_004)
            .expect("get A")
            .is_some());
        assert!(storage
            .get_cover_at(ProviderId::Local, &acc, "C", 1_004)
            .expect("get C")
            .is_some());

        // TTL expiry: A expires at 1_060, C expires at 1_063.
        assert!(storage
            .get_cover_at(ProviderId::Local, &acc, "A", 1_060)
            .expect("get expired A")
            .is_none());
        assert!(storage
            .get_cover_at(ProviderId::Local, &acc, "C", 1_060)
            .expect("get non-expired C")
            .is_some());

        let purged = storage
            .purge_expired_covers_at(1_100)
            .expect("purge expired");
        assert_eq!(purged, 1);

        let empty_stats = storage.cover_cache_stats().expect("empty stats");
        assert_eq!(empty_stats.entry_count, 0);
        assert_eq!(empty_stats.total_bytes, 0);

        // Per-provider TTL caps commercial streaming providers to <= 24h by default.
        let default_policy = CoverCachePolicy::default();
        assert_eq!(default_policy.max_total_bytes, 64 * 1024 * 1024);
        assert_eq!(default_policy.max_item_bytes, 2 * 1024 * 1024);
        assert!(default_policy.ttl_for_provider(ProviderId::Spotify) <= 24 * 60 * 60);
        assert_eq!(
            default_policy.ttl_for_provider(ProviderId::Local),
            default_policy.default_ttl_secs
        );
    }

    #[test]
    fn settings_roundtrip_and_session_restore_never_autoplays() {
        let storage = Storage::open_in_memory().expect("open in-memory storage");

        // Defaults when nothing has been saved yet.
        assert_eq!(
            storage.load_settings().expect("load default settings"),
            AppSettings::default()
        );
        assert!(storage
            .load_session()
            .expect("load empty session")
            .is_none());

        let custom_settings = AppSettings {
            layout_mode: LayoutMode::Classic,
            theme: ThemePreference::Dark,
            density: UiDensity::Compact,
            font_scale: 1.25,
            sidebar_width: 280.0,
            show_queue: false,
            gpu_preference: "integrated".to_string(),
            volume: 0.65,
            muted: true,
            eq_enabled: true,
            eq_gains_db: [3.0, 2.0, 1.0, 0.0, -1.0, -2.0, 0.5, 1.5, 2.5, 3.5],
            replay_gain_enabled: true,
            minimize_to_tray: true,
            window_width: 1440.0,
            window_height: 900.0,
        };
        storage
            .save_settings(&custom_settings)
            .expect("save custom settings");
        assert_eq!(
            storage.load_settings().expect("reload custom settings"),
            custom_settings
        );

        // Attempt to save a session with autoplay_on_restart = true.
        let session = PlaybackSession {
            provider_id: ProviderId::Local,
            account_id: AccountId::local_default(),
            queue_track_ids: vec!["t1".to_string(), "t2".to_string(), "t3".to_string()],
            current_index: Some(1),
            position_ms: 42_500,
            autoplay_on_restart: true,
        };
        storage.save_session(&session).expect("save session");

        let restored = storage
            .load_session()
            .expect("load session")
            .expect("session present");
        assert!(
            !restored.autoplay_on_restart,
            "session restore must NEVER enable autoplay on restart"
        );
        assert_eq!(restored.provider_id, ProviderId::Local);
        assert_eq!(restored.account_id, AccountId::local_default());
        assert_eq!(restored.queue_track_ids, vec!["t1", "t2", "t3"]);
        assert_eq!(restored.current_index, Some(1));
        assert_eq!(restored.position_ms, 42_500);

        // Even if the persisted JSON in SQLite is tampered with to set autoplay_on_restart=true,
        // load_session() must still unconditionally return false.
        let tampered_json = serde_json::to_string(&session).expect("serialize tampered session");
        assert!(tampered_json.contains("\"autoplay_on_restart\":true"));
        storage
            .execute_sql_for_test(&format!(
                "UPDATE playback_session SET session_json = '{}' WHERE id = 1;",
                tampered_json.replace('\'', "''")
            ))
            .expect("tamper session row");

        let restored_after_tamper = storage
            .load_session()
            .expect("load tampered session")
            .expect("session present");
        assert!(
            !restored_after_tamper.autoplay_on_restart,
            "load_session must force autoplay_on_restart = false even if DB JSON has true"
        );
    }

    #[test]
    fn fts5_search_syncs_on_upsert_update_purge_and_handles_short_and_special_queries() {
        let storage = Storage::open_in_memory().expect("open in-memory storage");
        let acc_a = AccountId("alice".to_string());
        let acc_b = AccountId("bob".to_string());

        let t1 = make_track(
            ProviderId::Local,
            &acc_a,
            "t1",
            "Nocturne \"OR\" *Star*",
            "Alpine Consort",
            "ZX Sessions",
        );
        let t2 = make_track(
            ProviderId::Local,
            &acc_b,
            "t2",
            "Nocturne \"OR\" *Star*",
            "Alpine Consort",
            "ZX Sessions",
        );
        storage
            .upsert_tracks(&[t1.clone(), t2.clone()])
            .expect("upsert initial tracks");

        // FTS5 query (>= 3 chars) with quotes and FTS5 operators must not error or leak across accounts.
        let special_hits = storage
            .search_tracks(ProviderId::Local, &acc_a, "\"OR\" *star*", 10)
            .expect("fts5 special chars");
        assert_eq!(special_hits, vec![t1.clone()]);

        // Short query (< 3 chars) falls back cleanly to LIKE.
        let short_hits = storage
            .search_tracks(ProviderId::Local, &acc_a, "zx", 10)
            .expect("short fallback search");
        assert_eq!(short_hits, vec![t1.clone()]);

        // Conflict update syncs FTS5: old text stops matching, new text matches.
        let mut t1_updated = t1.clone();
        t1_updated.title = "Solstice Drift".to_string();
        storage
            .upsert_tracks(&[t1_updated.clone()])
            .expect("upsert conflict update");

        assert!(storage
            .search_tracks(ProviderId::Local, &acc_a, "nocturne", 10)
            .expect("old title absent")
            .is_empty());
        assert_eq!(
            storage
                .search_tracks(ProviderId::Local, &acc_a, "solstice", 10)
                .expect("new title found"),
            vec![t1_updated]
        );

        // Purge account A: removes A from FTS5 while keeping B intact.
        storage
            .purge_provider_account(ProviderId::Local, &acc_a)
            .expect("purge acc_a");
        assert!(storage
            .search_tracks(ProviderId::Local, &acc_a, "solstice", 10)
            .expect("purged account empty")
            .is_empty());
        assert_eq!(
            storage
                .search_tracks(ProviderId::Local, &acc_b, "nocturne", 10)
                .expect("acc_b preserved"),
            vec![t2]
        );

        // Verify FTS5 internal index integrity after insert, conflict update, and purge.
        storage
            .execute_sql_for_test("INSERT INTO tracks_fts(tracks_fts) VALUES ('integrity-check');")
            .expect("fts5 integrity-check must succeed");
    }

    #[test]
    fn low_memory_pragmas_and_columnar_sliding_window_deep_pagination_zero_mismatch() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let db_path = dir.path().join("columnar_window.db");
        let storage = Storage::open(&db_path).expect("open disk storage");
        storage
            .apply_low_memory_pragmas()
            .expect("apply low-memory pragmas");

        let local_acc = AccountId::local_default();
        let other_acc = AccountId("other-user".to_string());

        // Insert a rich track exercising EVERY single field (including ArtworkRef variants,
        // external_url, attribution, album_artist, replay_gain_db) to verify zero data mismatch.
        let rich_tracks = vec![
            Track {
                id: TrackRef::new(ProviderId::Local, local_acc.clone(), "rich-0"),
                title: "Café Nocturne".to_string(),
                artist: "Björk Consort".to_string(),
                album: "Zürich Überwald Sessions".to_string(),
                album_artist: Some("Björk Ensemble".to_string()),
                track_number: Some(3),
                disc_number: Some(2),
                duration_ms: 245_678,
                year: Some(2024),
                genre: Some("Electronic".to_string()),
                artwork: ArtworkRef::LocalPath("/music/covers/cafe.jpg".to_string()),
                codec: Some("FLAC".to_string()),
                sample_rate_hz: Some(96_000),
                bitrate_kbps: Some(2_400),
                external_url: Some("https://example.org/tracks/rich-0".to_string()),
                attribution: Some("CC-BY-4.0".to_string()),
                replay_gain_db: Some(-6),
            },
            Track {
                id: TrackRef::new(ProviderId::Local, local_acc.clone(), "rich-1"),
                title: "日本語の信号 (Naïve)".to_string(),
                artist: "Alpine Drift".to_string(),
                album: "Sketches Vol. 1".to_string(),
                album_artist: None,
                track_number: Some(7),
                disc_number: None,
                duration_ms: 198_000,
                year: Some(2026),
                genre: Some("Ambient".to_string()),
                artwork: ArtworkRef::RemoteHttps("https://cdn.example.org/art.webp".to_string()),
                codec: Some("OPUS".to_string()),
                sample_rate_hz: Some(48_000),
                bitrate_kbps: Some(192),
                external_url: None,
                attribution: None,
                replay_gain_db: Some(2),
            },
        ];
        storage
            .upsert_tracks(&rich_tracks)
            .expect("upsert rich tracks");

        // Insert 4,096 more tracks in 1,024-row batches so keyset anchors span 4+ buckets.
        const BULK_EXTRA: usize = 4_096;
        let mut batch = Vec::with_capacity(1_024);
        for i in 0..BULK_EXTRA {
            let artist = if i % 64 == 7 {
                "Soloist007".to_string()
            } else {
                format!("Artist {:03}", i % 200)
            };
            let mut tr = make_track(
                ProviderId::Local,
                &local_acc,
                &format!("win-{i:05}"),
                &format!("Window Track {i:05}"),
                &artist,
                &format!("Album {:03} Vol. {}", i % 300, (i % 12) + 1),
            );
            tr.track_number = Some((i % 20 + 1) as u32);
            tr.disc_number = Some((i % 3 + 1) as u32);
            tr.year = Some(1980 + (i % 46) as u32);
            tr.duration_ms = 120_000 + (i as u64) * 10;
            batch.push(tr);
            if batch.len() == 1_024 {
                storage.upsert_tracks(&batch).expect("upsert 1k batch");
                batch.clear();
            }
        }
        assert!(batch.is_empty());

        // Add cross-account decoys with identical Unicode tokens to prove isolation!
        let decoy = make_track(
            ProviderId::Subsonic,
            &other_acc,
            "decoy-cafe",
            "Café Nocturne Decoy",
            "Björk Decoy",
            "Zürich Decoy",
        );
        storage.upsert_tracks(&[decoy]).expect("upsert decoy");

        let total = storage
            .count_tracks(ProviderId::Local, &local_acc)
            .expect("count local");
        assert_eq!(total, BULK_EXTRA + 2);

        // 1. Exact field-by-field fidelity for page 0 (zero JSON deserialize!).
        let head = storage
            .load_track_window(ProviderId::Local, &local_acc, 0, 4)
            .expect("load window 0..4");
        assert_eq!(head.len(), 4);
        assert_eq!(head[0], rich_tracks[0]);
        assert_eq!(head[1], rich_tracks[1]);
        assert_eq!(head[2].id.opaque_id, "win-00000");
        assert_eq!(head[3].id.opaque_id, "win-00001");

        // 2. Deep offset jumps + random jumps + deterministic ordering across keyset buckets.
        let deep_mid = storage
            .load_track_window(ProviderId::Local, &local_acc, 2_050, 128)
            .expect("deep mid window");
        assert_eq!(deep_mid.len(), 128);
        assert_eq!(deep_mid[0].id.opaque_id, "win-02048");
        assert_eq!(deep_mid[127].id.opaque_id, "win-02175");

        let deep_tail = storage
            .load_track_window(ProviderId::Local, &local_acc, 4_048, 128)
            .expect("deep tail window");
        assert_eq!(deep_tail.len(), 50);
        assert_eq!(deep_tail[0].id.opaque_id, "win-04046");
        assert_eq!(deep_tail[49].id.opaque_id, "win-04095");

        // Repeat jump back to mid is 100% deterministic.
        let deep_mid_repeat = storage
            .load_track_window(ProviderId::Local, &local_acc, 2_050, 128)
            .expect("repeat deep mid window");
        assert_eq!(deep_mid, deep_mid_repeat);

        // Past-end offset returns empty cleanly.
        assert!(storage
            .load_track_window(ProviderId::Local, &local_acc, 50_000, 128)
            .expect("past end window")
            .is_empty());

        // 3. Unicode / diacritic / CJK / cross-column / short-query FTS5 search + count parity.
        for (query, expected_id) in [
            ("café", "rich-0"),
            ("CAFÉ", "rich-0"),
            ("zürich", "rich-0"),
            ("überwald", "rich-0"),
            ("björk zürich", "rich-0"),
            ("日本語", "rich-1"),
            ("naïve", "rich-1"),
        ] {
            let cnt = storage
                .count_search_tracks(ProviderId::Local, &local_acc, query)
                .unwrap_or_else(|e| panic!("count_search_tracks({query}) failed: {e}"));
            let hits = storage
                .search_track_window(ProviderId::Local, &local_acc, query, 0, 32)
                .unwrap_or_else(|e| panic!("search_track_window({query}) failed: {e}"));
            assert_eq!(cnt, 1, "expected exactly 1 isolated hit for query '{query}'");
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].id.opaque_id, expected_id);
        }

        // Paginated search window over multi-page result set ("Soloist007" matches 64 rows).
        let artist_cnt = storage
            .count_search_tracks(ProviderId::Local, &local_acc, "Soloist007")
            .expect("count Soloist007");
        assert_eq!(artist_cnt, 64);
        let p0 = storage
            .search_track_window(ProviderId::Local, &local_acc, "Soloist007", 0, 25)
            .expect("search page 0");
        let p1 = storage
            .search_track_window(ProviderId::Local, &local_acc, "Soloist007", 25, 25)
            .expect("search page 1");
        let p2 = storage
            .search_track_window(ProviderId::Local, &local_acc, "Soloist007", 50, 25)
            .expect("search page 2");
        assert_eq!(p0.len() + p1.len() + p2.len(), artist_cnt);
        assert_eq!(p0[0].id.opaque_id, "win-00007");
        assert_eq!(p2.last().unwrap().id.opaque_id, "win-04039");

        // Purge decoy account -> single-scope FTS5 fast path engages and returns identical results!
        storage
            .purge_provider_account(ProviderId::Subsonic, &other_acc)
            .expect("purge decoy");
        assert_eq!(
            storage
                .count_search_tracks(ProviderId::Local, &local_acc, "café")
                .expect("single-scope count"),
            1
        );
        let single_scope_hits = storage
            .search_track_window(ProviderId::Local, &local_acc, "café", 0, 10)
            .expect("single-scope search");
        assert_eq!(single_scope_hits, vec![rich_tracks[0].clone()]);

        storage
            .checkpoint_and_shrink()
            .expect("checkpoint_and_shrink");
    }
}
