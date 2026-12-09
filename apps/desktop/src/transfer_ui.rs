//! Native Import & Export Workbench — Council-Approved Split-Pane Swiss Console.
//!
//! Honors `docs/transfer/COUNCIL.md` invariants:
//! - Strictly lazily allocated (`Option<Box<TransferWorkbenchState>> = None` at boot -> 0 ms delta).
//! - Mounted directly inside `CentralPanel` (never nested inside a modal `ScrollArea`) so
//!   `ScrollArea::vertical().show_rows(...)` virtualizes 100,000-track previews in `< 1 ms`.
//! - Safe non-destructive defaults: `WriteMode::CreatePrivate`, `deduplicate: false`,
//!   CSV formula-injection neutralization ON by default, unchecked Liked Songs opt-in,
//!   and a separate 2-step `Order::Foreground` confirmation modal for `WriteMode::Replace`
//!   with 1-click JSON safety backup.
//! - Zero unauthorized live cloud writes: Provider Transfer runs strictly in honest
//!   Preview / Dry-Run mode disclosing Gate G4/T5 status and real provider quota/endpoint math.
//! - Compile-time edition isolation: `edition-core` contains ZERO commercial provider strings.
//! - Full AccessKit `WidgetInfo` semantics, `2 dp` focus rings, and zero third-party assets.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, Id, Order, Rect, ScrollArea,
    Sense, Stroke, StrokeKind, TextEdit, Ui, WidgetInfo, WidgetType,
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

use crate::app::NativeMusicPlayerApp;
use crate::theme::{
    blend_color, font_bold, font_medium, font_mono, font_mono_medium, font_regular, font_semibold,
    LookPalette,
};
use crate::widgets::{
    circle_icon_button, filter_chip, paint_focus_ring, paint_icon, paint_single_line_ellipsis,
    small_pill_button, vspace, ChipStyle, Icon,
};

const WORKBENCH_COMPACT_BREAKPOINT: f32 = 760.0;
const MAX_QUICK_BROWSE_FILES: usize = 50;

/// Safe metadata entry for a local transfer file discovered by Quick-Browse shallow scan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetectedImportFile {
    pub path: PathBuf,
    pub file_name: String,
    pub source_label: &'static str,
    pub format_badge: &'static str,
    pub size_bytes: u64,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TransferModeTab {
    ExportLocal,
    ImportLocal,
    ProviderPreview,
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
            Self::Takeout => "Google Takeout",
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

/// Lazily initialized state for the Native Import & Export Workbench (`None` at startup!).
pub struct TransferWorkbenchState {
    pub mode_tab: TransferModeTab,

    // Export Local File state
    pub export_format: ExportFormat,
    pub export_path_input: String,
    pub export_pretty_json: bool,
    pub export_csv_sanitize_formulas: bool,
    pub export_overwrite_confirmed: bool,
    pub export_report: Option<TransferExecutionReport>,

    // Import File / Google Takeout state
    pub import_format: ImportFormat,
    pub import_path_input: String,
    pub loaded_export: Option<LibraryExport>,
    pub preview_rows: Arc<Vec<TransferPreviewRow>>,
    pub match_filter: MatchFilter,
    pub filtered_indices: Vec<usize>,
    pub import_warnings: Vec<String>,
    pub unresolved_export_path: String,
    pub detected_import_files: Vec<DetectedImportFile>,
    detected_files_scanned: bool,
    pub quick_browse_expanded: bool,
    export_filename_seq: u32,

    // TransferJob & Safe Write Options
    pub options: TransferOptions,
    pub liked_songs_copy_opt_in: bool,
    pub replace_confirm_modal_open: bool,
    pub replace_safety_backup_done: bool,
    pub active_job: Option<TransferJob>,
    pub import_report: Option<TransferExecutionReport>,

    // Provider Transfer (Preview / Dry-Run) state
    pub dry_run_track_count: usize,
    pub dry_run_requires_search: bool,
    pub dry_run_summary: Option<String>,

    // Diagnostics / feedback banner inside workbench
    pub status_message: Option<String>,
    pub error_message: Option<String>,
    exports_dir: PathBuf,
    journals_dir: PathBuf,
}

impl TransferWorkbenchState {
    pub fn new(data_dir: &Path) -> Self {
        let exports_dir = data_dir.join("exports");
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
            import_format: ImportFormat::Auto,
            import_path_input: String::new(),
            loaded_export: None,
            preview_rows: Arc::new(Vec::new()),
            match_filter: MatchFilter::All,
            filtered_indices: Vec::new(),
            import_warnings: Vec::new(),
            unresolved_export_path: default_unresolved,
            detected_import_files: Vec::new(),
            detected_files_scanned: false,
            quick_browse_expanded: true,
            export_filename_seq: 0,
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
            journals_dir,
        }
    }

    pub fn set_export_format(&mut self, fmt: ExportFormat) {
        if self.export_format != fmt {
            self.export_format = fmt;
            let file_name = format!("zerolog-library.{}", fmt.extension());
            self.export_path_input = self.exports_dir.join(file_name).display().to_string();
        }
    }

    /// Generates a fresh, non-colliding UTC timestamped export filename inside `self.exports_dir`
    /// so repeated exports never collide with safe overwrite protection.
    pub fn generate_timestamped_export_path(&mut self) -> String {
        let stamp = format_utc_compact_timestamp(SystemTime::now());
        let ext = self.export_format.extension();
        let current = self.export_path_input.trim().to_string();
        let mut candidate = self
            .exports_dir
            .join(format!("zerolog-library-{stamp}.{ext}"));
        while candidate.exists() || candidate.display().to_string() == current {
            self.export_filename_seq = self.export_filename_seq.saturating_add(1);
            candidate = self.exports_dir.join(format!(
                "zerolog-library-{stamp}-{}.{ext}",
                self.export_filename_seq
            ));
        }
        let next = candidate.display().to_string();
        self.export_path_input = next.clone();
        self.error_message = None;
        self.status_message = Some(format!(
            "Neuer eindeutiger Export-Dateiname gesetzt: {}",
            candidate
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(&next)
        ));
        next
    }

    /// Handles a file dropped onto the Transfer Workbench window: validates vault exclusion and
    /// extension, switches to Import, populates `import_path_input`, and loads it offline immediately.
    pub fn handle_dropped_file_path(&mut self, path: &Path) -> Result<usize, String> {
        music_offline::vault::ensure_export_allowed(path).map_err(|e| {
            format!("Drag & Drop aus geschütztem Offline-Vault blockiert (Compliance/Sicherheit): {e}")
        })?;
        if !path.is_dir() && !is_supported_import_extension(path) {
            return Err(format!(
                "Nicht unterstütztes Dateiformat für Drag & Drop: {} (erlaubt: .json, .csv, .m3u, .m3u8, .zip oder Takeout-Ordner).",
                path.file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("unbekannt")
            ));
        }
        self.mode_tab = TransferModeTab::ImportLocal;
        self.import_format = ImportFormat::Auto;
        self.import_path_input = path.display().to_string();
        let count = self.load_import_from_path(path)?;
        self.quick_browse_expanded = false;
        self.status_message = Some(format!(
            "Drag & Drop: {count} Titel aus {} geladen (100% offline, 0 Netzwerkanfragen).",
            path.display()
        ));
        Ok(count)
    }

    /// Ensures the shallow Quick-Browse file list has been populated at least once (0 Hz idle).
    pub fn ensure_quick_browse_scanned(&mut self) {
        if !self.detected_files_scanned {
            self.refresh_quick_browse_files();
        }
    }

    /// Runs a safe non-recursive shallow scan of `exports_dir` + standard user
    /// `Downloads` / `Desktop` / `Music` directories (max 50 files; skips symlinks & vault paths).
    pub fn refresh_quick_browse_files(&mut self) {
        let dirs = default_quick_browse_dirs(&self.exports_dir);
        self.detected_import_files = scan_quick_browse_dirs(&dirs, MAX_QUICK_BROWSE_FILES);
        self.detected_files_scanned = true;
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
        let mut auto = 0usize;
        let mut review = 0usize;
        let mut unmatched = 0usize;
        for row in self.preview_rows.iter() {
            match row.match_state {
                RowMatchState::AutoMatched => auto += 1,
                RowMatchState::NeedsReview => review += 1,
                RowMatchState::Unmatched => unmatched += 1,
                RowMatchState::Loaded => {}
            }
        }
        (self.preview_rows.len(), auto, review, unmatched)
    }

    /// Exports `export` using the configured format (`JSON` / formula-safe `CSV` / `M3U8`)
    /// via `atomic_write_file` (temp -> sync_all -> rename; refuses silent overwrite).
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

        let mut bytes = Vec::with_capacity(64 * 1024);
        let mut warnings = Vec::new();
        let total_items = export.total_track_count();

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
        self.detected_files_scanned = false;
        self.error_message = None;
        self.status_message = Some(format!(
            "{} Titel atomar nach {} exportiert ({} Bytes).",
            total_items,
            dest.display(),
            bytes.len()
        ));
        Ok(report)
    }

    /// Parses a user-supplied JSON, CSV, M3U8, or Google Takeout ZIP/CSV/directory offline.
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
                            "Einige Takeout-Zeilen enthalten nur Video-IDs ohne Titel (Offline-Metadaten-Hydrierung optional)."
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
                    detail: "Bereit (Offline geladen)".to_string(),
                });
            }
        }
        for tr in &parsed.liked_tracks {
            rows.push(TransferPreviewRow {
                playlist_name: "Liked Songs (Opt-In)".to_string(),
                track: tr.clone(),
                match_state: RowMatchState::Loaded,
                confidence_pct: None,
                detail: "Liked Songs — nur mit explizitem Opt-In kopieren".to_string(),
            });
        }

        let total = rows.len();
        self.preview_rows = Arc::new(rows);
        self.loaded_export = Some(parsed);
        self.import_warnings = warnings;
        self.match_filter = MatchFilter::All;
        self.rebuild_filtered_indices();
        self.import_report = None;
        self.error_message = None;
        self.status_message = Some(format!(
            "{total} Titel aus {} geladen (100% offline, 0 Netzwerkanfragen).",
            path.display()
        ));

        // Create a fresh TransferJob in Reading -> Matching state using current safe options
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
                .unwrap_or("Import Job"),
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
                    next.detail = format!("Prüfung nötig ({} Kandidaten)", cands.len());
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
        self.rebuild_filtered_indices();
        self.error_message = None;
        self.status_message = Some(format!(
            "Deterministischer Abgleich fertig: {auto_count} Auto-Match, {review_count} Prüfung nötig, {unmatched_count} Unmatched (0 ML / 0 Netzwerk)."
        ));
    }

    /// Exports unresolved (`NeedsReview` + `Unmatched`) rows to JSON or CSV atomically.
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
            return Err("Keine ungelösten Einträge (Needs Review / Unmatched) zum Exportieren vorhanden.".to_string());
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
        music_offline::vault::ensure_export_allowed(&dest).map_err(|e| {
            format!("Unresolved-Export in geschützten Offline-Vault blockiert: {e}")
        })?;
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

    /// Purges any app-managed temporary transfer journal files (never deletes user exports!).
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

    pub fn pause_active_job(&mut self) {
        if let Some(job) = &mut self.active_job {
            match job.pause("Vom Benutzer pausiert") {
                Ok(()) => {
                    self.status_message = Some("Transfer-Job pausiert (Checkpoints erhalten).".to_string());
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
                    self.status_message = Some(format!("Transfer-Job fortgesetzt (Phase: {phase:?})."));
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

    /// Executes an offline Dry-Run plan for the Provider Transfer preview tab (ZERO network calls!).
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
            let _ = job.pause("Dry-Run Preview — keine Live-Schreibzugriffe (Gate G4/T5 BLOCKED)");
            self.active_job = Some(job);
        }

        let summary = build_edition_dry_run_summary(count, self.dry_run_requires_search);
        self.dry_run_summary = Some(summary);
        self.error_message = None;
        self.status_message = Some(
            "Offline Dry-Run Plan berechnet (0 Netzwerkanfragen, keine unautorisierten Live-Writes)."
                .to_string(),
        );
    }
}

fn is_supported_import_extension(path: &Path) -> bool {
    supported_import_badge(path).is_some()
}

fn supported_import_badge(path: &Path) -> Option<&'static str> {
    match path
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("json") => Some("JSON"),
        Some("csv") => Some("CSV"),
        Some("m3u" | "m3u8") => Some("M3U8"),
        Some("zip") => Some("ZIP"),
        _ => None,
    }
}

fn user_home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("USERPROFILE")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    }
}

fn default_quick_browse_dirs(exports_dir: &Path) -> Vec<(&'static str, PathBuf)> {
    let mut dirs = Vec::with_capacity(4);
    dirs.push(("ZeroLog Exports", exports_dir.to_path_buf()));
    if let Some(home) = user_home_dir() {
        for (label, env_key, fallback_sub) in [
            ("Downloads", "XDG_DOWNLOAD_DIR", "Downloads"),
            ("Desktop", "XDG_DESKTOP_DIR", "Desktop"),
            ("Music", "XDG_MUSIC_DIR", "Music"),
        ] {
            let candidate = std::env::var_os(env_key)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(fallback_sub));
            dirs.push((label, candidate));
        }
    }
    dirs
}

/// Non-recursive shallow scan capped at `max_files` matching `.json`/`.csv`/`.m3u`/`.m3u8`/`.zip`,
/// strictly skipping symlinks and any path rejected by `music_offline::vault::ensure_export_allowed`.
pub fn scan_quick_browse_dirs(
    dirs: &[(&'static str, PathBuf)],
    max_files: usize,
) -> Vec<DetectedImportFile> {
    let mut found = Vec::new();
    let mut seen_dirs = HashSet::new();
    let mut seen_files = HashSet::new();

    for (source_label, dir) in dirs {
        if found.len() >= max_files {
            break;
        }
        // Skip symlinks, non-directories, and any protected vault directory.
        let Ok(dir_meta) = fs::symlink_metadata(dir) else {
            continue;
        };
        if dir_meta.file_type().is_symlink() || !dir_meta.is_dir() {
            continue;
        }
        if music_offline::vault::ensure_export_allowed(dir).is_err() {
            continue;
        }
        let dir_key = fs::canonicalize(dir).unwrap_or_else(|_| dir.clone());
        if !seen_dirs.insert(dir_key) {
            continue;
        }

        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        let mut dir_batch = Vec::new();
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            // Strictly non-recursive and never follow symlinks.
            if ft.is_symlink() || !ft.is_file() {
                continue;
            }
            let path = entry.path();
            let Some(file_name) = path.file_name().and_then(|s| s.to_str()).map(str::to_owned)
            else {
                continue;
            };
            let lower = file_name.to_ascii_lowercase();
            if lower.starts_with('.') || lower.contains(".tmp.") || lower.contains(".part") {
                continue;
            }
            let Some(format_badge) = supported_import_badge(&path) else {
                continue;
            };
            if music_offline::vault::ensure_export_allowed(&path).is_err() {
                continue;
            }
            if !seen_files.insert(path.clone()) {
                continue;
            }
            let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
            dir_batch.push(DetectedImportFile {
                path,
                file_name,
                source_label,
                format_badge,
                size_bytes,
            });
        }
        dir_batch.sort_by(|a, b| {
            a.file_name
                .to_ascii_lowercase()
                .cmp(&b.file_name.to_ascii_lowercase())
        });
        for item in dir_batch {
            if found.len() >= max_files {
                break;
            }
            found.push(item);
        }
    }
    found
}

fn format_utc_compact_timestamp(now: SystemTime) -> String {
    let secs = now
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;

    // Howard Hinnant civil-from-days algorithm (Gregorian UTC calendar)
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(month <= 2);

    format!("{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}")
}

fn format_human_file_size(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    if bytes >= 1024 * 1024 {
        format!("{:.1} MiB", bytes as f64 / MIB)
    } else if bytes >= 1024 {
        format!("{:.1} KiB", bytes as f64 / KIB)
    } else {
        format!("{bytes} B")
    }
}

fn active_workspace_display_name(workspace: crate::connectors::ActiveWorkspace) -> &'static str {
    match workspace {
        crate::connectors::ActiveWorkspace::LocalAndRadio => "Lokal & Radio",
        #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
        crate::connectors::ActiveWorkspace::Spotify => "Spotify",
        #[cfg(feature = "provider-youtube")]
        crate::connectors::ActiveWorkspace::YouTube => "YouTube Music",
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
            use std::io::{BufRead, Read};
            if let Ok(file) = File::open(path) {
                let mut reader = BufReader::new(file.take(4096));
                let mut first = String::new();
                if reader.read_line(&mut first).is_ok() {
                    let header = first.to_ascii_lowercase();
                    if header.contains("video id") || header.contains("playlist video creation") {
                        return ImportFormat::Takeout;
                    }
                }
            }
            ImportFormat::Csv
        }
        _ => ImportFormat::Json,
    }
}

/// Converts a desktop `Track` into a minimal `TransferTrack` (zero secrets, zero stream URLs).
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

/// Builds a canonical `LibraryExport` from the currently active desktop library & playlists.
pub fn build_library_export_from_app(app: &NativeMusicPlayerApp) -> LibraryExport {
    let tracks = app.workspace_tracks_arc();
    let playlists = app.workspace_playlists_arc();
    let mut export = LibraryExport::new(ExportSource::new(
        ProviderKind::Local,
        "zerolog_desktop_local_export",
    ));

    if !playlists.is_empty() {
        for pl in playlists.iter() {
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
    }

    if !tracks.is_empty() {
        let mut main_pl = TransferPlaylist::new("ZeroLog Library");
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

/// Converts a parsed `LibraryExport` into local desktop `Track` records for local playback/browsing.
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
        let album = tr
            .album
            .clone()
            .unwrap_or_else(|| pl_name.to_string());
        let opaque_id = tr
            .provider_ref
            .as_ref()
            .map(|p| p.id.clone())
            .filter(|s| !s.trim().is_empty())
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

/// Builds the honest edition-isolated capability manifests using `transfer-provider-api`.
pub fn build_edition_capability_manifests() -> Vec<TransferCapabilityManifest> {
    #[allow(unused_mut)]
    let mut manifests = vec![TransferCapabilityManifest {
        provider: ProviderKind::Local,
        display_name: "Offline File Portability (JSON / CSV / M3U8 / Takeout)".to_string(),
        api_surface: "100% Local Native Rust (transfer-core + transfer-formats)".to_string(),
        policy_references: vec![
            "ZeroLog Local-First Portability (Zero External Servers, Zero Caps)".to_string(),
        ],
        capabilities: vec![
            CapabilityEntry {
                direction: TransferDirection::Write,
                data_type: TransferDataType::Playlists,
                status: CapabilityStatus::Pass,
                required_scopes: vec![],
                quota_cost_notes: "0 API units · Unlimited tracks · Atomic temp+sync+rename".to_string(),
                policy_notes: "Available immediately in all editions (JSON lossless, OWASP formula-safe CSV, M3U8)."
                    .to_string(),
                limitations: vec![],
            },
            CapabilityEntry {
                direction: TransferDirection::Read,
                data_type: TransferDataType::TakeoutArchive,
                status: CapabilityStatus::Pass,
                required_scopes: vec![],
                quota_cost_notes: "0 API units · Hardened ZIP-slip / symlink / zip-bomb guards".to_string(),
                policy_notes: "Metadata-only archive extraction; never extracts audio/video binaries."
                    .to_string(),
                limitations: vec![],
            },
        ],
        max_write_batch_size: 100_000,
        supports_snapshot_id: false,
        daily_quota_units: None,
    }];

    #[cfg(all(
        not(feature = "edition-core"),
        any(
            feature = "provider-spotify-gated",
            feature = "provider-spotify-live",
            feature = "transfer-cloud"
        )
    ))]
    {
        #[cfg(feature = "transfer-cloud")]
        {
            manifests.push(transfer_spotify::spotify_capability_manifest(
                transfer_spotify::SpotifyQuotaMode::PolicyBlockedMultiService,
            ));
        }
        #[cfg(not(feature = "transfer-cloud"))]
        {
            manifests.push(TransferCapabilityManifest {
                provider: ProviderKind::Spotify,
                display_name: "Spotify Transfer-Only Preview (Feb 2026 /items Contract)".to_string(),
                api_surface: "/v1/me/playlists, /v1/playlists/{id}/items, /v1/me/library".to_string(),
                policy_references: vec![
                    "Spotify Developer Policy III.5 / III.9 / III.11 / III.14".to_string(),
                    "Gate G4 / T5: Written Permission & Extended Quota Required".to_string(),
                ],
                capabilities: vec![
                    CapabilityEntry {
                        direction: TransferDirection::Read,
                        data_type: TransferDataType::PlaylistItems,
                        status: CapabilityStatus::Blocked,
                        required_scopes: vec![
                            "playlist-read-private".to_string(),
                            "playlist-read-collaborative".to_string(),
                        ],
                        quota_cost_notes: "GET /v1/playlists/{id}/items (owner/collaborator only; non-owned editorial playlists are Read-Restricted).".to_string(),
                        policy_notes: "Gate G4 / T5 BLOCKED: Dev Mode capped at 5 allowlisted users; Extended Quota requires 250k MAU / written clearance.".to_string(),
                        limitations: vec![
                            "Never executes unauthorized live API writes while Gate G4 / T5 is BLOCKED.".to_string(),
                        ],
                    },
                    CapabilityEntry {
                        direction: TransferDirection::Write,
                        data_type: TransferDataType::PlaylistItems,
                        status: CapabilityStatus::Blocked,
                        required_scopes: vec!["playlist-modify-private".to_string()],
                        quota_cost_notes: "POST /v1/playlists/{id}/items (<= 100 URIs/batch, private default, snapshot_id reconciliation).".to_string(),
                        policy_notes: "Just-in-time write scope in isolated transfer:spotify:* namespace or RAM-only session.".to_string(),
                        limitations: vec!["Dry-run preview only until Gate G4 / T5 passes.".to_string()],
                    },
                ],
                max_write_batch_size: 100,
                supports_snapshot_id: true,
                daily_quota_units: None,
            });
        }
    }

    #[cfg(all(
        not(feature = "edition-core"),
        any(feature = "provider-youtube", feature = "transfer-cloud")
    ))]
    {
        manifests.push(TransferCapabilityManifest {
            provider: ProviderKind::YouTubeMusic,
            display_name: "YouTube Data API v3 Transfer-Only Preview (50-Unit Writes)".to_string(),
            api_surface: "YouTube Data API v3 (playlists.insert, playlistItems.insert, search.list)".to_string(),
            policy_references: vec![
                "Google OAuth Verification & YouTube API Services Audit (Gate G4 / T5)".to_string(),
                "Google Data Portability API (EU/EEA export-only, enrollment-gated)".to_string(),
            ],
            capabilities: vec![
                CapabilityEntry {
                    direction: TransferDirection::Write,
                    data_type: TransferDataType::PlaylistItems,
                    status: CapabilityStatus::Blocked,
                    required_scopes: vec!["https://www.googleapis.com/auth/youtube".to_string()],
                    quota_cost_notes: "10,000 default units/day · 50 units/insert (~196 inserts/day) · 100 units/search.list (~65 search+inserts/day).".to_string(),
                    policy_notes: "Gate G4 / T5 BLOCKED: Requires Google OAuth verification, YouTube API Audit, and quota extension.".to_string(),
                    limitations: vec![
                        "Multi-day checkpoint/resume required for large libraries; zero unauthorized live writes.".to_string(),
                    ],
                },
            ],
            max_write_batch_size: 1,
            supports_snapshot_id: false,
            daily_quota_units: Some(10_000),
        });
    }

    manifests
}

/// Computes an honest, edition-isolated dry-run cost & compliance projection (zero network calls).
pub fn build_edition_dry_run_summary(track_count: usize, requires_search: bool) -> String {
    #[cfg(not(any(feature = "provider-youtube", feature = "transfer-cloud")))]
    let _ = requires_search;
    let n = track_count.max(1) as u64;
    let mut lines = Vec::new();
    lines.push(format!(
        "Dry-Run Plan für {n} Titel (WriteMode::CreatePrivate · Non-Destructive · 0 Netzwerkanfragen):"
    ));

    #[cfg(feature = "edition-core")]
    {
        lines.push(
            "• Core Edition: Ausschliesslich 100% lokale/offline Portabilität (JSON, Formula-Safe CSV, M3U8, Takeout-Archiv). Keine Cloud-Provider-Adapter einkompiliert."
                .to_string(),
        );
    }

    #[cfg(all(
        not(feature = "edition-core"),
        any(
            feature = "provider-spotify-gated",
            feature = "provider-spotify-live",
            feature = "transfer-cloud"
        )
    ))]
    {
        let batches = n.div_ceil(100);
        lines.push(format!(
            "• Spotify (Feb 2026 /v1/playlists/{{id}}/items): {batches} Schreib-Batches (<= 100 URIs/Batch), Scope +playlist-modify-private (Just-in-Time). Status: GATE G4/T5 BLOCKED (Dev Mode 5-User-Cap / Extended Quota erforderlich — keine Live-Writes ausgeführt)."
        ));
    }

    #[cfg(all(
        not(feature = "edition-core"),
        any(feature = "provider-youtube", feature = "transfer-cloud")
    ))]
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
        let max_insert_only = usable_daily / 50;
        let max_with_search = usable_daily / 150;
        lines.push(format!(
            "• YouTube Data API v3 Quota: {total_units} Units gesamt (Playlist=50, Insert={insert_units} @ 50/Track, Search={search_units} @ 100/Track) -> ~{est_days} Tag(e) bei {usable_daily} nutzbaren Units/Tag (max ~{max_insert_only} Inserts/Tag ohne Suche, ~{max_with_search}/Tag mit Suche). Status: GATE G4/T5 BLOCKED (Google OAuth-Verifikation & YouTube API Audit erforderlich — keine Live-Writes ausgeführt)."
        ));
    }

    lines.join("\n")
}

/// Renders the Council-approved Split-Pane Swiss Console Transfer Workbench directly in `CentralPanel`.
pub fn render_transfer_workbench(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    ctx: &egui::Context,
    p: LookPalette,
    w: f32,
) {
    // Ensure lazy allocation happens strictly here (never at boot!).
    let _ = app.ensure_transfer_workbench();

    // Handle drag-and-drop file import (.json, .csv, .m3u8, .zip Takeout) whenever workbench is open
    let (dropped_files, has_hovered_files) =
        ctx.input(|i| (i.raw.dropped_files.clone(), !i.raw.hovered_files.is_empty()));
    let mut dropped_notice: Option<String> = None;
    if let Some(wb) = app.transfer_workbench.as_mut() {
        for dropped in dropped_files {
            if let Some(path) = dropped.path {
                match wb.handle_dropped_file_path(&path) {
                    Ok(count) => {
                        dropped_notice =
                            Some(format!("Drag & Drop: {count} Titel offline geladen."));
                    }
                    Err(err) => {
                        wb.error_message = Some(err);
                    }
                }
                break;
            }
        }
    }
    if let Some(msg) = dropped_notice {
        app.notify(msg);
    }

    // Snapshot active library metadata without holding `&mut app.transfer_workbench` across borrows
    let active_workspace_name = active_workspace_display_name(app.workspace);
    let active_track_count = app.workspace_tracks_arc().len();
    let active_playlist_count = app.workspace_playlists_arc().len();
    let local_track_count = app.local_tracks.len();

    let mut do_export_now = false;
    let mut do_safety_backup_json = false;
    let mut do_match_preview = false;
    let mut do_apply_import = false;
    let mut do_export_unresolved: Option<bool> = None;

    let compact = w < WORKBENCH_COMPACT_BREAKPOINT;

    // Header row
    ui.horizontal_wrapped(|ui| {
        ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
        ui.label(
            egui::RichText::new("Import & Export Workbench")
                .font(font_bold(if compact { 17.0 } else { 21.0 }))
                .color(p.text_primary),
        );
        ui.allocate_exact_size(vec2(10.0, 1.0), Sense::hover());
        ui.label(
            egui::RichText::new("100% Lokal · Zero Caps · Zero Telemetry")
                .font(font_mono(11.0))
                .color(p.accent_text),
        );
    });
    vspace(ui, 8.0);

    // Inline workbench status / error banners + Drag & Drop hover cue
    if has_hovered_files {
        let bw = (w - 32.0).max(240.0);
        ui.horizontal(|ui| {
            ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
            egui::Frame::NONE
                .fill(blend_color(p.surface_2, p.accent, 0.18))
                .stroke(Stroke::new(1.5_f32, p.accent))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(bw - 24.0);
                    ui.label(
                        egui::RichText::new(
                            "Datei hier ablegen zum sofortigen Offline-Import (.json, .csv, .m3u8 oder Google Takeout .zip)",
                        )
                        .font(font_semibold(13.0))
                        .color(p.text_primary),
                    );
                });
        });
        vspace(ui, 8.0);
    }
    if let Some(wb) = app.transfer_workbench.as_mut() {
        render_workbench_banners(wb, ui, p, w);
    }

    if compact {
        // Compact breakpoint (< 760 dp, e.g. 1024x600 @ 200% -> 512x300 dp):
        // Collapse left rail into a compact wrapped top strip with zero horizontal clipping!
        if let Some(wb) = app.transfer_workbench.as_mut() {
            render_mode_tabs_compact(wb, ui, p);
        }
        vspace(ui, 8.0);
        if let Some(wb) = app.transfer_workbench.as_mut() {
            render_main_stage(
                wb,
                ui,
                p,
                (w - 24.0).max(240.0),
                active_workspace_name,
                active_track_count,
                active_playlist_count,
                local_track_count,
                &mut do_export_now,
                &mut do_match_preview,
                &mut do_apply_import,
                &mut do_export_unresolved,
            );
        }
    } else {
        // Full Split-Pane Swiss Console (236 dp left rail + fluid right stage)
        let avail_h = ui.available_height().max(260.0);
        let rail_w = 236.0;
        let stage_w = (w - rail_w - 36.0).max(360.0);

        ui.horizontal_top(|ui| {
            ui.allocate_exact_size(vec2(14.0, 1.0), Sense::hover());
            egui::Frame::NONE
                .fill(p.surface_2)
                .stroke(Stroke::new(1.0_f32, p.border))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::symmetric(12, 12))
                .show(ui, |ui| {
                    ui.set_width(rail_w - 24.0);
                    ui.set_min_height((avail_h - 28.0).max(220.0));
                    if let Some(wb) = app.transfer_workbench.as_mut() {
                        render_left_rail(wb, ui, p, rail_w - 24.0);
                    }
                });

            ui.allocate_exact_size(vec2(12.0, 1.0), Sense::hover());

            ui.vertical(|ui| {
                ui.set_width(stage_w);
                if let Some(wb) = app.transfer_workbench.as_mut() {
                    render_main_stage(
                        wb,
                        ui,
                        p,
                        stage_w,
                        active_workspace_name,
                        active_track_count,
                        active_playlist_count,
                        local_track_count,
                        &mut do_export_now,
                        &mut do_match_preview,
                        &mut do_apply_import,
                        &mut do_export_unresolved,
                    );
                }
            });
        });
    }

    // Separate 2-step confirmation modal for destructive `WriteMode::Replace`
    let show_replace_modal = app
        .transfer_workbench
        .as_ref()
        .is_some_and(|wb| wb.replace_confirm_modal_open);
    if show_replace_modal {
        render_replace_confirmation_modal(
            app,
            ctx,
            p,
            local_track_count,
            &mut do_safety_backup_json,
            &mut do_apply_import,
        );
    }

    // Execute deferred actions cleanly with full `&mut NativeMusicPlayerApp` access
    if do_safety_backup_json {
        let export_doc = build_library_export_from_app(app);
        let backup_path = app
            .data_dir()
            .join("exports")
            .join("zerolog-pre-replace-safety-backup.zerolog-playlist.json");
        let mut bytes = Vec::new();
        match write_json(&mut bytes, &export_doc, true).and_then(|()| {
            atomic_write_file(
                &backup_path,
                &bytes,
                &AtomicWriteOptions {
                    overwrite_confirmed: true,
                    unix_mode: Some(0o600),
                },
            )
        }) {
            Ok(()) => {
                if let Some(wb) = app.transfer_workbench.as_mut() {
                    wb.replace_safety_backup_done = true;
                    wb.error_message = None;
                    wb.status_message = Some(format!(
                        "Sicherheits-Backup (JSON) gespeichert: {}",
                        backup_path.display()
                    ));
                }
                app.notify("JSON Sicherheits-Backup erstellt.");
            }
            Err(err) => {
                if let Some(wb) = app.transfer_workbench.as_mut() {
                    wb.error_message = Some(format!("Sicherheits-Backup fehlgeschlagen: {err}"));
                }
            }
        }
    }

    if do_export_now {
        let export_doc = build_library_export_from_app(app);
        let res = {
            let wb = app.ensure_transfer_workbench();
            wb.execute_local_export(&export_doc)
        };
        match res {
            Ok(rep) => app.notify(format!(
                "Export fertig: {} Titel gespeichert.",
                rep.total_items
            )),
            Err(err) => {
                if let Some(wb) = app.transfer_workbench.as_mut() {
                    wb.error_message = Some(err);
                }
            }
        }
    }

    if do_match_preview {
        let catalog = Arc::clone(&app.local_tracks);
        if let Some(wb) = app.transfer_workbench.as_mut() {
            wb.run_local_match_preview(&catalog);
        }
    }

    if do_apply_import {
        apply_loaded_import_to_app(app);
    }

    if let Some(as_csv) = do_export_unresolved {
        let res = {
            let wb = app.ensure_transfer_workbench();
            wb.export_unresolved_items(as_csv)
        };
        match res {
            Ok(n) => app.notify(format!("{n} ungelöste Einträge exportiert.")),
            Err(err) => {
                if let Some(wb) = app.transfer_workbench.as_mut() {
                    wb.error_message = Some(err);
                }
            }
        }
    }
}

fn apply_loaded_import_to_app(app: &mut NativeMusicPlayerApp) {
    let (write_mode, replace_confirmed, deduplicate, include_liked, export_opt) = {
        let Some(wb) = app.transfer_workbench.as_mut() else {
            return;
        };
        if wb.options.write_mode == WriteMode::Replace && !wb.options.replace_confirmed {
            wb.replace_confirm_modal_open = true;
            return;
        }
        (
            wb.options.write_mode,
            wb.options.replace_confirmed,
            wb.options.deduplicate,
            wb.liked_songs_copy_opt_in,
            wb.loaded_export.clone(),
        )
    };

    let Some(export_doc) = export_opt else {
        if let Some(wb) = app.transfer_workbench.as_mut() {
            wb.error_message = Some("Keine geladenen Import-Daten vorhanden.".to_string());
        }
        return;
    };

    let is_replace = write_mode == WriteMode::Replace && replace_confirmed;
    let incoming_tracks = library_export_to_local_tracks(&export_doc, include_liked);
    let total = incoming_tracks.len();
    let (applied, skipped_dups) =
        app.apply_imported_local_tracks(incoming_tracks, is_replace, deduplicate);

    if let Some(wb) = app.transfer_workbench.as_mut() {
        let (_, auto_matched, needs_review, unmatched) = wb.match_counts();
        if let Some(job) = &mut wb.active_job {
            let _ = job.transition(JobPhase::Writing);
            let _ = job.transition(JobPhase::Verifying);
            let _ = job.transition(JobPhase::Completed);
        }
        wb.options.replace_confirmed = false;
        wb.replace_confirm_modal_open = false;
        wb.import_report = Some(TransferExecutionReport {
            summary_title: format!("Lokaler Import abgeschlossen ({write_mode:?})"),
            output_path: None,
            total_items: total,
            applied_items: applied,
            auto_matched,
            needs_review,
            unmatched,
            skipped_duplicates: skipped_dups,
            bytes_written: None,
            warnings: wb.import_warnings.clone(),
        });
        wb.error_message = None;
        wb.status_message = Some(format!(
            "{applied} von {total} Titeln in die lokale Bibliothek übernommen ({skipped_dups} Duplikate übersprungen)."
        ));
    }
    app.notify(format!("{applied} Titel lokal importiert."));
}

fn render_workbench_banners(
    wb: &mut TransferWorkbenchState,
    ui: &mut Ui,
    p: LookPalette,
    w: f32,
) {
    let bw = (w - 32.0).max(240.0);
    if let Some(err) = wb.error_message.clone() {
        ui.horizontal(|ui| {
            ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
            egui::Frame::NONE
                .fill(p.danger_bg)
                .stroke(Stroke::new(1.0_f32, p.danger))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(bw - 24.0);
                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                        paint_icon(ui.painter(), ir.center(), 15.0, Icon::Alert, p.danger);
                        ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&err)
                                    .font(font_medium(12.5))
                                    .color(p.text_primary),
                            )
                            .wrap(),
                        );
                    });
                });
        });
        vspace(ui, 8.0);
    } else if let Some(msg) = wb.status_message.clone() {
        ui.horizontal(|ui| {
            ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
            egui::Frame::NONE
                .fill(p.surface_2)
                .stroke(Stroke::new(1.0_f32, p.accent))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(bw - 24.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&msg)
                                .font(font_medium(12.5))
                                .color(p.text_primary),
                        )
                        .wrap(),
                    );
                });
        });
        vspace(ui, 8.0);
    }
}

fn render_mode_tabs_compact(wb: &mut TransferWorkbenchState, ui: &mut Ui, p: LookPalette) {
    ui.horizontal_wrapped(|ui| {
        ui.allocate_exact_size(vec2(12.0, 1.0), Sense::hover());
        for (tab, lbl) in [
            (TransferModeTab::ExportLocal, "Export"),
            (TransferModeTab::ImportLocal, "Import / Takeout"),
            (TransferModeTab::ProviderPreview, "Provider Dry-Run"),
        ] {
            if filter_chip(ui, lbl, wb.mode_tab == tab, ChipStyle::SolidPill, &p).clicked() {
                wb.mode_tab = tab;
            }
            ui.allocate_exact_size(vec2(6.0, 1.0), Sense::hover());
        }
    });
}

fn render_left_rail(wb: &mut TransferWorkbenchState, ui: &mut Ui, p: LookPalette, w: f32) {
    ui.label(
        egui::RichText::new("MODUS")
            .font(font_mono_medium(11.0))
            .color(p.text_muted),
    );
    vspace(ui, 8.0);

    for (tab, title, sub) in [
        (
            TransferModeTab::ExportLocal,
            "Export Local File",
            "JSON · CSV · M3U8",
        ),
        (
            TransferModeTab::ImportLocal,
            "Import / Takeout",
            "JSON · CSV · M3U8 · ZIP",
        ),
        (
            TransferModeTab::ProviderPreview,
            "Provider Transfer",
            "Preview / Dry-Run (G4/T5)",
        ),
    ] {
        let active = wb.mode_tab == tab;
        let (r, resp) = ui.allocate_exact_size(vec2(w, 48.0), Sense::click());
        resp.widget_info(|| {
            WidgetInfo::selected(WidgetType::SelectableLabel, true, active, title)
        });
        let bg = if active {
            blend_color(p.surface_2, p.accent, 0.22)
        } else if resp.hovered() {
            p.surface_3
        } else {
            p.surface_1
        };
        let stroke = if active {
            Stroke::new(1.5_f32, p.accent)
        } else {
            Stroke::new(1.0_f32, p.border)
        };
        ui.painter()
            .rect(r, CornerRadius::same(8), bg, stroke, StrokeKind::Inside);
        paint_single_line_ellipsis(
            ui.painter(),
            pos2(r.left() + 10.0, r.top() + 8.0),
            w - 20.0,
            title,
            if active { font_semibold(13.0) } else { font_medium(13.0) },
            p.text_primary,
        );
        paint_single_line_ellipsis(
            ui.painter(),
            pos2(r.left() + 10.0, r.top() + 26.0),
            w - 20.0,
            sub,
            font_mono(10.5),
            if active { p.accent_text } else { p.text_muted },
        );
        if resp.has_focus() {
            paint_focus_ring(ui.painter(), r, 8, p.focus_ring);
        }
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            wb.mode_tab = tab;
        }
        vspace(ui, 6.0);
    }

    vspace(ui, 10.0);
    ui.label(
        egui::RichText::new("SICHERHEITS-STANDARDS")
            .font(font_mono_medium(11.0))
            .color(p.text_muted),
    );
    vspace(ui, 6.0);
    let mode_lbl = match wb.options.write_mode {
        WriteMode::CreatePrivate => "Create Private (Standard)",
        WriteMode::Merge => "Merge / Append",
        WriteMode::NewCopy => "New Copy",
        WriteMode::Replace => "Replace (2-Step Guard!)",
    };
    ui.add(
        egui::Label::new(
            egui::RichText::new(format!(
                "• WriteMode: {mode_lbl}\n• Deduplizierung: {}\n• CSV Formel-Schutz: {}\n• Tokens in Journals: 0",
                if wb.options.deduplicate { "Ein (Opt-In)" } else { "Aus (Duplikate behalten)" },
                if wb.export_csv_sanitize_formulas { "Ein (OWASP)" } else { "Aus (Raw CSV!)" },
            ))
            .font(font_regular(11.5))
            .color(p.text_secondary),
        )
        .wrap(),
    );

    vspace(ui, 12.0);
    ui.label(
        egui::RichText::new("JOB-STEUERUNG & JOURNALS")
            .font(font_mono_medium(11.0))
            .color(p.text_muted),
    );
    vspace(ui, 6.0);
    if let Some(job) = &wb.active_job {
        ui.label(
            egui::RichText::new(format!("Phase: {:?}", job.phase))
                .font(font_mono_medium(12.0))
                .color(p.accent_text),
        );
        ui.label(
            egui::RichText::new(format!("Einträge: {}", job.items.len()))
                .font(font_mono(11.0))
                .color(p.text_secondary),
        );
        vspace(ui, 6.0);
        let phase = job.phase;
        ui.horizontal_wrapped(|ui| {
            if matches!(
                phase,
                JobPhase::Reading | JobPhase::Matching | JobPhase::Writing | JobPhase::Verifying
            ) && small_pill_button(
                ui,
                "Pause",
                p.surface_1,
                p.text_primary,
                Some(Stroke::new(1.0_f32, p.border)),
                p.focus_ring,
            )
            .clicked()
            {
                wb.pause_active_job();
            }
            if matches!(phase, JobPhase::Paused | JobPhase::AwaitingQuota)
                && small_pill_button(
                    ui,
                    "Fortsetzen",
                    p.accent,
                    p.on_accent,
                    None,
                    p.focus_ring,
                )
                .clicked()
            {
                wb.resume_active_job();
            }
            if !phase.is_terminal() {
                ui.allocate_exact_size(vec2(6.0, 1.0), Sense::hover());
                if small_pill_button(
                    ui,
                    "Abbrechen",
                    p.danger_bg,
                    p.danger,
                    Some(Stroke::new(1.0_f32, p.danger)),
                    p.focus_ring,
                )
                .clicked()
                {
                    wb.cancel_active_job();
                }
            }
        });
    } else {
        ui.label(
            egui::RichText::new("Kein aktiver Transfer-Job (0 Hz Idle).")
                .font(font_regular(11.5))
                .color(p.text_muted),
        );
    }

    vspace(ui, 10.0);
    if small_pill_button(
        ui,
        "Temp-Journale leeren",
        p.surface_1,
        p.text_secondary,
        Some(Stroke::new(1.0_f32, p.border)),
        p.focus_ring,
    )
    .clicked()
    {
        let _ = wb.purge_temp_journals();
    }
}

#[allow(clippy::too_many_arguments)]
fn render_main_stage(
    wb: &mut TransferWorkbenchState,
    ui: &mut Ui,
    p: LookPalette,
    w: f32,
    active_workspace_name: &str,
    active_track_count: usize,
    active_playlist_count: usize,
    local_track_count: usize,
    do_export_now: &mut bool,
    do_match_preview: &mut bool,
    do_apply_import: &mut bool,
    do_export_unresolved: &mut Option<bool>,
) {
    match wb.mode_tab {
        TransferModeTab::ExportLocal => render_export_stage(
            wb,
            ui,
            p,
            w,
            active_workspace_name,
            active_track_count,
            active_playlist_count,
            do_export_now,
        ),
        TransferModeTab::ImportLocal => render_import_stage(
            wb,
            ui,
            p,
            w,
            local_track_count,
            do_match_preview,
            do_apply_import,
            do_export_unresolved,
        ),
        TransferModeTab::ProviderPreview => {
            render_provider_preview_stage(wb, ui, p, w, active_track_count)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_export_stage(
    wb: &mut TransferWorkbenchState,
    ui: &mut Ui,
    p: LookPalette,
    w: f32,
    active_workspace_name: &str,
    active_track_count: usize,
    active_playlist_count: usize,
    do_export_now: &mut bool,
) {
    ScrollArea::vertical()
        .id_salt("transfer_export_stage_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_width((w - 8.0).max(220.0));
            ui.label(
                egui::RichText::new("Lokale Bibliothek & Playlists exportieren (Offline)")
                    .font(font_semibold(16.0))
                    .color(p.text_primary),
            );
            vspace(ui, 6.0);
            // Active Workspace Export Scope Summary Card (Metadata-Only Guarantee)
            egui::Frame::NONE
                .fill(p.surface_2)
                .stroke(Stroke::new(1.0_f32, p.border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width((w - 36.0).max(180.0));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new(format!("Workspace: {active_workspace_name}"))
                                .font(font_semibold(12.5))
                                .color(p.accent_text),
                        );
                        ui.allocate_exact_size(vec2(10.0, 1.0), Sense::hover());
                        ui.label(
                            egui::RichText::new(format!(
                                "{active_playlist_count} Playlists · {active_track_count} Titel"
                            ))
                            .font(font_mono_medium(12.0))
                            .color(p.text_primary),
                        );
                    });
                    vspace(ui, 3.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(
                                "Nur Metadaten (Titel, Interpret, Album, Dauer, ISRC) — niemals Audio-Dateien oder geschützte Offline-Vault-Pfade · 0 Netzwerkanfragen · 0 ZeroLog-Limits",
                            )
                            .font(font_regular(11.5))
                            .color(p.text_secondary),
                        )
                        .wrap(),
                    );
                });
            vspace(ui, 12.0);

            // Format picker
            ui.horizontal_wrapped(|ui| {
                for fmt in [
                    ExportFormat::JsonLossless,
                    ExportFormat::CsvFormulaSafe,
                    ExportFormat::M3u8,
                ] {
                    if filter_chip(
                        ui,
                        fmt.label(),
                        wb.export_format == fmt,
                        ChipStyle::OutlinedSurface,
                        &p,
                    )
                    .clicked()
                    {
                        wb.set_export_format(fmt);
                    }
                    ui.allocate_exact_size(vec2(6.0, 1.0), Sense::hover());
                }
            });
            vspace(ui, 10.0);

            // Format-specific security/lossiness banners (COUNCIL.md SEC-03)
            match wb.export_format {
                ExportFormat::JsonLossless => {
                    ui.horizontal_wrapped(|ui| {
                        if filter_chip(
                            ui,
                            if wb.export_pretty_json {
                                "JSON Formatierung: Lesbar (Pretty)"
                            } else {
                                "JSON Formatierung: Kompakt (Streaming)"
                            },
                            wb.export_pretty_json,
                            ChipStyle::OutlinedSurface,
                            &p,
                        )
                        .clicked()
                        {
                            wb.export_pretty_json = !wb.export_pretty_json;
                        }
                    });
                    vspace(ui, 6.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(
                                "Empfohlenes verlustfreies Standardformat (Schema v1.0): bewahrt ISRC, Alben, Mehrfach-Künstler, Duplikat-Reihenfolge und enthält garantiert 0 Tokens/Cookies.",
                            )
                            .font(font_regular(12.0))
                            .color(p.text_secondary),
                        )
                        .wrap(),
                    );
                }
                ExportFormat::CsvFormulaSafe => {
                    egui::Frame::NONE
                        .fill(if wb.export_csv_sanitize_formulas {
                            p.surface_2
                        } else {
                            p.warning_bg
                        })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if wb.export_csv_sanitize_formulas {
                                p.accent
                            } else {
                                p.warning
                            },
                        ))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(
                                        "OWASP CSV-Formelschutz: Zellen mit führendem =, +, -, @, Tab oder CR werden standardmässig mit ' neutralisiert, damit Excel/Calc keine Formeln ausführen. Für verlustfreie Round-Trip-Backups bitte JSON verwenden.",
                                    )
                                    .font(font_regular(12.0))
                                    .color(p.text_primary),
                                )
                                .wrap(),
                            );
                        });
                    vspace(ui, 8.0);
                    if filter_chip(
                        ui,
                        if wb.export_csv_sanitize_formulas {
                            "CSV Formel-Neutralisierung: EIN (Empfohlen)"
                        } else {
                            "WARNUNG: Raw RFC 4180 CSV (Formelschutz AUS)"
                        },
                        wb.export_csv_sanitize_formulas,
                        ChipStyle::OutlinedSurface,
                        &p,
                    )
                    .clicked()
                    {
                        wb.export_csv_sanitize_formulas = !wb.export_csv_sanitize_formulas;
                    }
                }
                ExportFormat::M3u8 => {
                    egui::Frame::NONE
                        .fill(p.warning_bg)
                        .stroke(Stroke::new(1.0_f32, p.warning))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(M3U_LOSSINESS_WARNING)
                                        .font(font_regular(12.0))
                                        .color(p.text_primary),
                                )
                                .wrap(),
                            );
                        });
                }
            }

            vspace(ui, 12.0);
            ui.label(
                egui::RichText::new("Ziel-Dateipfad (Benutzer-Export, atomar geschrieben)")
                    .font(font_medium(12.5))
                    .color(p.text_primary),
            );
            vspace(ui, 4.0);
            egui::Frame::NONE
                .fill(p.surface_2)
                .stroke(Stroke::new(1.0_f32, p.border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    let r = ui.add(
                        TextEdit::singleline(&mut wb.export_path_input)
                            .id_salt("transfer_export_path")
                            .frame(false)
                            .font(font_mono(12.0))
                            .text_color(p.text_primary)
                            .desired_width((w - 44.0).max(180.0)),
                    );
                    if r.has_focus() {
                        paint_focus_ring(ui.painter(), r.rect.expand(4.0), 8, p.focus_ring);
                    }
                });

            vspace(ui, 8.0);
            ui.horizontal_wrapped(|ui| {
                if small_pill_button(
                    ui,
                    "Neuer Dateiname",
                    p.surface_2,
                    p.text_primary,
                    Some(Stroke::new(1.0_f32, p.border)),
                    p.focus_ring,
                )
                .on_hover_text(
                    "Erzeugt einen eindeutigen Zeitstempel-Dateinamen, damit wiederholte Exporte nicht mit dem Überschreibschutz kollidieren.",
                )
                .clicked()
                {
                    let _ = wb.generate_timestamped_export_path();
                }
                ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                if filter_chip(
                    ui,
                    if wb.export_overwrite_confirmed {
                        "Bestehende Datei überschreiben: Bestätigt"
                    } else {
                        "Kein stilles Überschreiben (Sicherer Standard)"
                    },
                    wb.export_overwrite_confirmed,
                    ChipStyle::OutlinedSurface,
                    &p,
                )
                .clicked()
                {
                    wb.export_overwrite_confirmed = !wb.export_overwrite_confirmed;
                }
                ui.allocate_exact_size(vec2(10.0, 1.0), Sense::hover());
                if small_pill_button(
                    ui,
                    "Jetzt atomar exportieren",
                    p.accent,
                    p.on_accent,
                    None,
                    p.focus_ring,
                )
                .clicked()
                {
                    *do_export_now = true;
                }
            });

            if let Some(rep) = &wb.export_report {
                vspace(ui, 14.0);
                render_report_card(ui, p, rep, (w - 20.0).max(200.0));
            }
            vspace(ui, 16.0);
        });
}

#[allow(clippy::too_many_arguments)]
fn render_import_stage(
    wb: &mut TransferWorkbenchState,
    ui: &mut Ui,
    p: LookPalette,
    w: f32,
    local_track_count: usize,
    do_match_preview: &mut bool,
    do_apply_import: &mut bool,
    do_export_unresolved: &mut Option<bool>,
) {
    wb.ensure_quick_browse_scanned();

    ui.label(
        egui::RichText::new("Datei oder Google Takeout importieren (100% Offline)")
            .font(font_semibold(15.5))
            .color(p.text_primary),
    );
    ui.label(
        egui::RichText::new(
            "Drag & Drop: .json, .csv, .m3u8 oder Takeout .zip direkt ins Fenster ziehen — oder unten per 1-Klick wählen.",
        )
        .font(font_regular(11.5))
        .color(p.text_secondary),
    );
    vspace(ui, 6.0);

    // Format selector
    ui.horizontal_wrapped(|ui| {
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
                wb.import_format == fmt,
                ChipStyle::OutlinedSurface,
                &p,
            )
            .clicked()
            {
                wb.import_format = fmt;
            }
            ui.allocate_exact_size(vec2(5.0, 1.0), Sense::hover());
        }
    });
    vspace(ui, 6.0);

    // File path input + Load & Match buttons
    egui::Frame::NONE
        .fill(p.surface_2)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            let r = ui.add(
                TextEdit::singleline(&mut wb.import_path_input)
                    .id_salt("transfer_import_path")
                    .frame(false)
                    .font(font_mono(12.0))
                    .text_color(p.text_primary)
                    .hint_text("/pfad/zu/export.json, .csv, .m3u8 oder Takeout.zip")
                    .desired_width((w - 36.0).max(180.0)),
            );
            if r.has_focus() {
                paint_focus_ring(ui.painter(), r.rect.expand(4.0), 8, p.focus_ring);
            }
        });
    vspace(ui, 6.0);

    ui.horizontal_wrapped(|ui| {
        if small_pill_button(
            ui,
            "Datei laden & prüfen",
            p.accent,
            p.on_accent,
            None,
            p.focus_ring,
        )
        .clicked()
        {
            let pth = PathBuf::from(wb.import_path_input.trim());
            if let Err(err) = wb.load_import_from_path(&pth) {
                wb.error_message = Some(err);
            }
        }
        ui.allocate_exact_size(vec2(6.0, 1.0), Sense::hover());
        if !wb.preview_rows.is_empty()
            && small_pill_button(
                ui,
                &format!("Lokal abgleichen ({local_track_count} Katalog)"),
                p.surface_2,
                p.text_primary,
                Some(Stroke::new(1.0_f32, p.border)),
                p.focus_ring,
            )
            .clicked()
        {
            *do_match_preview = true;
        }
    });
    vspace(ui, 8.0);

    // Safe Quick-Browse / Detected Files Panel (shallow scan of Exports / Downloads / Desktop / Music, max 50)
    render_quick_browse_panel(wb, ui, p, w);
    vspace(ui, 8.0);

    // Safe WriteMode selector + Deduplication opt-in + Liked Songs opt-in
    ui.horizontal_wrapped(|ui| {
        for (mode, lbl) in [
            (WriteMode::CreatePrivate, "Create Private (Standard)"),
            (WriteMode::Merge, "Merge / Append"),
            (WriteMode::NewCopy, "New Copy"),
            (WriteMode::Replace, "Replace Existing…"),
        ] {
            if filter_chip(
                ui,
                lbl,
                wb.options.write_mode == mode,
                ChipStyle::OutlinedSurface,
                &p,
            )
            .clicked()
            {
                wb.options.write_mode = mode;
                wb.options.replace_confirmed = false;
                if mode == WriteMode::Replace {
                    wb.replace_confirm_modal_open = true;
                }
            }
            ui.allocate_exact_size(vec2(5.0, 1.0), Sense::hover());
        }
    });
    vspace(ui, 6.0);

    ui.horizontal_wrapped(|ui| {
        if filter_chip(
            ui,
            if wb.options.deduplicate {
                "Deduplizierung: EIN (Opt-In)"
            } else {
                "Duplikate behalten (Standard)"
            },
            wb.options.deduplicate,
            ChipStyle::OutlinedSurface,
            &p,
        )
        .clicked()
        {
            wb.options.deduplicate = !wb.options.deduplicate;
        }
        ui.allocate_exact_size(vec2(6.0, 1.0), Sense::hover());
        if filter_chip(
            ui,
            if wb.liked_songs_copy_opt_in {
                "Liked Songs als private Kopie: EIN"
            } else {
                "Liked Songs Kopie: AUS (Opt-In)"
            },
            wb.liked_songs_copy_opt_in,
            ChipStyle::OutlinedSurface,
            &p,
        )
        .clicked()
        {
            wb.liked_songs_copy_opt_in = !wb.liked_songs_copy_opt_in;
        }
        if !wb.preview_rows.is_empty() {
            ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
            let apply_lbl = if wb.options.write_mode == WriteMode::Replace {
                "Replace bestätigen & ausführen…"
            } else {
                "In lokale Bibliothek übernehmen"
            };
            if small_pill_button(
                ui,
                apply_lbl,
                if wb.options.write_mode == WriteMode::Replace {
                    p.warning
                } else {
                    p.accent
                },
                p.on_accent,
                None,
                p.focus_ring,
            )
            .clicked()
            {
                if wb.options.write_mode == WriteMode::Replace && !wb.options.replace_confirmed {
                    wb.replace_confirm_modal_open = true;
                } else {
                    *do_apply_import = true;
                }
            }
        }
    });
    vspace(ui, 8.0);

    // Filter pills for 100k virtualized preview table
    let (total, auto_n, review_n, unm_n) = wb.match_counts();
    ui.horizontal_wrapped(|ui| {
        for (flt, lbl) in [
            (MatchFilter::All, format!("Alle ({total})")),
            (MatchFilter::AutoMatched, format!("Auto-Match ({auto_n})")),
            (MatchFilter::NeedsReview, format!("Prüfung ({review_n})")),
            (MatchFilter::Unmatched, format!("Unmatched ({unm_n})")),
        ] {
            if filter_chip(ui, &lbl, wb.match_filter == flt, ChipStyle::SolidPill, &p).clicked() {
                wb.match_filter = flt;
                wb.rebuild_filtered_indices();
            }
            ui.allocate_exact_size(vec2(5.0, 1.0), Sense::hover());
        }
        if review_n + unm_n > 0 {
            if small_pill_button(
                ui,
                "Ungelöste -> JSON",
                p.surface_2,
                p.text_primary,
                Some(Stroke::new(1.0_f32, p.border)),
                p.focus_ring,
            )
            .clicked()
            {
                *do_export_unresolved = Some(false);
            }
            ui.allocate_exact_size(vec2(5.0, 1.0), Sense::hover());
            if small_pill_button(
                ui,
                "Ungelöste -> CSV",
                p.surface_2,
                p.text_primary,
                Some(Stroke::new(1.0_f32, p.border)),
                p.focus_ring,
            )
            .clicked()
            {
                *do_export_unresolved = Some(true);
            }
        }
    });
    vspace(ui, 6.0);

    if let Some(rep) = &wb.import_report {
        render_report_card(ui, p, rep, (w - 16.0).max(200.0));
        vspace(ui, 6.0);
    }

    // Virtualized 100k-capable preview table (`ScrollArea::show_rows` — O(visible_rows)!)
    if wb.filtered_indices.is_empty() {
        ui.label(
            egui::RichText::new(if wb.preview_rows.is_empty() {
                "Noch keine Import-Datei geladen. Unterstützt verlustfreies ZeroLog JSON, RFC 4180 CSV, M3U8 und Google Takeout (ZIP/CSV/Ordner)."
            } else {
                "Keine Einträge im gewählten Filter."
            })
            .font(font_regular(12.5))
            .color(p.text_secondary),
        );
    } else {
        let rows_arc = Arc::clone(&wb.preview_rows);
        let row_h = 36.0;
        let table_w = (w - 10.0).max(220.0);
        ScrollArea::vertical()
            .id_salt("transfer_preview_virt_rows")
            .auto_shrink([false, false])
            .show_rows(ui, row_h, wb.filtered_indices.len(), |ui, range| {
                for vis_i in range {
                    let row_idx = wb.filtered_indices[vis_i];
                    let Some(row) = rows_arc.get(row_idx) else {
                        continue;
                    };
                    let (r, resp) = ui.allocate_exact_size(vec2(table_w, row_h), Sense::click());
                    let artists_joined = if row.track.artists.is_empty() {
                        "—".to_string()
                    } else {
                        row.track.artists.join(", ")
                    };
                    resp.widget_info(|| {
                        WidgetInfo::labeled(
                            WidgetType::Button,
                            true,
                            format!(
                                "Eintrag {} von {}: {} — {} ({})",
                                vis_i + 1,
                                wb.filtered_indices.len(),
                                row.track.title,
                                artists_joined,
                                row.detail
                            ),
                        )
                    });
                    if ui.is_rect_visible(r) {
                        let bg = if resp.hovered() {
                            p.surface_3
                        } else if vis_i % 2 == 0 {
                            p.surface_1
                        } else {
                            p.surface_2
                        };
                        ui.painter()
                            .rect_filled(r.shrink2(vec2(2.0, 1.0)), CornerRadius::same(5), bg);

                        ui.painter().text(
                            pos2(r.left() + 10.0, r.center().y),
                            Align2::LEFT_CENTER,
                            format!("{:04}", vis_i + 1),
                            font_mono(10.5),
                            p.text_muted,
                        );
                        let title_w = (table_w * 0.48).max(90.0);
                        paint_single_line_ellipsis(
                            ui.painter(),
                            pos2(r.left() + 52.0, r.top() + 5.0),
                            title_w,
                            &format!("{} — {}", row.track.title, artists_joined),
                            font_medium(12.0),
                            p.text_primary,
                        );
                        paint_single_line_ellipsis(
                            ui.painter(),
                            pos2(r.left() + 52.0, r.top() + 20.0),
                            title_w,
                            &row.playlist_name,
                            font_regular(10.5),
                            p.text_muted,
                        );

                        let badge_col = match row.match_state {
                            RowMatchState::AutoMatched => p.success,
                            RowMatchState::NeedsReview => p.warning,
                            RowMatchState::Unmatched => p.danger,
                            RowMatchState::Loaded => p.text_secondary,
                        };
                        let dur_txt = row
                            .track
                            .duration_ms
                            .map(format_duration_ms)
                            .unwrap_or_else(|| "--:--".to_string());
                        ui.painter().text(
                            pos2(r.right() - 10.0, r.center().y),
                            Align2::RIGHT_CENTER,
                            &dur_txt,
                            font_mono(10.5),
                            p.text_muted,
                        );
                        if table_w >= 380.0 {
                            paint_single_line_ellipsis(
                                ui.painter(),
                                pos2(r.left() + 56.0 + title_w, r.top() + 10.0),
                                (r.right() - 60.0 - (r.left() + 56.0 + title_w)).max(50.0),
                                &row.detail,
                                font_mono(10.5),
                                badge_col,
                            );
                        }
                        if resp.has_focus() {
                            paint_focus_ring(
                                ui.painter(),
                                r.shrink2(vec2(2.0, 1.0)),
                                5,
                                p.focus_ring,
                            );
                        }
                    }
                }
            });
    }
}

fn render_quick_browse_panel(
    wb: &mut TransferWorkbenchState,
    ui: &mut Ui,
    p: LookPalette,
    w: f32,
) {
    let detected_count = wb.detected_import_files.len();
    let mut pick_path: Option<PathBuf> = None;

    egui::Frame::NONE
        .fill(p.surface_2)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_width((w - 32.0).max(180.0));
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "Schnellauswahl · Erkannte Dateien ({detected_count}/{MAX_QUICK_BROWSE_FILES})"
                    ))
                    .font(font_semibold(12.0))
                    .color(p.text_primary),
                );
                ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                if small_pill_button(
                    ui,
                    if wb.quick_browse_expanded {
                        "Einklappen"
                    } else {
                        "Anzeigen"
                    },
                    p.surface_1,
                    p.text_secondary,
                    Some(Stroke::new(1.0_f32, p.border)),
                    p.focus_ring,
                )
                .clicked()
                {
                    wb.quick_browse_expanded = !wb.quick_browse_expanded;
                }
                ui.allocate_exact_size(vec2(6.0, 1.0), Sense::hover());
                if small_pill_button(
                    ui,
                    "Neu scannen",
                    p.surface_1,
                    p.text_secondary,
                    Some(Stroke::new(1.0_f32, p.border)),
                    p.focus_ring,
                )
                .clicked()
                {
                    wb.refresh_quick_browse_files();
                    wb.quick_browse_expanded = true;
                }
            });

            if wb.quick_browse_expanded {
                vspace(ui, 5.0);
                if wb.detected_import_files.is_empty() {
                    ui.label(
                        egui::RichText::new(
                            "Keine .json / .csv / .m3u8 / .zip Dateien in Exports, Downloads, Desktop oder Music gefunden (Symlinks & Offline-Vault werden übersprungen).",
                        )
                        .font(font_regular(11.0))
                        .color(p.text_muted),
                    );
                } else {
                    let list_w = (w - 52.0).max(170.0);
                    let row_h = 28.0;
                    ScrollArea::vertical()
                        .id_salt("transfer_quick_browse_scroll")
                        .max_height(132.0)
                        .auto_shrink([false, true])
                        .show_rows(ui, row_h, wb.detected_import_files.len(), |ui, range| {
                            for idx in range {
                                let Some(item) = wb.detected_import_files.get(idx) else {
                                    continue;
                                };
                                let (r, resp) =
                                    ui.allocate_exact_size(vec2(list_w, row_h), Sense::click());
                                resp.widget_info(|| {
                                    WidgetInfo::labeled(
                                        WidgetType::Button,
                                        true,
                                        format!(
                                            "{} ({}, {}, {})",
                                            item.file_name,
                                            item.format_badge,
                                            item.source_label,
                                            format_human_file_size(item.size_bytes)
                                        ),
                                    )
                                });
                                if ui.is_rect_visible(r) {
                                    let bg = if resp.hovered() {
                                        p.surface_3
                                    } else if idx % 2 == 0 {
                                        p.surface_1
                                    } else {
                                        p.surface_2
                                    };
                                    ui.painter().rect_filled(
                                        r.shrink2(vec2(1.0, 1.0)),
                                        CornerRadius::same(5),
                                        bg,
                                    );
                                    ui.painter().text(
                                        pos2(r.left() + 8.0, r.center().y),
                                        Align2::LEFT_CENTER,
                                        item.format_badge,
                                        font_mono_medium(10.0),
                                        p.accent_text,
                                    );
                                    let right_meta = format!(
                                        "{} · {}",
                                        item.source_label,
                                        format_human_file_size(item.size_bytes)
                                    );
                                    ui.painter().text(
                                        pos2(r.right() - 8.0, r.center().y),
                                        Align2::RIGHT_CENTER,
                                        &right_meta,
                                        font_mono(10.0),
                                        p.text_muted,
                                    );
                                    let name_max_w = (list_w - 210.0).max(80.0);
                                    paint_single_line_ellipsis(
                                        ui.painter(),
                                        pos2(r.left() + 48.0, r.top() + 7.0),
                                        name_max_w,
                                        &item.file_name,
                                        font_medium(11.5),
                                        p.text_primary,
                                    );
                                    if resp.has_focus() {
                                        paint_focus_ring(
                                            ui.painter(),
                                            r.shrink2(vec2(1.0, 1.0)),
                                            5,
                                            p.focus_ring,
                                        );
                                    }
                                }
                                if resp
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .on_hover_text(item.path.display().to_string())
                                    .clicked()
                                {
                                    pick_path = Some(item.path.clone());
                                }
                            }
                        });
                }
            }
        });

    if let Some(chosen) = pick_path {
        wb.import_format = ImportFormat::Auto;
        wb.import_path_input = chosen.display().to_string();
        match wb.load_import_from_path(&chosen) {
            Ok(_) => {
                wb.quick_browse_expanded = false;
            }
            Err(err) => {
                wb.error_message = Some(err);
            }
        }
    }
}

fn render_provider_preview_stage(
    wb: &mut TransferWorkbenchState,
    ui: &mut Ui,
    p: LookPalette,
    w: f32,
    active_track_count: usize,
) {
    ScrollArea::vertical()
        .id_salt("transfer_provider_preview_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let inner_w = (w - 16.0).max(220.0);
            ui.set_width(inner_w);

            // Gate G4 / T5 Truthful Banner
            egui::Frame::NONE
                .fill(p.warning_bg)
                .stroke(Stroke::new(1.0_f32, p.warning))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new("Provider Transfer — Preview / Dry-Run Modus (Gate G4 / T5)")
                            .font(font_semibold(14.0))
                            .color(p.text_primary),
                    );
                    vspace(ui, 4.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(
                                "Live-Cloud-Schreibzugriffe bleiben standardmässig gesperrt (BLOCKED), bis schriftliche Provider-Freigaben, OAuth-Verifikation und Quotas (Gate G4/T5) vorliegen. Diese Ansicht berechnet exakte Quotas, Batches & Scope-Diffs rein lokal ohne unautorisierte Schreibzugriffe.",
                            )
                            .font(font_regular(12.0))
                            .color(p.text_secondary),
                        )
                        .wrap(),
                    );
                });

            vspace(ui, 12.0);
            ui.label(
                egui::RichText::new("Dry-Run Umfang & Quota-Rechner")
                    .font(font_semibold(14.5))
                    .color(p.text_primary),
            );
            vspace(ui, 6.0);
            ui.horizontal_wrapped(|ui| {
                for preset in [200usize, 1_000, 10_000, 100_000] {
                    if filter_chip(
                        ui,
                        &format!("{preset} Titel"),
                        wb.dry_run_track_count == preset,
                        ChipStyle::OutlinedSurface,
                        &p,
                    )
                    .clicked()
                    {
                        wb.dry_run_track_count = preset;
                    }
                    ui.allocate_exact_size(vec2(5.0, 1.0), Sense::hover());
                }
                if active_track_count > 0
                    && filter_chip(
                        ui,
                        &format!("Aktive Bibliothek ({active_track_count})"),
                        wb.dry_run_track_count == active_track_count,
                        ChipStyle::OutlinedSurface,
                        &p,
                    )
                    .clicked()
                {
                    wb.dry_run_track_count = active_track_count;
                }
            });
            vspace(ui, 6.0);
            ui.horizontal_wrapped(|ui| {
                if filter_chip(
                    ui,
                    if wb.dry_run_requires_search {
                        "Inkl. Ziel-Katalogsuche (search.list)"
                    } else {
                        "Nur Insert (IDs bereits bekannt)"
                    },
                    wb.dry_run_requires_search,
                    ChipStyle::OutlinedSurface,
                    &p,
                )
                .clicked()
                {
                    wb.dry_run_requires_search = !wb.dry_run_requires_search;
                }
                ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                if small_pill_button(
                    ui,
                    "Offline Dry-Run Plan berechnen",
                    p.accent,
                    p.on_accent,
                    None,
                    p.focus_ring,
                )
                .clicked()
                {
                    wb.run_provider_dry_run();
                }
            });

            if let Some(summary) = &wb.dry_run_summary {
                vspace(ui, 10.0);
                egui::Frame::NONE
                    .fill(p.surface_2)
                    .stroke(Stroke::new(1.0_f32, p.accent))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(summary)
                                    .font(font_mono(11.5))
                                    .color(p.text_primary),
                            )
                            .wrap(),
                        );
                    });
            }

            vspace(ui, 12.0);
            ui.label(
                egui::RichText::new("Transfer Capability Manifest (Compile-Time Edition-Isolated)")
                    .font(font_semibold(14.5))
                    .color(p.text_primary),
            );
            vspace(ui, 6.0);

            for manifest in build_edition_capability_manifests() {
                egui::Frame::NONE
                    .fill(p.surface_2)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width((inner_w - 20.0).max(180.0));
                        ui.label(
                            egui::RichText::new(&manifest.display_name)
                                .font(font_semibold(13.5))
                                .color(p.text_primary),
                        );
                        ui.label(
                            egui::RichText::new(format!("API / Engine: {}", manifest.api_surface))
                                .font(font_mono(11.0))
                                .color(p.text_muted),
                        );
                        vspace(ui, 4.0);
                        for cap in &manifest.capabilities {
                            let status_lbl = match cap.status {
                                CapabilityStatus::Pass => "PASS",
                                CapabilityStatus::Partial => "PARTIAL",
                                CapabilityStatus::Blocked => "BLOCKED (G4/T5)",
                                CapabilityStatus::NotImplemented => "NOT IMPLEMENTED",
                            };
                            let col = match cap.status {
                                CapabilityStatus::Pass => p.success,
                                CapabilityStatus::Partial => p.warning,
                                CapabilityStatus::Blocked | CapabilityStatus::NotImplemented => {
                                    p.danger
                                }
                            };
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(format!(
                                        "[{status_lbl}] {:?} {:?}: {}",
                                        cap.direction, cap.data_type, cap.quota_cost_notes
                                    ))
                                    .font(font_mono(11.0))
                                    .color(col),
                                )
                                .wrap(),
                            );
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&cap.policy_notes)
                                        .font(font_regular(11.5))
                                        .color(p.text_secondary),
                                )
                                .wrap(),
                            );
                            vspace(ui, 3.0);
                        }
                    });
                vspace(ui, 8.0);
            }
            vspace(ui, 12.0);
        });
}

fn render_report_card(
    ui: &mut Ui,
    p: LookPalette,
    rep: &TransferExecutionReport,
    w: f32,
) {
    egui::Frame::NONE
        .fill(p.surface_2)
        .stroke(Stroke::new(1.0_f32, p.success))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width((w - 24.0).max(180.0));
            ui.label(
                egui::RichText::new(&rep.summary_title)
                    .font(font_semibold(13.5))
                    .color(p.success),
            );
            ui.label(
                egui::RichText::new(format!(
                    "Gesamt: {} · Übernommen: {} · Auto-Match: {} · Prüfung: {} · Unmatched: {} · Duplikate übersprungen: {}",
                    rep.total_items,
                    rep.applied_items,
                    rep.auto_matched,
                    rep.needs_review,
                    rep.unmatched,
                    rep.skipped_duplicates
                ))
                .font(font_mono(11.0))
                .color(p.text_primary),
            );
            if let Some(path) = &rep.output_path {
                ui.label(
                    egui::RichText::new(format!(
                        "Pfad: {path}{}",
                        rep.bytes_written
                            .map(|b| format!(" ({b} Bytes)"))
                            .unwrap_or_default()
                    ))
                    .font(font_mono(10.5))
                    .color(p.text_secondary),
                );
            }
            for warn in &rep.warnings {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(format!("Hinweis: {warn}"))
                            .font(font_regular(11.0))
                            .color(p.warning),
                    )
                    .wrap(),
                );
            }
        });
}

/// Dedicated 2-step `Order::Foreground` confirmation modal for destructive `WriteMode::Replace`
/// (COUNCIL.md SEC-05: shows exact removal count + 1-click JSON safety backup before unlocking!).
fn render_replace_confirmation_modal(
    app: &mut NativeMusicPlayerApp,
    ctx: &egui::Context,
    p: LookPalette,
    existing_local_count: usize,
    do_safety_backup_json: &mut bool,
    do_apply_import: &mut bool,
) {
    let screen = ctx.screen_rect();
    let mw = 480.0_f32.min((screen.width() - 24.0).max(280.0));
    let mh = 300.0_f32.min((screen.height() - 24.0).max(200.0));
    let card_rect = Rect::from_center_size(screen.center(), vec2(mw, mh));

    let Some(wb) = app.transfer_workbench.as_mut() else {
        return;
    };

    egui::Area::new(Id::new("transfer_replace_confirm_modal"))
        .order(Order::Foreground)
        .fixed_pos(screen.left_top())
        .show(ctx, |ui| {
            let (full, scrim_resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(
                full,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(0, 0, 0, if p.is_light { 115 } else { 180 }),
            );
            if scrim_resp.clicked() {
                if let Some(pos) = scrim_resp.interact_pointer_pos() {
                    if !card_rect.contains(pos) {
                        wb.replace_confirm_modal_open = false;
                        wb.options.write_mode = WriteMode::CreatePrivate;
                        wb.options.replace_confirmed = false;
                    }
                }
            }

            ui.painter().rect(
                card_rect,
                CornerRadius::same(12),
                p.sheet_bg,
                Stroke::new(1.5_f32, p.danger),
                StrokeKind::Inside,
            );

            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(card_rect.shrink(14.0)), |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("2-Step Bestätigung: Replace Existing")
                            .font(font_bold(16.5))
                            .color(p.danger),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if circle_icon_button(
                            ui,
                            28.0,
                            p.surface_2,
                            Icon::Close,
                            12.0,
                            p.text_secondary,
                            "Replace-Bestätigung abbrechen (Esc)",
                            p.focus_ring,
                        )
                        .clicked()
                        {
                            wb.replace_confirm_modal_open = false;
                            wb.options.write_mode = WriteMode::CreatePrivate;
                            wb.options.replace_confirmed = false;
                        }
                    });
                });
                vspace(ui, 10.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(format!(
                            "ACHTUNG: WriteMode::Replace ersetzt {existing_local_count} aktuell geladene lokale Titel durch die importierte Liste ({} Titel). Standard ist CreatePrivate (nicht-destruktiv).",
                            wb.preview_rows.len()
                        ))
                        .font(font_regular(13.0))
                        .color(p.text_primary),
                    )
                    .wrap(),
                );
                vspace(ui, 12.0);
                ui.horizontal_wrapped(|ui| {
                    if small_pill_button(
                        ui,
                        if wb.replace_safety_backup_done {
                            "JSON Sicherheits-Backup erstellt ✓"
                        } else {
                            "1. Sicherheits-Backup (JSON) zuerst exportieren"
                        },
                        p.surface_2,
                        if wb.replace_safety_backup_done {
                            p.success
                        } else {
                            p.text_primary
                        },
                        Some(Stroke::new(1.0_f32, p.border)),
                        p.focus_ring,
                    )
                    .clicked()
                    {
                        *do_safety_backup_json = true;
                    }
                });
                vspace(ui, 12.0);
                ui.horizontal_wrapped(|ui| {
                    if small_pill_button(
                        ui,
                        "Abbrechen (CreatePrivate)",
                        p.surface_2,
                        p.text_primary,
                        Some(Stroke::new(1.0_f32, p.border)),
                        p.focus_ring,
                    )
                    .clicked()
                    {
                        wb.replace_confirm_modal_open = false;
                        wb.options.write_mode = WriteMode::CreatePrivate;
                        wb.options.replace_confirmed = false;
                    }
                    ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                    if small_pill_button(
                        ui,
                        "2. Destruktives Replace bestätigen",
                        p.danger,
                        Color32::WHITE,
                        None,
                        p.focus_ring,
                    )
                    .clicked()
                    {
                        wb.options.replace_confirmed = true;
                        wb.replace_confirm_modal_open = false;
                        if !wb.preview_rows.is_empty() {
                            *do_apply_import = true;
                        }
                    }
                });
            });
        });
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
            "nmp-transfer-ui-test-{label}-{}-{nanos}",
            std::process::id()
        ));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn workbench_defaults_enforce_safe_non_destructive_posture() {
        let dir = temp_dir("defaults");
        let wb = TransferWorkbenchState::new(&dir);
        assert_eq!(wb.options.write_mode, WriteMode::CreatePrivate);
        assert!(!wb.options.replace_confirmed);
        assert!(!wb.options.deduplicate);
        assert!(wb.export_csv_sanitize_formulas);
        assert!(!wb.export_overwrite_confirmed);
        assert!(!wb.liked_songs_copy_opt_in);
        assert!(wb.active_job.is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_and_import_roundtrip_json_formula_safe_csv_and_m3u8() {
        let dir = temp_dir("roundtrip");
        let mut wb = TransferWorkbenchState::new(&dir);

        let mut exp = LibraryExport::new(ExportSource::new(ProviderKind::Local, "test"));
        let mut pl = TransferPlaylist::new("Swiss Console Mix");
        pl.tracks.push(
            TransferTrack::new("=HYPERLINK(\"http://bad\",\"Track\")", vec!["Artist A".into()])
                .with_album("Album 1")
                .with_duration_ms(210_000)
                .with_provider_ref(
                    ProviderTrackRef::new(ProviderKind::Local, "local/track1.flac")
                        .with_canonical_url("local/track1.flac"),
                )
                .with_occurrence_index(0),
        );
        pl.tracks.push(
            TransferTrack::new("Alpine Nocturne", vec!["Artist B".into()])
                .with_album("Album 2")
                .with_duration_ms(195_000)
                .with_provider_ref(
                    ProviderTrackRef::new(ProviderKind::Local, "local/track2.flac")
                        .with_canonical_url("local/track2.flac"),
                )
                .with_occurrence_index(1),
        );
        exp.playlists.push(pl);

        // 1. JSON lossless export & re-import
        wb.set_export_format(ExportFormat::JsonLossless);
        let json_rep = wb.execute_local_export(&exp).expect("JSON export");
        assert_eq!(json_rep.total_items, 2);
        let json_path = PathBuf::from(wb.export_path_input.clone());
        // Overwrite guard refuses silent overwrite when overwrite_confirmed == false
        assert!(wb.execute_local_export(&exp).is_err());

        wb.import_format = ImportFormat::Auto;
        assert_eq!(wb.load_import_from_path(&json_path).expect("JSON import"), 2);

        // 2. Formula-safe CSV export neutralizes leading '='
        wb.set_export_format(ExportFormat::CsvFormulaSafe);
        let csv_rep = wb.execute_local_export(&exp).expect("CSV export");
        assert_eq!(csv_rep.total_items, 2);
        let csv_path = PathBuf::from(wb.export_path_input.clone());
        let raw_csv = fs::read_to_string(&csv_path).expect("read exported csv");
        assert!(
            raw_csv.contains("'=HYPERLINK"),
            "CSV must neutralize leading '=' formula trigger: {raw_csv}"
        );
        assert_eq!(wb.load_import_from_path(&csv_path).expect("CSV import"), 2);

        // 3. M3U8 export emits lossiness warning and re-imports cleanly
        wb.set_export_format(ExportFormat::M3u8);
        let m3u_rep = wb.execute_local_export(&exp).expect("M3U8 export");
        assert!(!m3u_rep.warnings.is_empty());
        let m3u_path = PathBuf::from(wb.export_path_input.clone());
        assert_eq!(wb.load_import_from_path(&m3u_path).expect("M3U8 import"), 2);

        // 4. Pause / Resume / Cancel lifecycle on TransferJob
        wb.pause_active_job();
        assert_eq!(wb.active_job.as_ref().unwrap().phase, JobPhase::Paused);
        wb.resume_active_job();
        assert_eq!(wb.active_job.as_ref().unwrap().phase, JobPhase::Matching);
        wb.cancel_active_job();
        assert_eq!(wb.active_job.as_ref().unwrap().phase, JobPhase::Cancelled);

        // 5. Match preview against empty catalog marks rows Unmatched and exports unresolved report
        wb.run_local_match_preview(&[]);
        let (tot, auto, rev, unm) = wb.match_counts();
        assert_eq!(tot, 2);
        assert_eq!(auto, 0);
        assert_eq!(rev, 0);
        assert_eq!(unm, 2);
        assert_eq!(wb.export_unresolved_items(false).expect("unresolved json"), 2);
        assert_eq!(wb.export_unresolved_items(true).expect("unresolved csv"), 2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn transfer_workbench_blocks_protected_offline_vault_export_and_import() {
        let dir = std::env::temp_dir().join(format!(
            "nmp-transfer-vault-guard-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let vault_dir = dir.join(music_offline::VAULT_DIR_NAME);
        fs::create_dir_all(&vault_dir).unwrap();
        let marker = vault_dir.join(music_offline::VAULT_NO_EXPORT_MARKER);
        fs::write(&marker, b"no-export").unwrap();
        let zlof_file = vault_dir.join("protected_item.zlof");
        fs::write(&zlof_file, b"ZLOF").unwrap();

        let mut wb = TransferWorkbenchState::new(&dir);
        let mut exp = LibraryExport::new(ExportSource::new(ProviderKind::Local, "vault_guard"));
        exp.playlists.push(TransferPlaylist::new("Safe"));

        // Export into vault dir or .zlof MUST be blocked!
        wb.export_path_input = vault_dir.join("leak.json").display().to_string();
        assert!(
            wb.execute_local_export(&exp).is_err(),
            "exporting into offline-vault MUST be blocked"
        );
        wb.export_path_input = dir.join("audio.zlof").display().to_string();
        assert!(
            wb.execute_local_export(&exp).is_err(),
            "exporting to a .zlof path MUST be blocked"
        );

        // Importing from vault dir or .zlof MUST be blocked!
        assert!(
            wb.load_import_from_path(&zlof_file).is_err(),
            "importing a .zlof vault file MUST be blocked"
        );
        assert!(
            wb.load_import_from_path(&vault_dir).is_err(),
            "importing an offline-vault directory MUST be blocked"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn drag_and_drop_loads_supported_files_and_rejects_vault_or_unsupported() {
        let dir = temp_dir("dnd-import");
        let mut wb = TransferWorkbenchState::new(&dir);

        let mut exp = LibraryExport::new(ExportSource::new(ProviderKind::Local, "dnd_test"));
        let mut pl = TransferPlaylist::new("Drop Mix");
        pl.tracks.push(TransferTrack::new("Alpine Echo", vec!["ZeroLog Trio".into()]));
        exp.playlists.push(pl);

        let json_path = dir.join("dropped_mix.json");
        let mut bytes = Vec::new();
        write_json(&mut bytes, &exp, true).unwrap();
        fs::write(&json_path, &bytes).unwrap();

        // Start on Export tab; dropping a .json switches to Import, fills path, and loads offline immediately
        wb.mode_tab = TransferModeTab::ExportLocal;
        let loaded = wb
            .handle_dropped_file_path(&json_path)
            .expect("drop .json succeeds");
        assert_eq!(loaded, 1);
        assert_eq!(wb.mode_tab, TransferModeTab::ImportLocal);
        assert_eq!(wb.import_path_input, json_path.display().to_string());
        assert_eq!(wb.preview_rows.len(), 1);

        // Unsupported audio extension rejected
        let mp3_path = dir.join("song.mp3");
        fs::write(&mp3_path, b"ID3").unwrap();
        assert!(wb.handle_dropped_file_path(&mp3_path).is_err());

        // Vault .zlof file rejected
        let zlof_path = dir.join("protected.zlof");
        fs::write(&zlof_path, b"ZLOF").unwrap();
        assert!(wb.handle_dropped_file_path(&zlof_path).is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn quick_browse_shallow_scan_caps_at_50_and_skips_symlinks_nested_and_vault() {
        let dir = temp_dir("quick-browse");
        let scan_dir = dir.join("downloads");
        let nested_dir = scan_dir.join("nested");
        let vault_dir = dir.join(music_offline::VAULT_DIR_NAME);
        fs::create_dir_all(&nested_dir).unwrap();
        fs::create_dir_all(&vault_dir).unwrap();
        fs::write(vault_dir.join(music_offline::VAULT_NO_EXPORT_MARKER), b"no-export").unwrap();
        fs::write(vault_dir.join("vault_secret.json"), b"{}").unwrap();

        // Create 60 valid files in shallow dir + nested file + .zlof + hidden file
        for i in 0..60 {
            fs::write(scan_dir.join(format!("export_{i:02}.json")), b"{}").unwrap();
        }
        fs::write(nested_dir.join("deep_nested.json"), b"{}").unwrap();
        fs::write(scan_dir.join("blocked.zlof"), b"ZLOF").unwrap();
        fs::write(scan_dir.join(".hidden.json"), b"{}").unwrap();

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let outside = dir.join("outside_link_target.json");
            fs::write(&outside, b"{}").unwrap();
            symlink(&outside, scan_dir.join("00_symlinked.json")).unwrap();
        }

        let found = scan_quick_browse_dirs(
            &[("Downloads", scan_dir.clone()), ("Vault", vault_dir.clone())],
            MAX_QUICK_BROWSE_FILES,
        );
        assert_eq!(found.len(), MAX_QUICK_BROWSE_FILES);
        assert!(found.iter().all(|f| f.file_name != "deep_nested.json"));
        assert!(found.iter().all(|f| f.file_name != "blocked.zlof"));
        assert!(found.iter().all(|f| f.file_name != ".hidden.json"));
        assert!(found.iter().all(|f| f.file_name != "vault_secret.json"));
        assert!(found.iter().all(|f| f.file_name != "00_symlinked.json"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn timestamped_export_filename_avoids_overwrite_collisions() {
        let dir = temp_dir("timestamped-export");
        let mut wb = TransferWorkbenchState::new(&dir);
        let mut exp = LibraryExport::new(ExportSource::new(ProviderKind::Local, "ts_test"));
        exp.playlists.push(TransferPlaylist::new("Mix"));

        // First export at default path
        wb.execute_local_export(&exp).expect("first export");
        // Second export without overwrite confirmation fails on collision
        assert!(wb.execute_local_export(&exp).is_err());

        // Clicking "Neuer Dateiname" produces a unique timestamped filename that succeeds immediately
        let p1 = wb.generate_timestamped_export_path();
        assert!(p1.contains("zerolog-library-"));
        wb.execute_local_export(&exp).expect("second export with timestamped name");

        // Clicking again within the same second still yields a non-colliding filename
        let p2 = wb.generate_timestamped_export_path();
        assert_ne!(p1, p2);
        wb.execute_local_export(&exp).expect("third export with unique timestamped name");

        let _ = fs::remove_dir_all(&dir);
    }
}
