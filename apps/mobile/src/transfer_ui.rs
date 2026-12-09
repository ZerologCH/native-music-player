//! Mobile Import & Export Workbench — Touch-First ZeroLog Swiss Console (Android 16 + Host).
//!
//! Architectural & Compliance Invariants:
//! - Strictly lazily allocated (`app.transfer_ui: Option<Box<MobileTransferState>> = None` at boot -> 0 ms delta).
//! - Metadata-only exports (NEVER audio files; strictly guarded by `music_offline::vault::ensure_export_allowed`
//!   and `music_offline::vault::is_vault_path`).
//! - Android Storage Access Framework (`ACTION_OPEN_DOCUMENT` / `ACTION_CREATE_DOCUMENT`) integration
//!   with seamless atomic app-export-folder fallback on non-Android hosts.
//! - Safe non-destructive defaults: `WriteMode::CreatePrivate`, `deduplicate: false`,
//!   `liked_songs_copy_opt_in: false`, CSV formula neutralization ON by default (OWASP + `\n`/full-width),
//!   explicit `M3U_LOSSINESS_WARNING`, and 2-step `WriteMode::Replace` confirmation with 1-click JSON backup.
//! - Virtualized `ScrollArea::vertical().show_rows(...)` preview (`O(visible_rows)` for 100k tracks,
//!   never nested inside an outer `ScrollArea`).
//! - Compile-time edition isolation:
//!   - `edition-core`: ZERO commercial provider strings.
//!   - `edition-youtube-proposal`: ZERO Spotify strings.
//!   - `spotify-standalone` / `edition-spotify-proposal`: ZERO YouTube strings.

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, Id, Order, Rect, ScrollArea, Sense, Stroke,
    StrokeKind, TextEdit, Ui, WidgetInfo, WidgetType,
};
use nmp_core::{AccountId, ArtworkRef, ProviderId, Track, TrackRef};
use nmp_ui::format_duration_ms;
use transfer_core::{
    CandidateIndex, ExportSource, JobPhase, LibraryExport, MatchEngine, MatchOutcome,
    ProviderKind, ProviderTrackRef, TransferJob, TransferOptions, TransferPlaylist, TransferTrack,
    WriteMode,
};
use transfer_formats::{
    atomic_write_file, parse_takeout_directory, parse_takeout_playlist_csv, parse_takeout_zip,
    read_csv, read_json, read_m3u, write_csv, write_json, write_m3u, AtomicWriteOptions,
    CsvExportOptions, CsvLimits, JsonFormatLimits, M3uLimits, TakeoutLimits, M3U_LOSSINESS_WARNING,
};
use transfer_provider_api::{
    CapabilityEntry, CapabilityStatus, TransferCapabilityManifest, TransferDataType,
    TransferDirection,
};

use crate::theme::{
    blend_color, sfont_bold, sfont_medium, sfont_mono, sfont_mono_medium, sfont_regular,
    sfont_semibold, LookPalette,
};
use crate::widgets::{
    circle_icon_button, filter_chip, paint_single_line_ellipsis, pill_action_button,
    small_pill_button, vspace, ChipStyle, Icon, MIN_TOUCH_TARGET_DP,
};
use crate::{MobileMusicApp, SafeInsets};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TransferModeTab {
    ExportLocal,
    ImportLocal,
    ProviderPreview,
}

impl TransferModeTab {
    pub const fn label(self) -> &'static str {
        match self {
            Self::ExportLocal => "Export",
            Self::ImportLocal => "Import / Takeout",
            Self::ProviderPreview => "Provider-Vorschau",
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    JsonLossless,
    CsvFormulaSafe,
    M3u8,
}

impl ExportFormat {
    pub const fn label(self) -> &'static str {
        match self {
            Self::JsonLossless => "JSON (Lossless v1.0)",
            Self::CsvFormulaSafe => "CSV (Formula-Safe)",
            Self::M3u8 => "M3U8 (Extended)",
        }
    }

    pub const fn extension(self) -> &'static str {
        match self {
            Self::JsonLossless => "zerolog-playlist.json",
            Self::CsvFormulaSafe => "csv",
            Self::M3u8 => "m3u8",
        }
    }

    pub const fn mime_type(self) -> &'static str {
        match self {
            Self::JsonLossless => "application/json",
            Self::CsvFormulaSafe => "text/csv",
            Self::M3u8 => "audio/x-mpegurl",
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ImportFormat {
    Auto,
    Json,
    Csv,
    M3u8,
    Takeout,
}

impl ImportFormat {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Json => "JSON",
            Self::Csv => "CSV",
            Self::M3u8 => "M3U8",
            Self::Takeout => "Takeout",
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MatchFilter {
    All,
    AutoMatched,
    NeedsReview,
    Unmatched,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RowMatchState {
    Loaded,
    AutoMatched,
    NeedsReview,
    Unmatched,
}

#[derive(Clone, Debug)]
pub struct TransferPreviewRow {
    pub playlist_name: String,
    pub track: TransferTrack,
    pub match_state: RowMatchState,
    pub confidence_pct: Option<f64>,
    pub detail: String,
}

#[derive(Clone, Debug, Default)]
pub struct TransferExecutionReport {
    pub summary_title: String,
    pub output_path: Option<String>,
    pub total_items: usize,
    pub applied_items: usize,
    pub auto_matched: usize,
    pub needs_review: usize,
    pub unmatched: usize,
    pub skipped_duplicates: usize,
    pub bytes_written: Option<usize>,
    pub warnings: Vec<String>,
}

/// Strictly lazily initialized Mobile Import & Export Workbench state (`None` at cold start!).
pub struct MobileTransferState {
    pub mode_tab: TransferModeTab,

    // Export Local File state (metadata-only)
    pub export_format: ExportFormat,
    pub export_path_input: String,
    pub export_pretty_json: bool,
    pub export_csv_sanitize_formulas: bool,
    pub export_overwrite_confirmed: bool,
    pub export_report: Option<TransferExecutionReport>,
    pub saf_export_waiting: bool,
    pending_saf_export_items: usize,
    pending_saf_export_bytes: usize,
    pending_saf_export_warnings: Vec<String>,

    // Import File / Google Takeout state
    pub import_format: ImportFormat,
    pub import_path_input: String,
    pub saf_import_waiting: bool,
    pub import_options_expanded: bool,
    pub loaded_export: Option<LibraryExport>,
    pub preview_rows: Arc<Vec<TransferPreviewRow>>,
    cached_auto_count: usize,
    cached_review_count: usize,
    cached_unmatched_count: usize,
    pub match_filter: MatchFilter,
    pub filtered_indices: Vec<usize>,
    pub import_warnings: Vec<String>,
    pub unresolved_export_path: String,

    // Safe TransferJob & WriteMode controls
    pub options: TransferOptions,
    pub liked_songs_copy_opt_in: bool,
    pub replace_confirm_modal_open: bool,
    pub replace_safety_backup_done: bool,
    pub active_job: Option<TransferJob>,
    pub import_report: Option<TransferExecutionReport>,

    // Provider Transfer Dry-Run Preview state
    pub dry_run_track_count: usize,
    pub dry_run_requires_search: bool,
    pub dry_run_summary: Option<String>,

    // Feedback banners
    pub status_message: Option<String>,
    pub error_message: Option<String>,
    exports_dir: PathBuf,
    staging_dir: PathBuf,
    journals_dir: PathBuf,
}

impl MobileTransferState {
    pub fn new(data_dir: &Path) -> Self {
        let exports_dir = data_dir.join("exports");
        let staging_dir = data_dir.join("transfer_export_stage");
        let journals_dir = data_dir.join("transfer_journals");
        let default_export = exports_dir
            .join(format!(
                "zerolog-library.{}",
                ExportFormat::JsonLossless.extension()
            ))
            .display()
            .to_string();
        let default_unresolved = exports_dir
            .join("zerolog-unresolved-items.zerolog-playlist.json")
            .display()
            .to_string();

        Self {
            mode_tab: TransferModeTab::ExportLocal,
            export_format: ExportFormat::JsonLossless,
            export_path_input: default_export,
            export_pretty_json: true,
            export_csv_sanitize_formulas: true,
            export_overwrite_confirmed: false,
            export_report: None,
            saf_export_waiting: false,
            pending_saf_export_items: 0,
            pending_saf_export_bytes: 0,
            pending_saf_export_warnings: Vec::new(),
            import_format: ImportFormat::Auto,
            import_path_input: String::new(),
            saf_import_waiting: false,
            import_options_expanded: true,
            loaded_export: None,
            preview_rows: Arc::new(Vec::new()),
            cached_auto_count: 0,
            cached_review_count: 0,
            cached_unmatched_count: 0,
            match_filter: MatchFilter::All,
            filtered_indices: Vec::new(),
            import_warnings: Vec::new(),
            unresolved_export_path: default_unresolved,
            options: TransferOptions::default(),
            liked_songs_copy_opt_in: false,
            replace_confirm_modal_open: false,
            replace_safety_backup_done: false,
            active_job: None,
            import_report: None,
            dry_run_track_count: 1_000,
            dry_run_requires_search: true,
            dry_run_summary: None,
            status_message: None,
            error_message: None,
            exports_dir,
            staging_dir,
            journals_dir,
        }
    }

    pub fn is_saf_pending(&self) -> bool {
        self.saf_import_waiting || self.saf_export_waiting
    }

    pub fn set_export_format(&mut self, fmt: ExportFormat) {
        if self.export_format != fmt {
            self.export_format = fmt;
            let file_name = format!("zerolog-library.{}", fmt.extension());
            self.export_path_input = self.exports_dir.join(file_name).display().to_string();
        }
    }

    pub fn rebuild_filtered_indices(&mut self) {
        self.filtered_indices.clear();
        for (idx, row) in self.preview_rows.iter().enumerate() {
            let keep = match self.match_filter {
                MatchFilter::All => true,
                MatchFilter::AutoMatched => row.match_state == RowMatchState::AutoMatched,
                MatchFilter::NeedsReview => row.match_state == RowMatchState::NeedsReview,
                MatchFilter::Unmatched => row.match_state == RowMatchState::Unmatched,
            };
            if keep {
                self.filtered_indices.push(idx);
            }
        }
    }

    pub fn match_counts(&self) -> (usize, usize, usize, usize) {
        (
            self.preview_rows.len(),
            self.cached_auto_count,
            self.cached_review_count,
            self.cached_unmatched_count,
        )
    }

    fn serialize_export(&self, export: &LibraryExport) -> Result<(Vec<u8>, Vec<String>), String> {
        let mut bytes = Vec::with_capacity(64 * 1024);
        let mut warnings = Vec::new();
        match self.export_format {
            ExportFormat::JsonLossless => {
                write_json(&mut bytes, export, self.export_pretty_json)
                    .map_err(|e| format!("JSON Export fehlgeschlagen: {e}"))?;
            }
            ExportFormat::CsvFormulaSafe => {
                let csv_opts = CsvExportOptions {
                    sanitize_formulas: self.export_csv_sanitize_formulas,
                    use_crlf: false,
                };
                if !csv_opts.sanitize_formulas {
                    warnings.push(
                        "WARNUNG: Raw RFC 4180 CSV ohne Formel-Schutz exportiert (Tabellenkalkulations-Risiko)."
                            .to_string(),
                    );
                }
                write_csv(&mut bytes, export, &csv_opts)
                    .map_err(|e| format!("CSV Export fehlgeschlagen: {e}"))?;
            }
            ExportFormat::M3u8 => {
                let rep = write_m3u(&mut bytes, export)
                    .map_err(|e| format!("M3U8 Export fehlgeschlagen: {e}"))?;
                warnings.extend(rep.warnings);
            }
        }
        Ok((bytes, warnings))
    }

    /// Exports `export` directly to `self.export_path_input` via `atomic_write_file`
    /// (temp -> sync_all -> rename; blocks offline vault paths and refuses silent overwrite).
    pub fn execute_local_export(
        &mut self,
        export: &LibraryExport,
    ) -> Result<TransferExecutionReport, String> {
        let dest = PathBuf::from(self.export_path_input.trim());
        if dest.as_os_str().is_empty() {
            return Err("Bitte einen Ziel-Dateipfad für den Export angeben.".to_string());
        }
        music_offline::vault::ensure_export_allowed(&dest).map_err(|e| {
            format!("Export in geschützten Offline-Vault blockiert (Compliance/Sicherheit): {e}")
        })?;

        let total_items = export.total_track_count();
        let (bytes, warnings) = self.serialize_export(export)?;

        let write_opts = AtomicWriteOptions {
            overwrite_confirmed: self.export_overwrite_confirmed,
            unix_mode: Some(0o600),
        };
        atomic_write_file(&dest, &bytes, &write_opts)
            .map_err(|e| format!("Atomares Schreiben abgelehnt/fehlgeschlagen: {e}"))?;

        let report = TransferExecutionReport {
            summary_title: format!("Export abgeschlossen ({})", self.export_format.label()),
            output_path: Some(dest.display().to_string()),
            total_items,
            applied_items: total_items,
            auto_matched: total_items,
            needs_review: 0,
            unmatched: 0,
            skipped_duplicates: 0,
            bytes_written: Some(bytes.len()),
            warnings,
        };
        self.export_report = Some(report.clone());
        self.error_message = None;
        self.status_message = Some(format!(
            "{} Titel atomar nach {} exportiert ({} Bytes).",
            total_items,
            dest.display(),
            bytes.len()
        ));
        Ok(report)
    }

    /// Stages the serialized metadata-only export into app-private storage and launches
    /// Android SAF `ACTION_CREATE_DOCUMENT`. Falls back atomically to `exports_dir` on non-Android.
    pub fn stage_and_launch_saf_export(&mut self, export: &LibraryExport) -> Result<bool, String> {
        let suggested = format!("zerolog-library.{}", self.export_format.extension());
        let staged_path = self.staging_dir.join(&suggested);
        music_offline::vault::ensure_export_allowed(&staged_path)
            .map_err(|e| format!("Export-Staging im geschützten Vault blockiert: {e}"))?;

        let total_items = export.total_track_count();
        let (bytes, warnings) = self.serialize_export(export)?;

        atomic_write_file(
            &staged_path,
            &bytes,
            &AtomicWriteOptions {
                overwrite_confirmed: true,
                unix_mode: Some(0o600),
            },
        )
        .map_err(|e| format!("Zwischenspeichern für Export fehlgeschlagen: {e}"))?;

        let launched =
            crate::saf_open_export_saver(&staged_path, &suggested, self.export_format.mime_type());
        if launched {
            self.saf_export_waiting = true;
            self.pending_saf_export_items = total_items;
            self.pending_saf_export_bytes = bytes.len();
            self.pending_saf_export_warnings = warnings;
            self.error_message = None;
            self.status_message =
                Some("Android-Dateispeicher-Dialog geöffnet (Metadaten-Export)…".to_string());
            return Ok(true);
        }

        // Non-Android / host fallback: clean up staging file and write atomically to app exports dir
        let _ = fs::remove_file(&staged_path);
        let fallback_dest = self.exports_dir.join(&suggested);
        music_offline::vault::ensure_export_allowed(&fallback_dest)
            .map_err(|e| format!("Export im geschützten Vault blockiert: {e}"))?;
        atomic_write_file(
            &fallback_dest,
            &bytes,
            &AtomicWriteOptions {
                overwrite_confirmed: true,
                unix_mode: Some(0o600),
            },
        )
        .map_err(|e| format!("Lokaler Export fehlgeschlagen: {e}"))?;

        self.export_path_input = fallback_dest.display().to_string();
        let report = TransferExecutionReport {
            summary_title: format!(
                "Export in App-Exportordner ({})",
                self.export_format.label()
            ),
            output_path: Some(fallback_dest.display().to_string()),
            total_items,
            applied_items: total_items,
            auto_matched: total_items,
            needs_review: 0,
            unmatched: 0,
            skipped_duplicates: 0,
            bytes_written: Some(bytes.len()),
            warnings,
        };
        self.export_report = Some(report);
        self.error_message = None;
        self.status_message = Some(format!(
            "{} Titel atomar im App-Exportordner gespeichert ({} Bytes).",
            total_items,
            bytes.len()
        ));
        Ok(false)
    }

    /// Consumes a completed Android SAF export callback status (`"OK:<name>"`, `"CANCELLED"`, `"ERR:..."`).
    pub fn handle_saf_export_result(&mut self, result: &str) {
        self.saf_export_waiting = false;
        if let Some(display_name) = result.strip_prefix("OK:") {
            let clean_name = display_name.trim();
            let total = self.pending_saf_export_items;
            let bytes = self.pending_saf_export_bytes;
            let warnings = std::mem::take(&mut self.pending_saf_export_warnings);
            self.export_report = Some(TransferExecutionReport {
                summary_title: format!(
                    "Android SAF Export abgeschlossen ({})",
                    self.export_format.label()
                ),
                output_path: Some(format!("Android Dateien: {clean_name}")),
                total_items: total,
                applied_items: total,
                auto_matched: total,
                needs_review: 0,
                unmatched: 0,
                skipped_duplicates: 0,
                bytes_written: Some(bytes),
                warnings,
            });
            self.error_message = None;
            self.status_message = Some(format!(
                "{total} Titel über Android Dateien als \"{clean_name}\" gespeichert ({bytes} Bytes)."
            ));
        } else if result == "CANCELLED" {
            self.pending_saf_export_warnings.clear();
            self.status_message = Some("Speichervorgang abgebrochen.".to_string());
        } else {
            self.pending_saf_export_warnings.clear();
            let detail = result.strip_prefix("ERR:").unwrap_or(result).trim();
            self.error_message = Some(format!("Android SAF Export fehlgeschlagen: {detail}"));
        }
    }

    /// Launches Android SAF `ACTION_OPEN_DOCUMENT` to pick a JSON / CSV / M3U8 / Takeout ZIP file.
    pub fn launch_saf_import_picker(&mut self) -> bool {
        if crate::saf_open_import_picker() {
            self.saf_import_waiting = true;
            self.error_message = None;
            self.status_message =
                Some("Android Dateiauswahl geöffnet (JSON / CSV / M3U8 / Takeout ZIP)…".to_string());
            true
        } else {
            self.saf_import_waiting = false;
            self.status_message = Some(
                "Android SAF nur auf Android verfügbar — bitte Dateipfad direkt unten eingeben."
                    .to_string(),
            );
            false
        }
    }

    /// Consumes a staged SAF import path, parses it 100% offline, and runs deterministic matching.
    /// Always removes any staged file under `transfer_import/` on BOTH `Ok` and `Err` so up to
    /// 64 MiB is never stranded in cache on a malformed import file.
    pub fn handle_saf_import_picked(&mut self, staged_path: &str, catalog: &[Track]) {
        self.saf_import_waiting = false;
        let path = PathBuf::from(staged_path);
        self.import_path_input = staged_path.to_string();
        let load_res = self.load_import_from_path(&path);
        if path
            .parent()
            .and_then(|p| p.file_name())
            .is_some_and(|n| n == "transfer_import")
        {
            let _ = fs::remove_file(&path);
        }
        match load_res {
            Ok(count) => {
                if count > 0 {
                    self.run_local_match_preview(catalog);
                }
            }
            Err(err) => {
                self.error_message = Some(err);
            }
        }
    }

    /// Consumes a SAF error or cancellation message from `MainActivity.consumeTransferError()`.
    pub fn handle_saf_transfer_error(&mut self, err: &str) {
        self.saf_import_waiting = false;
        self.saf_export_waiting = false;
        if err == "CANCELLED" {
            self.status_message = Some("Dateiauswahl abgebrochen.".to_string());
        } else if !err.trim().is_empty() {
            self.error_message = Some(err.trim().to_string());
        }
    }

    /// Parses a user-supplied JSON, CSV, M3U8, or Google Takeout ZIP/CSV/directory 100% offline.
    pub fn load_import_from_path(&mut self, path: &Path) -> Result<usize, String> {
        if path.as_os_str().is_empty() {
            return Err("Bitte einen Datei- oder Archivpfad zum Importieren angeben.".to_string());
        }
        music_offline::vault::ensure_export_allowed(path).map_err(|e| {
            format!("Import aus geschütztem Offline-Vault blockiert (Compliance/Sicherheit): {e}")
        })?;
        if !path.exists() {
            return Err(format!("Pfad nicht gefunden: {}", path.display()));
        }

        let detected = if self.import_format == ImportFormat::Auto {
            detect_import_format(path)
        } else {
            self.import_format
        };

        let mut warnings = Vec::new();
        let parsed = match detected {
            ImportFormat::Json => {
                let f = File::open(path).map_err(|e| format!("Datei öffnen fehlgeschlagen: {e}"))?;
                read_json(BufReader::new(f), &JsonFormatLimits::default())
                    .map_err(|e| format!("JSON Import fehlgeschlagen: {e}"))?
            }
            ImportFormat::Csv => {
                let f = File::open(path).map_err(|e| format!("Datei öffnen fehlgeschlagen: {e}"))?;
                read_csv(BufReader::new(f), &CsvLimits::default())
                    .map_err(|e| format!("CSV Import fehlgeschlagen: {e}"))?
            }
            ImportFormat::M3u8 => {
                let f = File::open(path).map_err(|e| format!("Datei öffnen fehlgeschlagen: {e}"))?;
                let pl_name = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Imported M3U8");
                let rep = read_m3u(BufReader::new(f), pl_name, &M3uLimits::default())
                    .map_err(|e| format!("M3U8 Import fehlgeschlagen: {e}"))?;
                warnings.extend(rep.warnings);
                rep.export
            }
            ImportFormat::Takeout => {
                if path.is_dir() {
                    let rep = parse_takeout_directory(path, &TakeoutLimits::default())
                        .map_err(|e| format!("Takeout-Ordner fehlgeschlagen: {e}"))?;
                    warnings.extend(rep.warnings);
                    rep.export
                } else if path
                    .extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
                {
                    let f =
                        File::open(path).map_err(|e| format!("ZIP öffnen fehlgeschlagen: {e}"))?;
                    let rep = parse_takeout_zip(BufReader::new(f), &TakeoutLimits::default())
                        .map_err(|e| format!("Takeout-ZIP fehlgeschlagen: {e}"))?;
                    warnings.extend(rep.warnings);
                    rep.export
                } else {
                    let f =
                        File::open(path).map_err(|e| format!("CSV öffnen fehlgeschlagen: {e}"))?;
                    let pl_name = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("Takeout Playlist");
                    let (pl, needs_hydration) =
                        parse_takeout_playlist_csv(BufReader::new(f), pl_name, &CsvLimits::default())
                            .map_err(|e| format!("Takeout-CSV fehlgeschlagen: {e}"))?;
                    if needs_hydration {
                        warnings.push(
                            "Einige Takeout-Zeilen enthalten nur Video-IDs ohne Titel."
                                .to_string(),
                        );
                    }
                    let mut exp = LibraryExport::new(ExportSource::new(
                        ProviderKind::GoogleTakeout,
                        "google_takeout_csv",
                    ));
                    exp.playlists.push(pl);
                    exp
                }
            }
            ImportFormat::Auto => unreachable!(),
        };

        let mut rows = Vec::with_capacity(parsed.total_track_count());
        for pl in &parsed.playlists {
            for tr in &pl.tracks {
                rows.push(TransferPreviewRow {
                    playlist_name: pl.name.clone(),
                    track: tr.clone(),
                    match_state: RowMatchState::Loaded,
                    confidence_pct: None,
                    detail: "Offline geladen".to_string(),
                });
            }
        }
        for tr in &parsed.liked_tracks {
            rows.push(TransferPreviewRow {
                playlist_name: "Liked Songs (Opt-In)".to_string(),
                track: tr.clone(),
                match_state: RowMatchState::Loaded,
                confidence_pct: None,
                detail: "Liked Songs — nur mit Opt-In kopieren".to_string(),
            });
        }

        let total = rows.len();
        self.preview_rows = Arc::new(rows);
        self.cached_auto_count = 0;
        self.cached_review_count = 0;
        self.cached_unmatched_count = 0;
        self.loaded_export = Some(parsed);
        self.import_warnings = warnings;
        self.match_filter = MatchFilter::All;
        self.rebuild_filtered_indices();
        self.import_report = None;
        self.error_message = None;
        self.import_options_expanded = false;
        self.status_message = Some(format!(
            "{total} Titel aus {} geladen (100% offline, 0 Netzwerkanfragen).",
            path.file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Datei")
        ));

        let safe_opts = TransferOptions {
            write_mode: if self.options.write_mode == WriteMode::Replace
                && !self.options.replace_confirmed
            {
                WriteMode::CreatePrivate
            } else {
                self.options.write_mode
            },
            ..self.options.clone()
        };
        if let Ok(mut job) = TransferJob::new(
            ProviderKind::JsonFile,
            ProviderKind::Local,
            path.file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Mobile Import Job"),
            safe_opts,
        ) {
            if let Some(exp) = &self.loaded_export {
                for (pl_idx, pl) in exp.playlists.iter().enumerate() {
                    job.load_tracks(pl_idx, &pl.tracks);
                }
                if !exp.liked_tracks.is_empty() && self.liked_songs_copy_opt_in {
                    job.load_tracks(exp.playlists.len(), &exp.liked_tracks);
                }
            }
            let _ = job.transition(JobPhase::Matching);
            self.active_job = Some(job);
        }

        Ok(total)
    }

    /// Runs the 100% deterministic local `MatchEngine` over loaded preview rows against `catalog`.
    pub fn run_local_match_preview(&mut self, catalog: &[Track]) {
        if self.preview_rows.is_empty() {
            self.error_message =
                Some("Bitte zuerst eine Datei laden, bevor der Abgleich gestartet wird.".to_string());
            return;
        }

        let candidates: Vec<TransferTrack> = catalog
            .iter()
            .enumerate()
            .map(|(i, t)| track_to_transfer_track(t, i))
            .collect();
        let index = CandidateIndex::build(candidates, Some(ProviderKind::Local));
        let engine = MatchEngine::default();

        let mut updated = Vec::with_capacity(self.preview_rows.len());
        let mut auto_count = 0usize;
        let mut review_count = 0usize;
        let mut unmatched_count = 0usize;

        for row in self.preview_rows.iter() {
            let mut next = row.clone();
            match engine.match_track(&row.track, &index) {
                MatchOutcome::AutoAccepted(score) => {
                    auto_count += 1;
                    next.match_state = RowMatchState::AutoMatched;
                    next.confidence_pct = Some(score.confidence * 100.0);
                    next.detail = format!(
                        "{:?} ({:.1}%)",
                        score.strategy,
                        score.confidence * 100.0
                    );
                }
                MatchOutcome::NeedsReview(cands) => {
                    review_count += 1;
                    next.match_state = RowMatchState::NeedsReview;
                    next.confidence_pct = cands.first().map(|c| c.confidence * 100.0);
                    next.detail = format!("Prüfung ({} Kandidaten)", cands.len());
                }
                MatchOutcome::Unmatched { reason } => {
                    unmatched_count += 1;
                    next.match_state = RowMatchState::Unmatched;
                    next.confidence_pct = None;
                    next.detail = format!("Unmatched ({reason:?})");
                }
            }
            updated.push(next);
        }

        self.preview_rows = Arc::new(updated);
        self.cached_auto_count = auto_count;
        self.cached_review_count = review_count;
        self.cached_unmatched_count = unmatched_count;
        self.rebuild_filtered_indices();
        self.error_message = None;
        self.status_message = Some(format!(
            "Abgleich fertig: {auto_count} Auto-Match, {review_count} Prüfung, {unmatched_count} Unmatched (0 ML / 0 Netzwerk)."
        ));
    }

    /// Exports unresolved (`NeedsReview` + `Unmatched`) rows atomically to JSON or formula-safe CSV.
    pub fn export_unresolved_items(&mut self, as_csv: bool) -> Result<usize, String> {
        let unresolved: Vec<TransferTrack> = self
            .preview_rows
            .iter()
            .filter(|r| {
                matches!(
                    r.match_state,
                    RowMatchState::NeedsReview | RowMatchState::Unmatched
                )
            })
            .enumerate()
            .map(|(i, r)| {
                let mut tr = r.track.clone();
                tr.occurrence_index = i;
                tr
            })
            .collect();

        if unresolved.is_empty() {
            return Err(
                "Keine ungelösten Einträge (Prüfung / Unmatched) zum Exportieren vorhanden."
                    .to_string(),
            );
        }

        let count = unresolved.len();
        let mut exp = LibraryExport::new(ExportSource::new(
            ProviderKind::Local,
            "unresolved_transfer_report",
        ));
        exp.playlists
            .push(TransferPlaylist::new("Unresolved Transfer Items").with_tracks(unresolved));

        let dest = if as_csv {
            self.exports_dir.join("zerolog-unresolved-items.csv")
        } else {
            PathBuf::from(self.unresolved_export_path.trim())
        };
        music_offline::vault::ensure_export_allowed(&dest)
            .map_err(|e| format!("Unresolved-Export im geschützten Offline-Vault blockiert: {e}"))?;

        let mut bytes = Vec::new();
        if as_csv {
            write_csv(&mut bytes, &exp, &CsvExportOptions::default())
                .map_err(|e| format!("Unresolved CSV fehlgeschlagen: {e}"))?;
        } else {
            write_json(&mut bytes, &exp, true)
                .map_err(|e| format!("Unresolved JSON fehlgeschlagen: {e}"))?;
        }

        atomic_write_file(
            &dest,
            &bytes,
            &AtomicWriteOptions {
                overwrite_confirmed: true,
                unix_mode: Some(0o600),
            },
        )
        .map_err(|e| format!("Unresolved Datei schreiben fehlgeschlagen: {e}"))?;

        self.error_message = None;
        self.status_message = Some(format!(
            "{count} ungelöste Einträge nach {} exportiert.",
            dest.display()
        ));
        Ok(count)
    }

    pub fn pause_active_job(&mut self) {
        if let Some(job) = &mut self.active_job {
            match job.pause("Vom Benutzer pausiert") {
                Ok(()) => {
                    self.status_message =
                        Some("Transfer-Job pausiert (Checkpoints erhalten).".to_string());
                    self.error_message = None;
                }
                Err(e) => self.error_message = Some(format!("Pausieren nicht möglich: {e}")),
            }
        }
    }

    pub fn resume_active_job(&mut self) {
        if let Some(job) = &mut self.active_job {
            match job.resume() {
                Ok(phase) => {
                    self.status_message =
                        Some(format!("Transfer-Job fortgesetzt (Phase: {phase:?})."));
                    self.error_message = None;
                }
                Err(e) => self.error_message = Some(format!("Fortsetzen nicht möglich: {e}")),
            }
        }
    }

    pub fn cancel_active_job(&mut self) {
        if let Some(job) = &mut self.active_job {
            match job.cancel() {
                Ok(()) => {
                    self.status_message = Some("Transfer-Job abgebrochen.".to_string());
                    self.error_message = None;
                }
                Err(e) => self.error_message = Some(format!("Abbrechen nicht möglich: {e}")),
            }
        }
    }

    pub fn purge_temp_journals(&mut self) -> usize {
        let mut removed = 0usize;
        if let Ok(entries) = fs::read_dir(&self.journals_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() && fs::remove_file(&p).is_ok() {
                    removed += 1;
                }
            }
        }
        self.active_job = None;
        self.status_message = Some(format!(
            "Temporäre Transfer-Journale bereinigt ({removed} Dateien entfernt; Benutzer-Exporte unberührt)."
        ));
        removed
    }

    /// Executes an offline Dry-Run projection for the Provider Preview tab (ZERO network calls!).
    pub fn run_provider_dry_run(&mut self) {
        let count = self.dry_run_track_count.max(1);
        let opts = TransferOptions {
            write_mode: WriteMode::CreatePrivate,
            replace_confirmed: false,
            deduplicate: self.options.deduplicate,
            batch_size: 50,
            create_private_by_default: true,
            verify_after_write: true,
        };
        if let Ok(mut job) = TransferJob::new(
            ProviderKind::Local,
            ProviderKind::Local,
            format!("Dry-Run Preview ({count} tracks)"),
            opts,
        ) {
            let _ = job.transition(JobPhase::Matching);
            let _ = job.pause("Dry-Run Preview — keine Live-Writes (Gate G4/T5 BLOCKED)");
            self.active_job = Some(job);
        }

        self.dry_run_summary = Some(build_edition_dry_run_summary(
            count,
            self.dry_run_requires_search,
        ));
        self.error_message = None;
        self.status_message = Some(
            "Offline Dry-Run berechnet (0 Netzwerkanfragen, keine unautorisierten Live-Writes)."
                .to_string(),
        );
    }
}

fn detect_import_format(path: &Path) -> ImportFormat {
    if path.is_dir() {
        return ImportFormat::Takeout;
    }
    match path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("json") => ImportFormat::Json,
        Some("m3u" | "m3u8") => ImportFormat::M3u8,
        Some("zip") => ImportFormat::Takeout,
        Some("csv") => {
            if let Ok(f) = File::open(path) {
                let mut limited = BufReader::new(f).take(4096);
                let mut first_line = Vec::new();
                if limited.read_until(b'\n', &mut first_line).is_ok() {
                    let first = String::from_utf8_lossy(&first_line).to_ascii_lowercase();
                    if first.contains("video id") || first.contains("playlist video creation") {
                        return ImportFormat::Takeout;
                    }
                }
            }
            ImportFormat::Csv
        }
        _ => ImportFormat::Json,
    }
}

/// Converts a mobile `Track` into a minimal metadata-only `TransferTrack` (zero secrets, zero stream URLs).
pub fn track_to_transfer_track(track: &Track, occurrence_index: usize) -> TransferTrack {
    let mut tr = TransferTrack::new(track.title.clone(), vec![track.artist.clone()])
        .with_occurrence_index(occurrence_index);
    if !track.album.trim().is_empty() {
        tr = tr.with_album(track.album.clone());
    }
    if track.duration_ms > 0 {
        tr = tr.with_duration_ms(track.duration_ms);
    }
    if track.id.provider == ProviderId::Local && !track.id.opaque_id.trim().is_empty() {
        tr = tr.with_provider_ref(
            ProviderTrackRef::new(ProviderKind::Local, track.id.opaque_id.clone())
                .with_canonical_url(track.id.opaque_id.clone()),
        );
    }
    tr
}

/// Builds a canonical metadata-only `LibraryExport` from the active mobile workspace.
///
/// Strictly excludes audio binaries and any path inside the protected `offline-vault`.
pub fn build_library_export_from_app(app: &MobileMusicApp) -> LibraryExport {
    let tracks = app.workspace_tracks();
    let playlists = app.workspace_playlists();
    let mut export = LibraryExport::new(ExportSource::new(
        ProviderKind::Local,
        "zerolog_mobile_metadata_export",
    ));

    for pl in playlists {
        let mut tpl = TransferPlaylist::new(pl.name.clone());
        tpl.id = Some(pl.id.opaque_id.clone());
        tpl.is_public = Some(false);
        tpl.tracks = pl
            .tracks
            .iter()
            .filter(|t| !music_offline::vault::is_vault_path(Path::new(&t.id.opaque_id)))
            .enumerate()
            .map(|(i, t)| track_to_transfer_track(t, i))
            .collect();
        export.playlists.push(tpl);
    }

    if !tracks.is_empty() {
        let mut main_pl = TransferPlaylist::new("ZeroLog Mobile Library");
        main_pl.is_public = Some(false);
        main_pl.tracks = tracks
            .iter()
            .filter(|t| !music_offline::vault::is_vault_path(Path::new(&t.id.opaque_id)))
            .enumerate()
            .map(|(i, t)| track_to_transfer_track(t, i))
            .collect();
        export.playlists.push(main_pl);
    }

    export.reindex_occurrences();
    export
}

/// Converts a parsed `LibraryExport` into local mobile `Track` records for `app.local_tracks`.
pub fn library_export_to_local_tracks(
    export: &LibraryExport,
    include_liked_opt_in: bool,
) -> Vec<Track> {
    let mut out = Vec::with_capacity(export.total_track_count());
    let mut push_track = |pl_name: &str, idx: usize, tr: &TransferTrack| {
        let artist = if tr.artists.is_empty() {
            "Unbekannter Interpret".to_string()
        } else {
            tr.artists.join(", ")
        };
        let album = tr.album.clone().unwrap_or_else(|| pl_name.to_string());
        let opaque_id = tr
            .provider_ref
            .as_ref()
            .map(|p| p.id.clone())
            .filter(|s| {
                !s.trim().is_empty() && !music_offline::vault::is_vault_path(Path::new(s.trim()))
            })
            .unwrap_or_else(|| format!("imported-{}-{idx}", tr.content_fingerprint()));
        let external_url = tr
            .provider_ref
            .as_ref()
            .and_then(|p| p.canonical_url.clone())
            .filter(|u| u.starts_with("https://"));

        out.push(Track {
            id: TrackRef::new(ProviderId::Local, AccountId::local_default(), opaque_id),
            title: if tr.title.trim().is_empty() {
                "Unbenannter Titel".to_string()
            } else {
                tr.title.clone()
            },
            artist,
            album,
            album_artist: None,
            track_number: Some((idx + 1) as u32),
            disc_number: None,
            duration_ms: tr.duration_ms.unwrap_or(0),
            year: None,
            genre: None,
            artwork: ArtworkRef::None,
            codec: Some("IMPORT".to_string()),
            sample_rate_hz: None,
            bitrate_kbps: None,
            external_url,
            attribution: None,
            replay_gain_db: None,
        });
    };

    for pl in &export.playlists {
        for (idx, tr) in pl.tracks.iter().enumerate() {
            push_track(&pl.name, idx, tr);
        }
    }
    if include_liked_opt_in {
        for (idx, tr) in export.liked_tracks.iter().enumerate() {
            push_track("Liked Songs (Imported Copy)", idx, tr);
        }
    }
    out
}

/// Builds the honest, compile-time edition-isolated capability manifests using `transfer-provider-api`.
///
/// Edition Isolation Invariant:
/// - `edition-core`: ZERO commercial provider strings.
/// - `edition-youtube-proposal`: ZERO Spotify strings.
/// - `spotify-standalone` / `edition-spotify-proposal`: ZERO YouTube strings.
pub fn build_edition_capability_manifests() -> Vec<TransferCapabilityManifest> {
    #[allow(unused_mut)]
    let mut manifests = vec![TransferCapabilityManifest {
        provider: ProviderKind::Local,
        display_name: "Offline File Portability (JSON / CSV / M3U8 / Takeout)".to_string(),
        api_surface: "100% Local Native Rust (transfer-core + transfer-formats + Android SAF)"
            .to_string(),
        policy_references: vec![
            "ZeroLog Local-First Portability (Zero External Servers, Zero Caps)".to_string(),
        ],
        capabilities: vec![
            CapabilityEntry {
                direction: TransferDirection::Write,
                data_type: TransferDataType::Playlists,
                status: CapabilityStatus::Pass,
                required_scopes: vec![],
                quota_cost_notes: "0 API units · Unlimited tracks · Atomic temp+sync+rename"
                    .to_string(),
                policy_notes: "Sofort in allen Editionen verfügbar (JSON lossless, OWASP formula-safe CSV, M3U8)."
                    .to_string(),
                limitations: vec![],
            },
            CapabilityEntry {
                direction: TransferDirection::Read,
                data_type: TransferDataType::TakeoutArchive,
                status: CapabilityStatus::Pass,
                required_scopes: vec![],
                quota_cost_notes: "0 API units · 64 MiB SAF Limit · ZIP-slip & zip-bomb geschützt"
                    .to_string(),
                policy_notes: "Reiner Metadaten-Import; extrahiert niemals Audio- oder Videodateien."
                    .to_string(),
                limitations: vec![],
            },
        ],
        max_write_batch_size: 100_000,
        supports_snapshot_id: false,
        daily_quota_units: None,
    }];

    #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
    {
        manifests.push(TransferCapabilityManifest {
            provider: ProviderKind::Spotify,
            display_name: "Spotify Transfer-Vorschau (Feb 2026 /items Contract)".to_string(),
            api_surface: "/v1/me/playlists, /v1/playlists/{id}/items, /v1/me/library".to_string(),
            policy_references: vec![
                "Spotify Developer Policy III.5 / III.9 / III.11 / III.14".to_string(),
                "Gate G4 / T5: Schriftliche Freigabe & Extended Quota erforderlich".to_string(),
            ],
            capabilities: vec![
                CapabilityEntry {
                    direction: TransferDirection::Read,
                    data_type: TransferDataType::PlaylistItems,
                    status: CapabilityStatus::Blocked,
                    required_scopes: vec![
                        "playlist-read-private".to_string(),
                        "user-library-read".to_string(),
                    ],
                    quota_cost_notes: "GET /v1/playlists/{id}/items (nur eigene/kollaborative Playlists).".to_string(),
                    policy_notes: "Gate G4 / T5 BLOCKED: Keine unautorisierten Live-Writes bis schriftliche Freigabe vorliegt.".to_string(),
                    limitations: vec!["Nur Offline-Dry-Run bis Gate G4 / T5 freigegeben ist.".to_string()],
                },
                CapabilityEntry {
                    direction: TransferDirection::Write,
                    data_type: TransferDataType::PlaylistItems,
                    status: CapabilityStatus::Blocked,
                    required_scopes: vec!["playlist-modify-private".to_string()],
                    quota_cost_notes: "POST /v1/playlists/{id}/items (<= 100 URIs/Batch, privat als Standard).".to_string(),
                    policy_notes: "Gate G4 / T5 BLOCKED: Schreib-Scope erst nach schriftlicher Provider-Genehmigung.".to_string(),
                    limitations: vec!["Keine Live-Cloud-Schreibzugriffe aktiv.".to_string()],
                },
            ],
            max_write_batch_size: 100,
            supports_snapshot_id: true,
            daily_quota_units: None,
        });
    }

    #[cfg(feature = "provider-youtube")]
    {
        manifests.push(TransferCapabilityManifest {
            provider: ProviderKind::YouTubeMusic,
            display_name: "YouTube Data API v3 Transfer-Vorschau (50-Unit Writes)".to_string(),
            api_surface: "YouTube Data API v3 (playlists.insert, playlistItems.insert, search.list)"
                .to_string(),
            policy_references: vec![
                "Google OAuth Verification & YouTube API Services Audit (Gate G4 / T5)".to_string(),
                "Google Data Portability API (EU/EEA Export-Only)".to_string(),
            ],
            capabilities: vec![CapabilityEntry {
                direction: TransferDirection::Write,
                data_type: TransferDataType::PlaylistItems,
                status: CapabilityStatus::Blocked,
                required_scopes: vec!["https://www.googleapis.com/auth/youtube".to_string()],
                quota_cost_notes:
                    "10.000 Units/Tag · 50 Units/Insert (~196/Tag) · 100 Units/search.list (~65/Tag)."
                        .to_string(),
                policy_notes:
                    "Gate G4 / T5 BLOCKED: Google OAuth-Verifikation, YouTube API Audit & Quota-Freigabe erforderlich."
                        .to_string(),
                limitations: vec![
                    "Keine Live-Cloud-Schreibzugriffe aktiv; nur Offline-Dry-Run.".to_string(),
                ],
            }],
            max_write_batch_size: 1,
            supports_snapshot_id: false,
            daily_quota_units: Some(10_000),
        });
    }

    manifests
}

/// Computes an honest, compile-time edition-isolated Dry-Run summary (zero network calls).
pub fn build_edition_dry_run_summary(track_count: usize, requires_search: bool) -> String {
    #[cfg(not(feature = "provider-youtube"))]
    let _ = requires_search;

    let n = track_count.max(1) as u64;
    let mut lines = Vec::new();
    lines.push(format!(
        "Dry-Run Plan für {n} Titel (WriteMode::CreatePrivate · Nicht-Destruktiv · 0 Netzwerkanfragen):"
    ));

    #[cfg(not(any(
        feature = "provider-youtube",
        feature = "provider-spotify-gated",
        feature = "provider-spotify-live"
    )))]
    {
        lines.push(
            "• Core Edition: Ausschliesslich 100% lokale/offline Portabilität (JSON, Formula-Safe CSV, M3U8, Takeout-Archiv). Keine kommerziellen Cloud-Provider einkompiliert."
                .to_string(),
        );
    }

    #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
    {
        let batches = n.div_ceil(100);
        lines.push(format!(
            "• Spotify (/v1/playlists/{{id}}/items): {batches} Schreib-Batches (<= 100 URIs/Batch). Status: GATE G4/T5 BLOCKED (schriftliche Freigabe & Extended Quota erforderlich — keine Live-Writes)."
        ));
    }

    #[cfg(feature = "provider-youtube")]
    {
        let daily_limit: u64 = 10_000;
        let safety_reserve: u64 = 200;
        let usable_daily = daily_limit - safety_reserve;
        let create_units = 50;
        let insert_units = n.saturating_mul(50);
        let search_units = if requires_search {
            n.saturating_mul(100)
        } else {
            0
        };
        let total_units = create_units + insert_units + search_units;
        let est_days = total_units.div_ceil(usable_daily);
        lines.push(format!(
            "• YouTube Data API v3 Quota: {total_units} Units gesamt (Create=50, Insert={insert_units}, Search={search_units}) -> ~{est_days} Tag(e) bei {usable_daily} nutzbaren Units/Tag. Status: GATE G4/T5 BLOCKED (Audit & OAuth-Verifikation erforderlich — keine Live-Writes)."
        ));
    }

    lines.join("\n")
}

// ============================================================================
// Mobile Touch Sheet Renderer (4-Inset Safe, >= 48 dp Targets, 100k Virtualized)
// ============================================================================

#[allow(clippy::too_many_arguments)]
pub fn render_transfer_sheet(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    p: LookPalette,
    scale: f32,
    screen: Rect,
    insets: SafeInsets,
) {
    // Strictly lazy allocation ONLY when the sheet is open
    let _ = app.ensure_transfer_ui();

    let active_track_count = app.workspace_tracks().len();
    let active_playlist_count = app.workspace_playlists().len();
    let local_track_count = app.local_tracks.len();

    let mut close_sheet = false;
    let mut do_saf_export = false;
    let mut do_direct_export = false;
    let mut do_load_path = false;
    let mut do_match_preview = false;
    let mut do_apply_import = false;
    let mut do_safety_backup_json = false;
    let mut do_export_unresolved: Option<bool> = None;

    // Scrim
    egui::Area::new(Id::new("mobile_transfer_scrim"))
        .order(Order::Foreground)
        .fixed_pos(screen.left_top())
        .show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(r, CornerRadius::ZERO, p.scrim);
            if resp.clicked() {
                close_sheet = true;
            }
        });

    let max_sheet_h = (screen.height() - insets.top - 12.0).max(240.0);
    let sheet_h = (screen.height() * 0.92).min(840.0).min(max_sheet_h);
    let usable_w = (screen.width() - insets.left - insets.right).max(260.0);
    let sheet_w = usable_w.min(680.0);
    let sheet_left = screen.left() + insets.left + (usable_w - sheet_w) * 0.5;
    let sheet_rect = Rect::from_min_max(
        pos2(sheet_left, screen.bottom() - sheet_h),
        pos2(sheet_left + sheet_w, screen.bottom()),
    );

    let area_resp = egui::Area::new(Id::new("mobile_transfer_sheet"))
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
                let inner_w = (w - 32.0).max(220.0);

                // Grab handle
                let (hr, _) = ui.allocate_exact_size(vec2(w, 14.0), Sense::hover());
                ui.painter().rect_filled(
                    Rect::from_center_size(hr.center(), vec2(36.0, 4.0)),
                    CornerRadius::same(2),
                    p.border,
                );

                // Pinned header with explicit 48x48 Close button
                ui.horizontal(|ui| {
                    ui.allocate_exact_size(vec2(16.0, MIN_TOUCH_TARGET_DP), Sense::hover());
                    let title_w = (w - 80.0).max(120.0);
                    let (tr, _) =
                        ui.allocate_exact_size(vec2(title_w, MIN_TOUCH_TARGET_DP), Sense::hover());
                    paint_single_line_ellipsis(
                        ui.painter(),
                        pos2(tr.left(), tr.center().y - 11.0 * scale.min(1.2)),
                        title_w,
                        "Import / Export",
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
                        "Import / Export schließen",
                        p.focus_ring,
                    )
                    .clicked()
                    {
                        close_sheet = true;
                    }
                });

                // Pinned 3-tab strip (horizontally scrollable for narrow 380 dp screens)
                if let Some(tb) = app.transfer_ui.as_mut() {
                    ScrollArea::horizontal()
                        .id_salt("mobile_transfer_tabs")
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
                                for tab in [
                                    TransferModeTab::ExportLocal,
                                    TransferModeTab::ImportLocal,
                                    TransferModeTab::ProviderPreview,
                                ] {
                                    if filter_chip(
                                        ui,
                                        tab.label(),
                                        tb.mode_tab == tab,
                                        ChipStyle::SolidPill,
                                        p,
                                        scale,
                                    )
                                    .clicked()
                                    {
                                        tb.mode_tab = tab;
                                    }
                                    ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                                }
                                ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                            });
                        });
                    vspace(ui, 6.0);

                    // Feedback banners (pinned above body)
                    render_transfer_banners(tb, ui, p, scale, inner_w);

                    let remaining_h = (sheet_rect.bottom() - ui.cursor().top() - insets.bottom - 8.0)
                        .max(120.0);

                    match tb.mode_tab {
                        TransferModeTab::ExportLocal => {
                            ScrollArea::vertical()
                                .id_salt("mobile_transfer_export_scroll")
                                .max_height(remaining_h)
                                .scroll_bar_visibility(
                                    egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                                )
                                .show(ui, |ui| {
                                    render_export_tab(
                                        tb,
                                        ui,
                                        p,
                                        scale,
                                        inner_w,
                                        active_track_count,
                                        active_playlist_count,
                                        &mut do_saf_export,
                                        &mut do_direct_export,
                                    );
                                    vspace(ui, 16.0);
                                });
                        }
                        TransferModeTab::ImportLocal => {
                            // Dedicated layout: NEVER nests show_rows inside an outer ScrollArea!
                            render_import_tab(
                                tb,
                                ui,
                                p,
                                scale,
                                inner_w,
                                remaining_h,
                                local_track_count,
                                &mut do_load_path,
                                &mut do_match_preview,
                                &mut do_apply_import,
                                &mut do_export_unresolved,
                            );
                        }
                        TransferModeTab::ProviderPreview => {
                            ScrollArea::vertical()
                                .id_salt("mobile_transfer_provider_scroll")
                                .max_height(remaining_h)
                                .scroll_bar_visibility(
                                    egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                                )
                                .show(ui, |ui| {
                                    render_provider_preview_tab(tb, ui, p, scale, inner_w);
                                    vspace(ui, 16.0);
                                });
                        }
                    }
                }
            });
        });
    ctx.move_to_top(area_resp.response.layer_id);

    // 2-step destructive `WriteMode::Replace` confirmation modal (always on top of sheet)
    let show_replace_modal = app
        .transfer_ui
        .as_ref()
        .is_some_and(|tb| tb.replace_confirm_modal_open);
    if show_replace_modal {
        render_replace_confirmation_modal(
            app,
            ctx,
            p,
            scale,
            screen,
            insets,
            local_track_count,
            &mut do_safety_backup_json,
            &mut do_apply_import,
        );
    }

    if close_sheet {
        app.transfer_sheet_open = false;
    }

    // Execute deferred actions cleanly with full `&mut MobileMusicApp` access
    if do_safety_backup_json {
        let export_doc = build_library_export_from_app(app);
        let backup_path = app
            .effective_data_dir()
            .join("exports")
            .join("zerolog-pre-replace-safety-backup.zerolog-playlist.json");
        let mut bytes = Vec::new();
        let res = music_offline::vault::ensure_export_allowed(&backup_path)
            .map_err(|e| format!("{e}"))
            .and_then(|()| {
                write_json(&mut bytes, &export_doc, true).map_err(|e| format!("{e}"))
            })
            .and_then(|()| {
                atomic_write_file(
                    &backup_path,
                    &bytes,
                    &AtomicWriteOptions {
                        overwrite_confirmed: true,
                        unix_mode: Some(0o600),
                    },
                )
                .map_err(|e| format!("{e}"))
            });
        match res {
            Ok(()) => {
                if let Some(tb) = app.transfer_ui.as_mut() {
                    tb.replace_safety_backup_done = true;
                    tb.status_message = Some(format!(
                        "JSON Sicherheits-Backup erstellt ({} Bytes).",
                        bytes.len()
                    ));
                    tb.error_message = None;
                }
                app.notify("JSON Sicherheits-Backup gespeichert.");
            }
            Err(e) => {
                if let Some(tb) = app.transfer_ui.as_mut() {
                    tb.error_message = Some(format!("Sicherheits-Backup fehlgeschlagen: {e}"));
                }
            }
        }
    }

    if do_saf_export {
        let export_doc = build_library_export_from_app(app);
        let res = app
            .ensure_transfer_ui()
            .stage_and_launch_saf_export(&export_doc);
        match res {
            Ok(true) => app.notify("Android Dateien Speicher-Dialog geöffnet…"),
            Ok(false) => app.notify("Metadaten-Export im App-Exportordner gespeichert."),
            Err(err) => {
                app.ensure_transfer_ui().error_message = Some(err.clone());
                app.notify(err);
            }
        }
    }

    if do_direct_export {
        let export_doc = build_library_export_from_app(app);
        let res = app.ensure_transfer_ui().execute_local_export(&export_doc);
        match res {
            Ok(rep) => app.notify(format!("{} ({} Titel)", rep.summary_title, rep.total_items)),
            Err(err) => {
                app.ensure_transfer_ui().error_message = Some(err.clone());
                app.notify(err);
            }
        }
    }

    if do_load_path {
        let path = app
            .transfer_ui
            .as_ref()
            .map(|tb| PathBuf::from(tb.import_path_input.trim()))
            .unwrap_or_default();
        let res = app.ensure_transfer_ui().load_import_from_path(&path);
        if let Err(err) = res {
            app.ensure_transfer_ui().error_message = Some(err.clone());
            app.notify(err);
        }
    }

    if do_match_preview {
        let catalog = app.local_tracks.clone();
        app.ensure_transfer_ui().run_local_match_preview(&catalog);
    }

    if let Some(as_csv) = do_export_unresolved {
        match app.ensure_transfer_ui().export_unresolved_items(as_csv) {
            Ok(n) => app.notify(format!("{n} ungelöste Einträge exportiert.")),
            Err(err) => app.ensure_transfer_ui().error_message = Some(err),
        }
    }

    if do_apply_import {
        apply_loaded_import_to_mobile_library(app);
    }
}

/// Applies the loaded `LibraryExport` into `app.local_tracks` and persists via `app.storage`.
pub fn apply_loaded_import_to_mobile_library(app: &mut MobileMusicApp) {
    let Some((export_doc, write_mode, replace_confirmed, deduplicate, include_liked)) =
        app.transfer_ui.as_ref().and_then(|tb| {
            tb.loaded_export.clone().map(|exp| {
                (
                    exp,
                    tb.options.write_mode,
                    tb.options.replace_confirmed,
                    tb.options.deduplicate,
                    tb.liked_songs_copy_opt_in,
                )
            })
        })
    else {
        app.ensure_transfer_ui().error_message =
            Some("Bitte zuerst eine Datei laden, bevor sie übernommen wird.".to_string());
        return;
    };

    if write_mode == WriteMode::Replace && !replace_confirmed {
        app.ensure_transfer_ui().replace_confirm_modal_open = true;
        return;
    }

    let incoming_tracks = library_export_to_local_tracks(&export_doc, include_liked);
    let total_incoming = incoming_tracks.len();
    let is_replace = write_mode == WriteMode::Replace && replace_confirmed;
    let (applied, skipped_dups) =
        app.apply_imported_local_tracks(incoming_tracks, is_replace, deduplicate);

    if let Some(tb) = app.transfer_ui.as_mut() {
        let (_, auto, review, unmatched) = tb.match_counts();
        if let Some(job) = &mut tb.active_job {
            let _ = job.transition(JobPhase::Writing);
            let _ = job.transition(JobPhase::Verifying);
            let _ = job.transition(JobPhase::Completed);
        }
        tb.options.replace_confirmed = false;
        tb.options.write_mode = WriteMode::CreatePrivate;
        tb.replace_confirm_modal_open = false;
        tb.import_report = Some(TransferExecutionReport {
            summary_title: if is_replace {
                "Lokale Bibliothek ersetzt (Replace bestätigt)".to_string()
            } else {
                "In lokale Bibliothek übernommen (CreatePrivate)".to_string()
            },
            output_path: None,
            total_items: total_incoming,
            applied_items: applied,
            auto_matched: auto,
            needs_review: review,
            unmatched,
            skipped_duplicates: skipped_dups,
            bytes_written: None,
            warnings: tb.import_warnings.clone(),
        });
        tb.error_message = None;
        tb.status_message = Some(format!(
            "{applied} Titel in die lokale Bibliothek übernommen ({skipped_dups} Duplikate übersprungen)."
        ));
    }
    app.dismiss_welcome = true;
    app.notify(format!("{applied} Titel lokal importiert & gespeichert."));
}

fn render_transfer_banners(
    tb: &mut MobileTransferState,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    inner_w: f32,
) {
    if let Some(err) = tb.error_message.clone() {
        ui.horizontal(|ui| {
            ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
            egui::Frame::new()
                .fill(blend_color(p.surface_2, p.danger, 0.16))
                .stroke(Stroke::new(1.25_f32, p.danger))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width((inner_w - 20.0).max(160.0));
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&err)
                                .font(sfont_medium(12.5, scale))
                                .color(p.text_primary),
                        )
                        .wrap(),
                    );
                });
        });
        vspace(ui, 6.0);
    } else if let Some(msg) = tb.status_message.clone() {
        ui.horizontal(|ui| {
            ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
            egui::Frame::new()
                .fill(p.surface_2)
                .stroke(Stroke::new(1.0_f32, p.accent))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width((inner_w - 20.0).max(160.0));
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&msg)
                                .font(sfont_regular(12.5, scale))
                                .color(p.text_primary),
                        )
                        .wrap(),
                    );
                });
        });
        vspace(ui, 6.0);
    }
}

#[allow(clippy::too_many_arguments)]
fn render_export_tab(
    tb: &mut MobileTransferState,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    inner_w: f32,
    active_track_count: usize,
    active_playlist_count: usize,
    do_saf_export: &mut bool,
    do_direct_export: &mut bool,
) {
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
        ui.vertical(|ui| {
            ui.set_width(inner_w);

            ui.add(
                egui::Label::new(
                    egui::RichText::new(format!(
                        "Exportiert ausschliesslich Metadaten ({active_playlist_count} Playlists, {active_track_count} Titel) — niemals Audiodateien oder geschützte Offline-Vault-Inhalte."
                    ))
                    .font(sfont_regular(12.5, scale))
                    .color(p.text_secondary),
                )
                .wrap(),
            );
            vspace(ui, 10.0);

            ui.label(
                egui::RichText::new("Export-Format")
                    .font(sfont_semibold(13.5, scale))
                    .color(p.text_primary),
            );
            vspace(ui, 6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                for fmt in [
                    ExportFormat::JsonLossless,
                    ExportFormat::CsvFormulaSafe,
                    ExportFormat::M3u8,
                ] {
                    if filter_chip(
                        ui,
                        fmt.label(),
                        tb.export_format == fmt,
                        ChipStyle::OutlinedSurface,
                        p,
                        scale,
                    )
                    .clicked()
                    {
                        tb.set_export_format(fmt);
                    }
                }
            });

            vspace(ui, 10.0);

            match tb.export_format {
                ExportFormat::JsonLossless => {
                    if filter_chip(
                        ui,
                        if tb.export_pretty_json {
                            "Formatierung: Lesbar (Pretty JSON)"
                        } else {
                            "Formatierung: Kompakt (Minify)"
                        },
                        tb.export_pretty_json,
                        ChipStyle::OutlinedSurface,
                        p,
                        scale,
                    )
                    .clicked()
                    {
                        tb.export_pretty_json = !tb.export_pretty_json;
                    }
                }
                ExportFormat::CsvFormulaSafe => {
                    if filter_chip(
                        ui,
                        if tb.export_csv_sanitize_formulas {
                            "Formel-Schutz (OWASP + \\n/Full-Width): EIN"
                        } else {
                            "Formel-Schutz: AUS (Raw CSV — Risiko!)"
                        },
                        tb.export_csv_sanitize_formulas,
                        ChipStyle::OutlinedSurface,
                        p,
                        scale,
                    )
                    .clicked()
                    {
                        tb.export_csv_sanitize_formulas = !tb.export_csv_sanitize_formulas;
                    }
                    if !tb.export_csv_sanitize_formulas {
                        vspace(ui, 6.0);
                        egui::Frame::new()
                            .fill(blend_color(p.surface_2, p.warning, 0.16))
                            .stroke(Stroke::new(1.25_f32, p.warning))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(egui::Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(
                                            "WARNUNG: Ohne Formel-Schutz können Titel mit führendem =, +, -, @ oder Zeilenumbruch in Excel/Calc als Formel ausgeführt werden.",
                                        )
                                        .font(sfont_medium(12.0, scale))
                                        .color(p.warning),
                                    )
                                    .wrap(),
                                );
                            });
                    }
                }
                ExportFormat::M3u8 => {
                    egui::Frame::new()
                        .fill(blend_color(p.surface_2, p.warning, 0.14))
                        .stroke(Stroke::new(1.0_f32, p.warning))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(M3U_LOSSINESS_WARNING)
                                        .font(sfont_regular(12.0, scale))
                                        .color(p.text_primary),
                                )
                                .wrap(),
                            );
                        });
                }
            }

            vspace(ui, 12.0);

            // Primary SAF button
            if pill_action_button(
                ui,
                inner_w,
                52.0,
                "Speichern (Android Dateien)",
                p.accent,
                p.on_accent,
                None,
                p.focus_ring,
                scale,
            )
            .clicked()
            {
                *do_saf_export = true;
            }

            vspace(ui, 8.0);

            // Secondary 1-tap direct app-folder export
            if pill_action_button(
                ui,
                inner_w,
                48.0,
                "Direkt in App-Exportordner speichern",
                p.surface_2,
                p.text_primary,
                Some(p.border_stroke()),
                p.focus_ring,
                scale,
            )
            .clicked()
            {
                *do_direct_export = true;
            }

            vspace(ui, 8.0);
            if filter_chip(
                ui,
                if tb.export_overwrite_confirmed {
                    "Überschreiben im App-Ordner: Erlaubt"
                } else {
                    "Überschreiben im App-Ordner: Geschützt"
                },
                tb.export_overwrite_confirmed,
                ChipStyle::OutlinedSurface,
                p,
                scale,
            )
            .clicked()
            {
                tb.export_overwrite_confirmed = !tb.export_overwrite_confirmed;
            }

            if let Some(rep) = &tb.export_report {
                vspace(ui, 12.0);
                render_report_card(ui, p, scale, rep, inner_w);
            }
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn render_import_tab(
    tb: &mut MobileTransferState,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    inner_w: f32,
    remaining_h: f32,
    local_track_count: usize,
    do_load_path: &mut bool,
    do_match_preview: &mut bool,
    do_apply_import: &mut bool,
    do_export_unresolved: &mut Option<bool>,
) {
    let has_rows = !tb.preview_rows.is_empty();

    if !has_rows {
        // When no preview rows are loaded yet, show full controls in one clean ScrollArea.
        ScrollArea::vertical()
            .id_salt("mobile_transfer_import_empty_scroll")
            .max_height(remaining_h)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
                    ui.vertical(|ui| {
                        ui.set_width(inner_w);
                        render_import_source_controls(tb, ui, p, scale, inner_w, do_load_path);
                        vspace(ui, 10.0);
                        render_import_options_card(
                            tb,
                            ui,
                            p,
                            scale,
                            inner_w,
                            local_track_count,
                            do_export_unresolved,
                        );
                        if let Some(rep) = &tb.import_report {
                            vspace(ui, 10.0);
                            render_report_card(ui, p, scale, rep, inner_w);
                        }
                        vspace(ui, 16.0);
                    });
                });
            });
        return;
    }

    // Preview rows loaded: keep top bar compact and give `ScrollArea::show_rows` its own
    // dedicated bounded vertical region (NEVER nested inside another ScrollArea -> O(visible)!).
    let (total_rows, auto_n, review_n, unm_n) = tb.match_counts();

    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
        ui.vertical(|ui| {
            ui.set_width(inner_w);

            // Primary action bar
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                if small_pill_button(
                    ui,
                    "Datei wählen (SAF)",
                    p.surface_2,
                    p.text_primary,
                    Some(p.border_stroke()),
                    p.focus_ring,
                    scale,
                )
                .clicked()
                {
                    tb.launch_saf_import_picker();
                }
                if small_pill_button(
                    ui,
                    "Abgleich starten",
                    p.surface_2,
                    p.text_primary,
                    Some(p.border_stroke()),
                    p.focus_ring,
                    scale,
                )
                .clicked()
                {
                    *do_match_preview = true;
                }
                if small_pill_button(
                    ui,
                    "In lokale Bibliothek übernehmen",
                    p.accent,
                    p.on_accent,
                    None,
                    p.focus_ring,
                    scale,
                )
                .clicked()
                {
                    *do_apply_import = true;
                }
                if filter_chip(
                    ui,
                    if tb.import_options_expanded {
                        "Optionen ▲"
                    } else {
                        "Optionen ▼"
                    },
                    tb.import_options_expanded,
                    ChipStyle::OutlinedSurface,
                    p,
                    scale,
                )
                .clicked()
                {
                    tb.import_options_expanded = !tb.import_options_expanded;
                }
            });

            if tb.import_options_expanded {
                vspace(ui, 6.0);
                render_import_options_card(
                    tb,
                    ui,
                    p,
                    scale,
                    inner_w,
                    local_track_count,
                    do_export_unresolved,
                );
            }

            // Match filter strip (horizontally scrollable)
            vspace(ui, 6.0);
            ScrollArea::horizontal()
                .id_salt("mobile_transfer_match_filters")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let filters = [
                            (MatchFilter::All, format!("Alle ({total_rows})")),
                            (MatchFilter::AutoMatched, format!("Auto ({auto_n})")),
                            (MatchFilter::NeedsReview, format!("Prüfung ({review_n})")),
                            (MatchFilter::Unmatched, format!("Unmatched ({unm_n})")),
                        ];
                        for (filt, lbl) in filters {
                            if filter_chip(
                                ui,
                                &lbl,
                                tb.match_filter == filt,
                                ChipStyle::OutlinedSurface,
                                p,
                                scale,
                            )
                            .clicked()
                            {
                                tb.match_filter = filt;
                                tb.rebuild_filtered_indices();
                            }
                            ui.allocate_exact_size(vec2(6.0, 1.0), Sense::hover());
                        }
                    });
                });
        });
    });

    vspace(ui, 4.0);

    // Virtualized preview table — strictly O(visible_rows) for 100,000 tracks!
    let list_h = (ui.available_height() - 8.0).max(110.0);
    let row_h = (58.0 * scale.max(1.0)).clamp(58.0, 74.0);
    let rows_arc = Arc::clone(&tb.preview_rows);
    let filtered = &tb.filtered_indices[..];

    ScrollArea::vertical()
        .id_salt(("mobile_transfer_preview_rows", tb.match_filter as u8))
        .max_height(list_h)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show_rows(ui, row_h, filtered.len(), |ui, range| {
            for pos_idx in range {
                let Some(&row_idx) = filtered.get(pos_idx) else {
                    continue;
                };
                let Some(row) = rows_arc.get(row_idx) else {
                    continue;
                };
                let (rect, resp) =
                    ui.allocate_exact_size(vec2(inner_w + 32.0, row_h), Sense::hover());
                resp.widget_info(|| {
                    WidgetInfo::labeled(
                        WidgetType::Label,
                        true,
                        format!("{} — {} ({})", row.track.title, row.detail, row.playlist_name),
                    )
                });
                if ui.is_rect_visible(rect) {
                    let painter = ui.painter();
                    let inner_r = Rect::from_min_max(
                        pos2(rect.left() + 16.0, rect.top() + 2.0),
                        pos2(rect.right() - 16.0, rect.bottom() - 2.0),
                    );
                    painter.rect(
                        inner_r,
                        CornerRadius::same(8),
                        p.surface_1,
                        p.border_stroke(),
                        StrokeKind::Inside,
                    );
                    let (badge_txt, badge_col) = match row.match_state {
                        RowMatchState::AutoMatched => ("MATCH", p.success),
                        RowMatchState::NeedsReview => ("PRÜFEN", p.warning),
                        RowMatchState::Unmatched => ("OFFEN", p.danger),
                        RowMatchState::Loaded => ("GELADEN", p.text_muted),
                    };
                    let artist_joined = if row.track.artists.is_empty() {
                        row.playlist_name.as_str()
                    } else {
                        row.track.artists[0].as_str()
                    };
                    let text_w = (inner_r.width() - 96.0).max(90.0);
                    paint_single_line_ellipsis(
                        painter,
                        pos2(inner_r.left() + 10.0, inner_r.top() + 7.0),
                        text_w,
                        &row.track.title,
                        sfont_semibold(13.5, scale),
                        p.text_primary,
                    );
                    let sub = if let Some(dur) = row.track.duration_ms.filter(|&d| d > 0) {
                        format!(
                            "{artist_joined} · {} · {}",
                            format_duration_ms(dur),
                            row.detail
                        )
                    } else {
                        format!("{artist_joined} · {}", row.detail)
                    };
                    paint_single_line_ellipsis(
                        painter,
                        pos2(inner_r.left() + 10.0, inner_r.top() + row_h * 0.50),
                        text_w,
                        &sub,
                        sfont_regular(11.5, scale),
                        p.text_secondary,
                    );
                    painter.text(
                        pos2(inner_r.right() - 10.0, inner_r.center().y),
                        Align2::RIGHT_CENTER,
                        badge_txt,
                        sfont_mono_medium(11.5, scale),
                        badge_col,
                    );
                }
            }
        });
}

fn render_import_source_controls(
    tb: &mut MobileTransferState,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    inner_w: f32,
    do_load_path: &mut bool,
) {
    if pill_action_button(
        ui,
        inner_w,
        52.0,
        "Datei wählen (JSON / CSV / M3U8 / Takeout ZIP)",
        p.accent,
        p.on_accent,
        None,
        p.focus_ring,
        scale,
    )
    .clicked()
    {
        tb.launch_saf_import_picker();
    }

    vspace(ui, 10.0);
    ui.label(
        egui::RichText::new("Format-Erkennung")
            .font(sfont_semibold(13.0, scale))
            .color(p.text_secondary),
    );
    vspace(ui, 6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for fmt in [
            ImportFormat::Auto,
            ImportFormat::Json,
            ImportFormat::Csv,
            ImportFormat::M3u8,
            ImportFormat::Takeout,
        ] {
            if filter_chip(
                ui,
                fmt.label(),
                tb.import_format == fmt,
                ChipStyle::OutlinedSurface,
                p,
                scale,
            )
            .clicked()
            {
                tb.import_format = fmt;
            }
        }
    });

    vspace(ui, 10.0);
    ui.label(
        egui::RichText::new("Oder Dateipfad direkt angeben (100% offline)")
            .font(sfont_medium(12.0, scale))
            .color(p.text_secondary),
    );
    vspace(ui, 4.0);
    egui::Frame::new()
        .fill(p.surface_1)
        .stroke(p.border_stroke())
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(10, 10))
        .show(ui, |ui| {
            ui.set_min_height((MIN_TOUCH_TARGET_DP - 20.0).max(28.0));
            ui.add(
                TextEdit::singleline(&mut tb.import_path_input)
                    .id_salt("mobile_transfer_import_path")
                    .frame(false)
                    .font(sfont_mono(12.0, scale))
                    .text_color(p.text_primary)
                    .hint_text("/pfad/zur/playlist.json oder takeout.zip")
                    .min_size(vec2((inner_w - 24.0).max(160.0), 28.0)),
            );
        });
    vspace(ui, 8.0);
    if small_pill_button(
        ui,
        "Datei laden",
        p.surface_2,
        p.text_primary,
        Some(p.border_stroke()),
        p.focus_ring,
        scale,
    )
    .clicked()
    {
        *do_load_path = true;
    }
}

fn render_import_options_card(
    tb: &mut MobileTransferState,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    inner_w: f32,
    local_track_count: usize,
    do_export_unresolved: &mut Option<bool>,
) {
    egui::Frame::new()
        .fill(p.surface_2)
        .stroke(p.border_stroke())
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width((inner_w - 20.0).max(180.0));
            ui.label(
                egui::RichText::new(format!(
                    "Sichere Import-Optionen (Lokal aktuell: {local_track_count} Titel)"
                ))
                .font(sfont_semibold(12.5, scale))
                .color(p.text_primary),
            );
            vspace(ui, 6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                if filter_chip(
                    ui,
                    "CreatePrivate (Sicher)",
                    tb.options.write_mode == WriteMode::CreatePrivate,
                    ChipStyle::OutlinedSurface,
                    p,
                    scale,
                )
                .clicked()
                {
                    tb.options.write_mode = WriteMode::CreatePrivate;
                    tb.options.replace_confirmed = false;
                }
                if filter_chip(
                    ui,
                    "Replace (2-Step)",
                    tb.options.write_mode == WriteMode::Replace,
                    ChipStyle::OutlinedSurface,
                    p,
                    scale,
                )
                .clicked()
                {
                    tb.options.write_mode = WriteMode::Replace;
                    tb.options.replace_confirmed = false;
                    tb.replace_confirm_modal_open = true;
                }
                if filter_chip(
                    ui,
                    if tb.options.deduplicate {
                        "Duplikate entfernen: EIN"
                    } else {
                        "Duplikate behalten (Standard)"
                    },
                    tb.options.deduplicate,
                    ChipStyle::OutlinedSurface,
                    p,
                    scale,
                )
                .clicked()
                {
                    tb.options.deduplicate = !tb.options.deduplicate;
                }
                if filter_chip(
                    ui,
                    if tb.liked_songs_copy_opt_in {
                        "Liked Songs Kopie: Opt-In EIN"
                    } else {
                        "Liked Songs Kopie: AUS"
                    },
                    tb.liked_songs_copy_opt_in,
                    ChipStyle::OutlinedSurface,
                    p,
                    scale,
                )
                .clicked()
                {
                    tb.liked_songs_copy_opt_in = !tb.liked_songs_copy_opt_in;
                }
            });

            if let Some(job) = &tb.active_job {
                let phase = job.phase;
                vspace(ui, 6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    ui.label(
                        egui::RichText::new(format!("Job-Phase: {phase:?}"))
                            .font(sfont_mono(11.5, scale))
                            .color(p.text_secondary),
                    );
                    if phase != JobPhase::Paused
                        && phase != JobPhase::Completed
                        && phase != JobPhase::Cancelled
                        && small_pill_button(
                            ui,
                            "Pause",
                            p.surface_1,
                            p.text_primary,
                            Some(p.border_stroke()),
                            p.focus_ring,
                            scale,
                        )
                        .clicked()
                    {
                        tb.pause_active_job();
                    }
                    if phase == JobPhase::Paused
                        && small_pill_button(
                            ui,
                            "Fortsetzen",
                            p.accent,
                            p.on_accent,
                            None,
                            p.focus_ring,
                            scale,
                        )
                        .clicked()
                    {
                        tb.resume_active_job();
                    }
                    if phase != JobPhase::Completed
                        && phase != JobPhase::Cancelled
                        && small_pill_button(
                            ui,
                            "Abbrechen",
                            p.surface_1,
                            p.danger,
                            Some(Stroke::new(1.0_f32, p.danger)),
                            p.focus_ring,
                            scale,
                        )
                        .clicked()
                    {
                        tb.cancel_active_job();
                    }
                });
            }

            let (_, _, review_n, unm_n) = tb.match_counts();
            if review_n + unm_n > 0 {
                vspace(ui, 6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    if small_pill_button(
                        ui,
                        "Ungelöste als JSON",
                        p.surface_1,
                        p.text_primary,
                        Some(p.border_stroke()),
                        p.focus_ring,
                        scale,
                    )
                    .clicked()
                    {
                        *do_export_unresolved = Some(false);
                    }
                    if small_pill_button(
                        ui,
                        "Ungelöste als CSV",
                        p.surface_1,
                        p.text_primary,
                        Some(p.border_stroke()),
                        p.focus_ring,
                        scale,
                    )
                    .clicked()
                    {
                        *do_export_unresolved = Some(true);
                    }
                });
            }
        });
}

fn render_provider_preview_tab(
    tb: &mut MobileTransferState,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    inner_w: f32,
) {
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
        ui.vertical(|ui| {
            ui.set_width(inner_w);

            egui::Frame::new()
                .fill(blend_color(p.surface_2, p.warning, 0.14))
                .stroke(Stroke::new(1.25_f32, p.warning))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width((inner_w - 20.0).max(160.0));
                    ui.label(
                        egui::RichText::new("Gate G4 / T5: BLOCKED (Nur Dry-Run Vorschau)")
                            .font(sfont_bold(13.0, scale))
                            .color(p.warning),
                    );
                    vspace(ui, 4.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(
                                "Kommerzielle Cloud-Playlist-Schreibzugriffe bleiben bis zur schriftlichen Provider-Freigabe strikt blockiert. Alle Berechnungen laufen 100% offline ohne Netzwerkanfragen.",
                            )
                            .font(sfont_regular(12.0, scale))
                            .color(p.text_primary),
                        )
                        .wrap(),
                    );
                });

            vspace(ui, 10.0);
            ui.label(
                egui::RichText::new("Dry-Run Umfang (Titelanzahl)")
                    .font(sfont_semibold(13.0, scale))
                    .color(p.text_secondary),
            );
            vspace(ui, 6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for preset in [100usize, 1_000, 10_000] {
                    let lbl = format!("{preset} Titel");
                    if filter_chip(
                        ui,
                        &lbl,
                        tb.dry_run_track_count == preset,
                        ChipStyle::OutlinedSurface,
                        p,
                        scale,
                    )
                    .clicked()
                    {
                        tb.dry_run_track_count = preset;
                    }
                }
                if filter_chip(
                    ui,
                    if tb.dry_run_requires_search {
                        "Mit Titel-Suche"
                    } else {
                        "Nur ID-Insert"
                    },
                    tb.dry_run_requires_search,
                    ChipStyle::OutlinedSurface,
                    p,
                    scale,
                )
                .clicked()
                {
                    tb.dry_run_requires_search = !tb.dry_run_requires_search;
                }
            });

            vspace(ui, 10.0);
            if pill_action_button(
                ui,
                inner_w,
                48.0,
                "Offline Dry-Run berechnen",
                p.accent,
                p.on_accent,
                None,
                p.focus_ring,
                scale,
            )
            .clicked()
            {
                tb.run_provider_dry_run();
            }

            if let Some(summary) = &tb.dry_run_summary {
                vspace(ui, 10.0);
                egui::Frame::new()
                    .fill(p.surface_2)
                    .stroke(Stroke::new(1.0_f32, p.accent))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width((inner_w - 20.0).max(160.0));
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(summary)
                                    .font(sfont_mono(11.5, scale))
                                    .color(p.text_primary),
                            )
                            .wrap(),
                        );
                    });
            }

            vspace(ui, 12.0);
            ui.label(
                egui::RichText::new("Transfer Capability Manifest (Edition-Isoliert)")
                    .font(sfont_semibold(13.5, scale))
                    .color(p.text_primary),
            );
            vspace(ui, 6.0);

            for manifest in build_edition_capability_manifests() {
                egui::Frame::new()
                    .fill(p.surface_2)
                    .stroke(p.border_stroke())
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width((inner_w - 20.0).max(160.0));
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&manifest.display_name)
                                    .font(sfont_semibold(13.0, scale))
                                    .color(p.text_primary),
                            )
                            .wrap(),
                        );
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&manifest.api_surface)
                                    .font(sfont_mono(11.5, scale))
                                    .color(p.text_muted),
                            )
                            .wrap(),
                        );
                        vspace(ui, 4.0);
                        for cap in &manifest.capabilities {
                            let (badge, col) = match cap.status {
                                CapabilityStatus::Pass => ("PASS", p.success),
                                CapabilityStatus::Partial => ("PARTIAL", p.warning),
                                CapabilityStatus::Blocked => ("BLOCKED (G4/T5)", p.danger),
                                CapabilityStatus::NotImplemented => ("NOT IMPL", p.danger),
                            };
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(format!(
                                        "[{badge}] {:?} {:?}: {}",
                                        cap.direction, cap.data_type, cap.quota_cost_notes
                                    ))
                                    .font(sfont_mono(11.5, scale))
                                    .color(col),
                                )
                                .wrap(),
                            );
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&cap.policy_notes)
                                        .font(sfont_regular(12.0, scale))
                                        .color(p.text_secondary),
                                )
                                .wrap(),
                            );
                            vspace(ui, 4.0);
                        }
                    });
                vspace(ui, 8.0);
            }
        });
    });
}

fn render_report_card(
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    rep: &TransferExecutionReport,
    w: f32,
) {
    egui::Frame::new()
        .fill(p.surface_2)
        .stroke(Stroke::new(1.0_f32, p.success))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width((w - 20.0).max(160.0));
            ui.label(
                egui::RichText::new(&rep.summary_title)
                    .font(sfont_semibold(13.0, scale))
                    .color(p.success),
            );
            ui.add(
                egui::Label::new(
                    egui::RichText::new(format!(
                        "Gesamt: {} · Übernommen: {} · Auto: {} · Prüfung: {} · Unmatched: {} · Duplikate: {}",
                        rep.total_items,
                        rep.applied_items,
                        rep.auto_matched,
                        rep.needs_review,
                        rep.unmatched,
                        rep.skipped_duplicates
                    ))
                    .font(sfont_mono(11.5, scale))
                    .color(p.text_primary),
                )
                .wrap(),
            );
            if let Some(path) = &rep.output_path {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(format!(
                            "Ziel: {path}{}",
                            rep.bytes_written
                                .map(|b| format!(" ({b} Bytes)"))
                                .unwrap_or_default()
                        ))
                        .font(sfont_mono(11.5, scale))
                        .color(p.text_secondary),
                    )
                    .wrap(),
                );
            }
            for warn in &rep.warnings {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(format!("Hinweis: {warn}"))
                            .font(sfont_regular(11.5, scale))
                            .color(p.warning),
                    )
                    .wrap(),
                );
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn render_replace_confirmation_modal(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    p: LookPalette,
    scale: f32,
    screen: Rect,
    insets: SafeInsets,
    existing_local_count: usize,
    do_safety_backup_json: &mut bool,
    do_apply_import: &mut bool,
) {
    let usable_w = (screen.width() - insets.left - insets.right - 24.0).max(240.0);
    let mw = usable_w.min(440.0);
    let mh = (screen.height() - insets.top - insets.bottom - 32.0)
        .clamp(220.0, 340.0);
    let card_rect = Rect::from_center_size(screen.center(), vec2(mw, mh));

    let Some(tb) = app.transfer_ui.as_mut() else {
        return;
    };

    let area_resp = egui::Area::new(Id::new("mobile_transfer_replace_confirm"))
        .order(Order::Foreground)
        .fixed_pos(screen.left_top())
        .show(ctx, |ui| {
            let (full, scrim_resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(full, CornerRadius::ZERO, p.scrim);
            if scrim_resp.clicked() {
                if let Some(pos) = scrim_resp.interact_pointer_pos() {
                    if !card_rect.contains(pos) {
                        tb.replace_confirm_modal_open = false;
                        tb.options.write_mode = WriteMode::CreatePrivate;
                        tb.options.replace_confirmed = false;
                    }
                }
            }

            ui.painter().rect(
                card_rect,
                CornerRadius::same(16),
                p.sheet_bg,
                Stroke::new(1.5_f32, p.danger),
                StrokeKind::Inside,
            );

            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(card_rect.shrink(14.0)), |ui| {
                ScrollArea::vertical()
                    .id_salt("mobile_replace_confirm_scroll")
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new("2-Step Bestätigung: Replace")
                                .font(sfont_bold(16.0, scale))
                                .color(p.danger),
                        );
                        vspace(ui, 8.0);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(format!(
                                    "ACHTUNG: WriteMode::Replace ersetzt {existing_local_count} aktuell gespeicherte lokale Titel durch {} importierte Titel. Standard ist CreatePrivate (nicht-destruktiv).",
                                    tb.preview_rows.len()
                                ))
                                .font(sfont_regular(12.5, scale))
                                .color(p.text_primary),
                            )
                            .wrap(),
                        );
                        vspace(ui, 12.0);
                        if small_pill_button(
                            ui,
                            if tb.replace_safety_backup_done {
                                "1. JSON Sicherheits-Backup erstellt ✓"
                            } else {
                                "1. JSON Sicherheits-Backup zuerst erstellen"
                            },
                            p.surface_2,
                            if tb.replace_safety_backup_done {
                                p.success
                            } else {
                                p.text_primary
                            },
                            Some(p.border_stroke()),
                            p.focus_ring,
                            scale,
                        )
                        .clicked()
                        {
                            *do_safety_backup_json = true;
                        }
                        vspace(ui, 10.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                            if small_pill_button(
                                ui,
                                "Abbrechen (CreatePrivate)",
                                p.surface_2,
                                p.text_primary,
                                Some(p.border_stroke()),
                                p.focus_ring,
                                scale,
                            )
                            .clicked()
                            {
                                tb.replace_confirm_modal_open = false;
                                tb.options.write_mode = WriteMode::CreatePrivate;
                                tb.options.replace_confirmed = false;
                            }
                            if small_pill_button(
                                ui,
                                "2. Replace bestätigen",
                                p.danger,
                                Color32::WHITE,
                                None,
                                p.focus_ring,
                                scale,
                            )
                            .clicked()
                            {
                                tb.options.replace_confirmed = true;
                                tb.replace_confirm_modal_open = false;
                                if !tb.preview_rows.is_empty() {
                                    *do_apply_import = true;
                                }
                            }
                        });
                    });
            });
        });
    ctx.move_to_top(area_resp.response.layer_id);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "nmp-mobile-transfer-test-{label}-{}-{nanos}",
            std::process::id()
        ));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn mobile_transfer_defaults_enforce_safe_non_destructive_posture() {
        let dir = temp_dir("defaults");
        let tb = MobileTransferState::new(&dir);
        assert_eq!(tb.options.write_mode, WriteMode::CreatePrivate);
        assert!(!tb.options.replace_confirmed);
        assert!(!tb.options.deduplicate);
        assert!(tb.export_csv_sanitize_formulas);
        assert!(!tb.export_overwrite_confirmed);
        assert!(!tb.liked_songs_copy_opt_in);
        assert!(!tb.is_saf_pending());
        assert!(tb.active_job.is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_and_import_roundtrip_json_formula_safe_csv_and_m3u8() {
        let dir = temp_dir("roundtrip");
        let mut tb = MobileTransferState::new(&dir);

        let mut exp = LibraryExport::new(ExportSource::new(ProviderKind::Local, "mobile_test"));
        let mut pl = TransferPlaylist::new("Swiss Mobile Mix");
        pl.tracks.push(
            TransferTrack::new("=HYPERLINK(\"http://evil\",\"Song\")", vec!["Artist A".into()])
                .with_album("Album 1")
                .with_duration_ms(205_000)
                .with_provider_ref(
                    ProviderTrackRef::new(ProviderKind::Local, "/music/a.flac")
                        .with_canonical_url("/music/a.flac"),
                )
                .with_occurrence_index(0),
        );
        pl.tracks.push(
            TransferTrack::new("Alpine Dawn", vec!["Artist B".into()])
                .with_album("Album 2")
                .with_duration_ms(190_000)
                .with_provider_ref(
                    ProviderTrackRef::new(ProviderKind::Local, "/music/b.flac")
                        .with_canonical_url("/music/b.flac"),
                )
                .with_occurrence_index(1),
        );
        exp.playlists.push(pl);

        // 1. JSON lossless roundtrip + overwrite protection
        tb.set_export_format(ExportFormat::JsonLossless);
        let json_rep = tb.execute_local_export(&exp).expect("JSON export");
        assert_eq!(json_rep.total_items, 2);
        let json_path = PathBuf::from(tb.export_path_input.clone());
        assert!(tb.execute_local_export(&exp).is_err());

        tb.import_format = ImportFormat::Auto;
        assert_eq!(tb.load_import_from_path(&json_path).expect("JSON import"), 2);

        // 2. Formula-safe CSV export neutralizes leading '='
        tb.set_export_format(ExportFormat::CsvFormulaSafe);
        let csv_rep = tb.execute_local_export(&exp).expect("CSV export");
        assert_eq!(csv_rep.total_items, 2);
        let csv_path = PathBuf::from(tb.export_path_input.clone());
        let raw_csv = fs::read_to_string(&csv_path).expect("read csv");
        assert!(
            raw_csv.contains("'=HYPERLINK"),
            "CSV export MUST neutralize leading '=' formula injection: {raw_csv}"
        );
        assert_eq!(tb.load_import_from_path(&csv_path).expect("CSV import"), 2);

        // 3. M3U8 export emits lossiness warning and re-imports cleanly
        tb.set_export_format(ExportFormat::M3u8);
        let m3u_rep = tb.execute_local_export(&exp).expect("M3U8 export");
        assert!(!m3u_rep.warnings.is_empty());
        let m3u_path = PathBuf::from(tb.export_path_input.clone());
        assert_eq!(tb.load_import_from_path(&m3u_path).expect("M3U8 import"), 2);

        // 4. Deterministic matching against local catalog
        let local_catalog = library_export_to_local_tracks(&exp, false);
        assert_eq!(local_catalog.len(), 2);
        tb.run_local_match_preview(&local_catalog);
        let (tot, auto, rev, unm) = tb.match_counts();
        assert_eq!(tot, 2);
        assert!(auto >= 1, "expected deterministic match hits, got auto={auto} rev={rev} unm={unm}");

        // 5. Pause / Resume / Cancel TransferJob controls
        tb.pause_active_job();
        assert_eq!(tb.active_job.as_ref().unwrap().phase, JobPhase::Paused);
        tb.resume_active_job();
        assert_eq!(tb.active_job.as_ref().unwrap().phase, JobPhase::Matching);
        tb.cancel_active_job();
        assert_eq!(tb.active_job.as_ref().unwrap().phase, JobPhase::Cancelled);

        // 6. Unresolved export against empty catalog
        tb.run_local_match_preview(&[]);
        assert_eq!(tb.match_counts(), (2, 0, 0, 2));
        assert_eq!(tb.export_unresolved_items(false).expect("unresolved json"), 2);
        assert_eq!(tb.export_unresolved_items(true).expect("unresolved csv"), 2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn mobile_transfer_blocks_protected_offline_vault_export_and_import() {
        let dir = temp_dir("vault_guard");
        let vault_dir = dir.join(music_offline::VAULT_DIR_NAME);
        fs::create_dir_all(&vault_dir).unwrap();
        fs::write(vault_dir.join(music_offline::VAULT_NO_EXPORT_MARKER), b"no-export").unwrap();
        let zlof_file = vault_dir.join("protected.zlof");
        fs::write(&zlof_file, b"ZLOF").unwrap();

        let mut tb = MobileTransferState::new(&dir);
        let mut exp = LibraryExport::new(ExportSource::new(ProviderKind::Local, "vault_guard"));
        exp.playlists.push(TransferPlaylist::new("Safe"));

        tb.export_path_input = vault_dir.join("leak.json").display().to_string();
        assert!(tb.execute_local_export(&exp).is_err());

        tb.export_path_input = dir.join("audio.zlof").display().to_string();
        assert!(tb.execute_local_export(&exp).is_err());

        assert!(tb.load_import_from_path(&zlof_file).is_err());
        assert!(tb.load_import_from_path(&vault_dir).is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn provider_preview_enforces_strict_compile_time_edition_isolation() {
        let manifests = build_edition_capability_manifests();
        let summary = build_edition_dry_run_summary(500, true).to_ascii_lowercase();
        let manifest_text = manifests
            .iter()
            .map(|m| format!("{} {}", m.display_name, m.api_surface))
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_lowercase();
        assert!(!manifest_text.is_empty());

        #[cfg(feature = "edition-core")]
        {
            assert_eq!(manifests.len(), 1);
            assert!(!summary.contains("spotify"));
            assert!(!summary.contains("youtube"));
            assert!(!manifest_text.contains("spotify"));
            assert!(!manifest_text.contains("youtube"));
        }

        #[cfg(feature = "edition-youtube-proposal")]
        {
            assert!(!summary.contains("spotify"));
            assert!(!manifest_text.contains("spotify"));
            assert!(summary.contains("youtube"));
        }

        #[cfg(feature = "spotify-standalone")]
        {
            assert!(!summary.contains("youtube"));
            assert!(!manifest_text.contains("youtube"));
            assert!(summary.contains("spotify"));
        }

        #[cfg(feature = "multi-service")]
        {
            assert!(summary.contains("spotify"));
            assert!(summary.contains("youtube"));
            assert!(summary.contains("blocked"));
        }
    }

    #[test]
    fn lazy_none_startup_and_apply_import_persists_to_local_tracks_and_storage() {
        let dir = temp_dir("apply_persist");
        let mut app = MobileMusicApp::new(Some(dir.clone()));
        assert!(
            app.transfer_ui.is_none(),
            "transfer_ui MUST be lazily initialized to None at cold start (0 ms delta)"
        );

        let mut exp = LibraryExport::new(ExportSource::new(ProviderKind::Local, "import_test"));
        let mut pl = TransferPlaylist::new("Imported Favorites");
        pl.tracks.push(
            TransferTrack::new("Rhone Express", vec!["Helvetia".into()])
                .with_album("Alps")
                .with_duration_ms(215_000),
        );
        exp.playlists.push(pl);

        let json_path = dir.join("sample.zerolog-playlist.json");
        let mut bytes = Vec::new();
        write_json(&mut bytes, &exp, true).unwrap();
        fs::write(&json_path, bytes).unwrap();

        assert_eq!(
            app.ensure_transfer_ui()
                .load_import_from_path(&json_path)
                .expect("load import"),
            1
        );
        apply_loaded_import_to_mobile_library(&mut app);
        assert_eq!(app.local_tracks.len(), 1);
        assert_eq!(app.local_tracks[0].title, "Rhone Express");

        // Fresh instance restores persisted imported track from SQLite storage
        let app2 = MobileMusicApp::new(Some(dir.clone()));
        assert_eq!(app2.local_tracks.len(), 1);
        assert_eq!(app2.local_tracks[0].title, "Rhone Express");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn saf_import_cleans_staged_file_on_both_ok_and_err_and_csv_sniffer_is_bounded() {
        let dir = temp_dir("saf_cleanup");
        let stage_dir = dir.join("transfer_import");
        fs::create_dir_all(&stage_dir).unwrap();

        let mut tb = MobileTransferState::new(&dir);

        // 1. Malformed staged file MUST still be deleted on Err
        let bad_file = stage_dir.join("malformed.json");
        fs::write(&bad_file, b"{not valid json!!!").unwrap();
        assert!(bad_file.exists());
        tb.handle_saf_import_picked(&bad_file.display().to_string(), &[]);
        assert!(tb.error_message.is_some());
        assert!(
            !bad_file.exists(),
            "staged SAF import temp file MUST be deleted even on Err"
        );

        // 2. Valid staged file MUST be deleted on Ok and cached match_counts updated in O(1)
        let mut exp = LibraryExport::new(ExportSource::new(ProviderKind::Local, "ok_test"));
        let mut pl = TransferPlaylist::new("Cleanup Test");
        pl.tracks
            .push(TransferTrack::new("Matterhorn", vec!["Swiss".into()]));
        exp.playlists.push(pl);
        let ok_file = stage_dir.join("valid.zerolog-playlist.json");
        let mut bytes = Vec::new();
        write_json(&mut bytes, &exp, false).unwrap();
        fs::write(&ok_file, bytes).unwrap();
        tb.handle_saf_import_picked(&ok_file.display().to_string(), &[]);
        assert!(tb.error_message.is_none());
        assert!(
            !ok_file.exists(),
            "staged SAF import temp file MUST be deleted on Ok"
        );
        assert_eq!(tb.match_counts(), (1, 0, 0, 1));

        // 3. Bounded CSV format sniffer detects Takeout vs regular CSV using only first <= 4096 bytes
        let takeout_csv = dir.join("takeout_pl.csv");
        fs::write(
            &takeout_csv,
            "Video ID,Playlist Video Creation Timestamp\nabc12345678,2026-01-01T00:00:00Z\n",
        )
        .unwrap();
        assert_eq!(detect_import_format(&takeout_csv), ImportFormat::Takeout);

        let regular_csv = dir.join("regular_pl.csv");
        fs::write(&regular_csv, "playlist,title,artists,album\nMix,Song,Art,Alb\n").unwrap();
        assert_eq!(detect_import_format(&regular_csv), ImportFormat::Csv);

        let _ = fs::remove_dir_all(&dir);
    }
}
