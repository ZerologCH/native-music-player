/**
 * Rust workspace architecture map, performance budget targets (distinct from
 * real measurements), security & privacy controls, and build/download metadata
 * for the ZeroLog Native Music Player (100% MIT licensed).
 */

import type { BilingualText } from './providers';

export type CrateLayer = 'app' | 'domain' | 'engine' | 'integration' | 'testing';

export interface WorkspaceCrate {
  readonly path: string;
  readonly packageName: string;
  readonly layer: CrateLayer;
  readonly license: 'MIT';
  readonly responsibilities: BilingualText;
  readonly keyTypes: readonly string[];
  readonly workspaceDependencies: readonly string[];
  readonly externalDependencies: readonly string[];
  readonly securityBoundary: BilingualText;
  readonly unsafePolicy: BilingualText;
}

export const WORKSPACE_CRATES: readonly WorkspaceCrate[] = [
  {
    path: 'apps/desktop',
    packageName: 'native-music-player',
    layer: 'app',
    license: 'MIT',
    responsibilities: {
      en: 'Application entry point, CLI flags, eframe/wgpu window bootstrap, single-instance guard, runtime composition, and graceful shutdown.',
      de: 'Anwendungs-Einstiegspunkt, CLI-Optionen, eframe/wgpu-Fensterstart, Single-Instance-Guard, Laufzeit-Komposition und sauberer Shutdown.',
    },
    keyTypes: ['main', 'DesktopApp', 'CliArgs'],
    workspaceDependencies: [
      'nmp-core',
      'nmp-gpu',
      'nmp-audio',
      'nmp-storage',
      'nmp-auth',
      'nmp-platform',
      'nmp-providers',
      'nmp-ui',
    ],
    externalDependencies: ['eframe', 'egui', 'wgpu', 'tokio', 'clap', 'tracing-subscriber'],
    securityBoundary: {
      en: 'Composes statically registered crates only; zero dynamic DLL plugins, zero bundled Electron/WebView shell, and redacted tracing output.',
      de: 'Komponiert ausschliesslich statisch registrierte Crates; keine dynamischen DLL-Plugins, kein gebündeltes Electron/WebView und redigierte Tracing-Logs.',
    },
    unsafePolicy: {
      en: 'No unsafe code in application composition.',
      de: 'Kein unsafe-Code in der Anwendungskomposition.',
    },
  },
  {
    path: 'crates/core',
    packageName: 'nmp-core',
    layer: 'domain',
    license: 'MIT',
    responsibilities: {
      en: 'Pure domain model: ProviderId, AccountId, TrackRef, CapabilitySet, PolicyGate, MultiServicePolicy, Queue, PlayerActor with exclusive PlaybackLease and GenerationId, plus M3U/PLS parsing and SSRF URL validation.',
      de: 'Reines Domänenmodell: ProviderId, AccountId, TrackRef, CapabilitySet, PolicyGate, MultiServicePolicy, Queue, PlayerActor mit exklusivem PlaybackLease und GenerationId sowie M3U/PLS-Parsing und SSRF-URL-Prüfung.',
    },
    keyTypes: [
      'ProviderId',
      'AccountId',
      'TrackRef',
      'Track',
      'CapabilitySet',
      'PolicyGate',
      'MultiServicePolicy',
      'PlaybackBackend',
      'PlaybackSource',
      'PlaybackLease',
      'GenerationId',
      'PlayerActor',
      'Queue',
    ],
    workspaceDependencies: [],
    externalDependencies: ['serde', 'thiserror', 'url', 'rand', 'chrono'],
    securityBoundary: {
      en: 'Zero network or filesystem I/O. Enforces single-provider queue isolation, rejects private/loopback/file:// URLs and playlist path traversal, and prevents track identity merging by title.',
      de: 'Kein Netzwerk- oder Dateisystem-I/O. Erzwingt Single-Provider-Queue-Isolation, lehnt private/Loopback-/file://-URLs sowie Path-Traversal ab und verhindert Titel-basiertes Zusammenführen fremder IDs.',
    },
    unsafePolicy: {
      en: 'Forbids unsafe code completely.',
      de: 'Verbietet unsafe-Code vollständig.',
    },
  },
  {
    path: 'crates/gpu',
    packageName: 'nmp-gpu',
    layer: 'engine',
    license: 'MIT',
    responsibilities: {
      en: 'Enumerates wgpu hardware adapters, prefers IntegratedGpu over discrete GPUs, manages bounded byte-cap LRU cover TextureCache, drives render-on-demand RepaintPolicy, and exposes diagnostics.',
      de: 'Listet wgpu-Hardwareadapter auf, bevorzugt IntegratedGpu gegenüber diskreten GPUs, verwaltet einen bytebegrenzten LRU-Cover-TextureCache, steuert Render-on-Demand (RepaintPolicy) und liefert Diagnostik.',
    },
    keyTypes: [
      'GpuPreference',
      'DeviceKind',
      'GraphicsBackend',
      'AdapterInfoSummary',
      'select_best_adapter',
      'TextureCache',
      'RepaintPolicy',
      'GpuDiagnostics',
    ],
    workspaceDependencies: [],
    externalDependencies: ['wgpu', 'serde', 'tracing'],
    securityBoundary: {
      en: 'Strict byte cap on decoded cover textures and controlled fallback to software rendering on driver loss; never wakes discrete GPUs unless explicitly selected or required.',
      de: 'Striktes Byte-Limit für dekodierte Cover-Texturen und kontrollierter Fallback auf Software-Adapter bei Treiberverlust; weckt diskrete GPUs nur bei expliziter Wahl oder notwendigem Fallback.',
    },
    unsafePolicy: {
      en: 'Safe wgpu Rust APIs only; zero direct raw graphics pointers.',
      de: 'Ausschliesslich sichere wgpu-Rust-APIs; keine rohen Grafikzeiger.',
    },
  },
  {
    path: 'crates/audio',
    packageName: 'nmp-audio',
    layer: 'engine',
    license: 'MIT',
    responsibilities: {
      en: 'CPU-based Symphonia decoding (FLAC, MP3, AAC, Ogg/Vorbis, WAV), lock-free atomic SpscRingBuffer, 10-band biquad EQ, ReplayGain, CPAL/WASAPI output, gapless preload, and authorized HTTP(S) streaming.',
      de: 'CPU-basierte Symphonia-Dekodierung (FLAC, MP3, AAC, Ogg/Vorbis, WAV), lock-freier atomarer SpscRingBuffer, 10-Band-Biquad-EQ, ReplayGain, CPAL/WASAPI-Ausgabe, Gapless-Preload und autorisiertes HTTP(S)-Streaming.',
    },
    keyTypes: [
      'AudioFormat',
      'SpscRingBuffer',
      'TenBandEq',
      'ReplayGainConfig',
      'AudioDecoder',
      'AudioOutputBackend',
      'AudioEngine',
      'AuthorizedHttpAudioStream',
    ],
    workspaceDependencies: ['nmp-core'],
    externalDependencies: ['symphonia', 'cpal', 'reqwest', 'parking_lot', 'thiserror'],
    securityBoundary: {
      en: 'Real-time audio callback performs zero locks, allocations, file I/O, or network calls. Automatically bypasses DSP whenever PolicyGate disallows processing. Uses rustls with strict TLS certificate verification.',
      de: 'Der Echtzeit-Audio-Callback nutzt keine Locks, Allokationen, Dateizugriffe oder Netzwerkanfragen. Umgeht DSP automatisch, wenn PolicyGate dies untersagt. Nutzt rustls mit strikter TLS-Zertifikatsprüfung.',
    },
    unsafePolicy: {
      en: 'Zero unsafe audio buffer hacks; lock-free SPSC ring buffer uses safe standard atomics.',
      de: 'Keine unsicheren Audio-Buffer-Hacks; der lock-freie SPSC-Ringbuffer nutzt sichere Standard-Atomics.',
    },
  },
  {
    path: 'crates/storage',
    packageName: 'nmp-storage',
    layer: 'engine',
    license: 'MIT',
    responsibilities: {
      en: 'Embedded SQLite persistence via rusqlite with transactional schema migrations, account-partitioned tables, policy-aware cover cache TTL/LRU, settings persistence, and non-autoplay session restore.',
      de: 'Eingebettete SQLite-Persistenz über rusqlite mit transaktionalen Schema-Migrationen, kontopartitionierten Tabellen, Policy-bewusstem Cover-Cache (TTL/LRU), Einstellungs-Persistenz und Session-Wiederherstellung ohne Autoplay.',
    },
    keyTypes: [
      'Storage',
      'AppSettings',
      'PlaybackSession',
      'CoverCachePolicy',
      'purge_provider_account',
    ],
    workspaceDependencies: ['nmp-core'],
    externalDependencies: ['rusqlite', 'serde', 'serde_json', 'thiserror', 'chrono'],
    securityBoundary: {
      en: 'Every track, playlist, account, and cover row is strictly keyed by (provider_id, account_id). Disconnect invokes purge_provider_account to wipe provider data cleanly; secrets are never stored in SQLite.',
      de: 'Jede Track-, Playlist-, Konto- und Cover-Zeile ist strikt nach (provider_id, account_id) partitioniert. Disconnect ruft purge_provider_account auf; Secrets werden niemals in SQLite gespeichert.',
    },
    unsafePolicy: {
      en: 'Safe rusqlite parameterized queries only; zero dynamic SQL string interpolation.',
      de: 'Nur sichere parametrisierte rusqlite-Abfragen; keine dynamische SQL-String-Interpolation.',
    },
  },
  {
    path: 'crates/auth',
    packageName: 'nmp-auth',
    layer: 'integration',
    license: 'MIT',
    responsibilities: {
      en: 'OAuth 2.0 Authorization Code + PKCE (S256) generation, loopback redirect validation (127.0.0.1), CSRF state verification, SecretString log redaction, and OS keyring token storage.',
      de: 'OAuth 2.0 Authorization Code + PKCE (S256), Loopback-Redirect-Validierung (127.0.0.1), CSRF-State-Prüfung, SecretString-Log-Redaktion und OS-Keyring-Tokenspeicherung.',
    },
    keyTypes: [
      'SecretString',
      'PkceChallenge',
      'OAuthConfig',
      'OAuthTokenSet',
      'TokenStore',
      'OsKeyringTokenStore',
      'validate_loopback_redirect',
      'verify_oauth_callback',
    ],
    workspaceDependencies: ['nmp-core'],
    externalDependencies: ['keyring', 'sha2', 'base64', 'rand', 'url', 'thiserror'],
    securityBoundary: {
      en: 'Tokens never appear in UI state, plain files, or Debug/Display logs ([REDACTED]). Rejects non-loopback OAuth redirects, never embeds client secrets or Apple private keys, and deletes credentials on Disconnect.',
      de: 'Tokens erscheinen niemals im UI-State, in Klartextdateien oder in Debug/Display-Logs ([REDACTED]). Lehnt Nicht-Loopback-Redirects ab, bettet keine Client Secrets oder Apple Private Keys ein und löscht Credentials bei Disconnect.',
    },
    unsafePolicy: {
      en: 'Forbids unsafe code completely.',
      de: 'Verbietet unsafe-Code vollständig.',
    },
  },
  {
    path: 'crates/platform',
    packageName: 'nmp-platform',
    layer: 'integration',
    license: 'MIT',
    responsibilities: {
      en: 'OS media integration (Windows SMTC, planned Linux MPRIS), media key events, sleep/resume hooks, single-instance lockfile guard, and safe external HTTPS browser handoff.',
      de: 'OS-Medienintegration (Windows SMTC, geplantes Linux MPRIS), Medientasten-Events, Sleep/Resume-Hooks, Single-Instance-Lockfile-Guard und sichere externe HTTPS-Browser-Übergabe.',
    },
    keyTypes: [
      'MediaMetadata',
      'MediaPlaybackStatus',
      'PlatformEvent',
      'MediaSessionBridge',
      'SingleInstanceGuard',
      'open_external_https_url',
    ],
    workspaceDependencies: ['nmp-core'],
    externalDependencies: ['url', 'thiserror', 'tracing'],
    securityBoundary: {
      en: 'open_external_https_url strictly enforces https:// and spawns OS handlers without shell interpretation so track titles or URLs can never cause command injection.',
      de: 'open_external_https_url erzwingt strikt https:// und ruft OS-Handler direkt ohne Shell-Interpolation auf. Track-Titel oder URLs können keine Befehlsinjektionen auslösen.',
    },
    unsafePolicy: {
      en: 'Any future Win32/SMTC FFI is tightly encapsulated in platform-gated modules with documented safety invariants.',
      de: 'Künftige Win32/SMTC-FFI wird eng in plattformabhängigen Modulen mit dokumentierten Sicherheitsinvarianten gekapselt.',
    },
  },
  {
    path: 'crates/providers',
    packageName: 'nmp-providers',
    layer: 'integration',
    license: 'MIT',
    responsibilities: {
      en: 'Static MusicProvider trait registry across all 14 provider modules (local, radio, subsonic, jellyfin, plex, bandcamp, youtube, spotify, apple, tidal, soundcloud, deezer, qobuz, amazon) with compile-time policy gating.',
      de: 'Statische MusicProvider-Trait-Registry über alle 14 Provider-Module (local, radio, subsonic, jellyfin, plex, bandcamp, youtube, spotify, apple, tidal, soundcloud, deezer, qobuz, amazon) mit Compile-Time-Policy-Gating.',
    },
    keyTypes: [
      'MusicProvider',
      'ProviderRegistry',
      'PageRequest',
      'Page',
      'SearchResult',
      'ProviderError',
    ],
    workspaceDependencies: ['nmp-core', 'nmp-auth'],
    externalDependencies: ['async-trait', 'reqwest', 'serde', 'serde_json', 'walkdir', 'md-5', 'url'],
    securityBoundary: {
      en: 'Enforces spotify-standalone vs. multi-service Cargo features at compile time. Blocked providers return explicit ProviderError::Blocked with ADR reference and never fabricate endpoints.',
      de: 'Erzwingt die Cargo-Features spotify-standalone vs. multi-service zur Kompilierzeit. Blockierte Provider liefern explizit ProviderError::Blocked mit ADR-Verweis und erfinden keine Endpunkte.',
    },
    unsafePolicy: {
      en: 'Forbids unsafe code completely.',
      de: 'Verbietet unsafe-Code vollständig.',
    },
  },
  {
    path: 'crates/ui',
    packageName: 'nmp-ui',
    layer: 'app',
    license: 'MIT',
    responsibilities: {
      en: 'Unified egui AppViewModel rendered identically across all three switchable layouts (Library, Discovery, Classic) with virtualized 10k-track tables, Dark/Light/System themes, keyboard navigation, EQ drawer, and diagnostics panel.',
      de: 'Einheitliches egui-AppViewModel für alle drei umschaltbaren Layouts (Library, Discovery, Classic) mit virtualisierten 10k-Track-Tabellen, Dark/Light/System-Themes, Tastaturbedienung, EQ-Drawer und Diagnostik-Ansicht.',
    },
    keyTypes: ['AppViewModel', 'UiAction', 'render_app'],
    workspaceDependencies: ['nmp-core', 'nmp-gpu'],
    externalDependencies: ['egui'],
    securityBoundary: {
      en: 'UI state never stores raw auth tokens or signed stream URLs. Switching layouts never mutates playback position, queue, or active search query; disabled provider controls explain their policy gate.',
      de: 'Der UI-State enthält niemals rohe Auth-Tokens oder signierte Stream-URLs. Ein Layoutwechsel verändert niemals Wiedergabeposition, Queue oder Suchtext; deaktivierte Controls begründen ihr Policy-Gate.',
    },
    unsafePolicy: {
      en: 'Forbids unsafe code completely.',
      de: 'Verbietet unsafe-Code vollständig.',
    },
  },
  {
    path: 'crates/test-support',
    packageName: 'nmp-test-support',
    layer: 'testing',
    license: 'MIT',
    responsibilities: {
      en: 'Deterministic fake providers, synthetic 10,000-track catalog fixtures, mock HTTP error injectors (401/403/429/5xx/timeouts), and offline WAV test audio generators.',
      de: 'Deterministische Fake-Provider, synthetische 10 000-Track-Katalog-Fixtures, Mock-HTTP-Fehlerinjektion (401/403/429/5xx/Timeouts) und Offline-WAV-Testaudio-Generatoren.',
    },
    keyTypes: ['FakeProvider', 'generate_synthetic_tracks', 'generate_sine_wav_bytes'],
    workspaceDependencies: ['nmp-core', 'nmp-providers'],
    externalDependencies: ['async-trait', 'tempfile'],
    securityBoundary: {
      en: 'Dev/test crate only. Zero production credentials in CI; deterministic fixtures guarantee repeatable policy regression and soak tests without contacting external services.',
      de: 'Reines Dev-/Test-Crate. Keine produktiven Zugangsdaten in CI; deterministische Fixtures garantieren reproduzierbare Policy-Regressions- und Soak-Tests ohne externe Dienste.',
    },
    unsafePolicy: {
      en: 'Forbids unsafe code completely.',
      de: 'Verbietet unsafe-Code vollständig.',
    },
  },
];

export interface MeasuredBenchmarkValue {
  readonly value: string;
  readonly environment: string;
  readonly measuredAt: string;
}

export interface PerformanceBudgetTarget {
  readonly id: string;
  readonly metric: BilingualText;
  readonly target: BilingualText;
  readonly scope: 'native-core' | 'network' | 'soak';
  readonly valueKind: 'target';
  readonly notes: BilingualText;
  /**
   * Populated ONLY from real benchmark runs in Wave 3.
   * Remains null until verified hardware/CI measurements exist.
   */
  readonly measured: MeasuredBenchmarkValue | null;
}

export const PERFORMANCE_BUDGET_TARGETS: readonly PerformanceBudgetTarget[] = [
  {
    id: 'warm-start',
    metric: {
      en: 'Warm start to interactive UI',
      de: 'Warmstart bis interaktive UI',
    },
    target: {
      en: '< 500 ms median (target)',
      de: '< 500 ms Median (Zielwert)',
    },
    scope: 'native-core',
    valueKind: 'target',
    notes: {
      en: '10 warm starts in release build on Windows 11 x64 reference hardware with Intel/AMD iGPU and SSD.',
      de: '10 Warmstarts im Release-Build auf Windows-11-x64-Referenzhardware mit Intel/AMD-iGPU und SSD.',
    },
    measured: null,
  },
  {
    id: 'cold-start',
    metric: {
      en: 'Cold start to interactive UI',
      de: 'Kaltstart bis interaktive UI',
    },
    target: {
      en: '< 1 s median (target)',
      de: '< 1 s Median (Zielwert)',
    },
    scope: 'native-core',
    valueKind: 'target',
    notes: {
      en: '5 cold starts in release build; all child processes accounted for in total measurements.',
      de: '5 Kaltstarts im Release-Build; alle Kindprozesse werden in der Gesamtsumme berücksichtigt.',
    },
    measured: null,
  },
  {
    id: 'ram-steady',
    metric: {
      en: 'RAM native UI + audio',
      de: 'RAM native UI + Audio',
    },
    target: {
      en: '< 100 MB working set steady state (target)',
      de: '< 100 MB Working Set im stabilen Zustand (Zielwert)',
    },
    scope: 'native-core',
    valueKind: 'target',
    notes: {
      en: 'Applies to native Rust/wgpu core. Any optional external SDK/WebView host is measured separately and as combined total.',
      de: 'Gilt für den nativen Rust/wgpu-Kern. Optionale externe SDK-/WebView-Hosts werden separat und als Gesamtsumme gemessen.',
    },
    measured: null,
  },
  {
    id: 'cpu-usage',
    metric: {
      en: 'CPU idle / active native audio',
      de: 'CPU Idle / aktive native Audiowiedergabe',
    },
    target: {
      en: '< 1% idle / < 3% total CPU average (target)',
      de: '< 1% Idle / < 3% gesamte CPU im Mittel (Zielwert)',
    },
    scope: 'native-core',
    valueKind: 'target',
    notes: {
      en: 'Audio decoding and DSP run on CPU via Symphonia without forcing GPU audio decode.',
      de: 'Audiodekodierung und DSP laufen über Symphonia auf der CPU, ohne GPU-Audiodekodierung zu erzwingen.',
    },
    measured: null,
  },
  {
    id: 'gpu-idle',
    metric: {
      en: 'GPU utilization while idle',
      de: 'GPU-Auslastung im Idle',
    },
    target: {
      en: 'Near 0%, no continuous render loop (target)',
      de: 'Möglichst nahe 0%, keine kontinuierliche Renderloop (Zielwert)',
    },
    scope: 'native-core',
    valueKind: 'target',
    notes: {
      en: 'Render-on-demand repaints only on user interaction or sparse progress updates; discrete GPU remains asleep by default.',
      de: 'Render-on-Demand zeichnet nur bei Nutzerinteraktion oder sparsamen Fortschritts-Updates; diskrete GPUs bleiben standardmässig im Ruhezustand.',
    },
    measured: null,
  },
  {
    id: 'local-search-10k',
    metric: {
      en: 'Local library search (10,000 tracks)',
      de: 'Lokale Suche (10 000 Tracks)',
    },
    target: {
      en: '< 100 ms p95 (target)',
      de: '< 100 ms p95 (Zielwert)',
    },
    scope: 'native-core',
    valueKind: 'target',
    notes: {
      en: 'Benchmarked across all three layouts (Library, Discovery, Classic) with virtualized rows.',
      de: 'Gebenchmarkt über alle drei Layouts (Library, Discovery, Classic) mit virtualisierten Tabellenzeilen.',
    },
    measured: null,
  },
  {
    id: 'local-audio-start',
    metric: {
      en: 'Native local playback start',
      de: 'Native lokale Wiedergabe',
    },
    target: {
      en: '< 250 ms time-to-audio (target)',
      de: '< 250 ms bis Audio (Zielwert)',
    },
    scope: 'native-core',
    valueKind: 'target',
    notes: {
      en: 'Covers local FLAC, MP3, AAC, Ogg/Vorbis, and WAV via Symphonia + bounded ringbuffer + CPAL.',
      de: 'Umfasst lokale FLAC-, MP3-, AAC-, Ogg/Vorbis- und WAV-Dateien über Symphonia + begrenzten Ringbuffer + CPAL.',
    },
    measured: null,
  },
  {
    id: 'network-audio-start',
    metric: {
      en: 'Authorized network stream start',
      de: 'Autorisierte Netzwerkquelle',
    },
    target: {
      en: '< 2 s time-to-audio on stable reference link (target)',
      de: '< 2 s bis Audio bei stabiler Referenzverbindung (Zielwert)',
    },
    scope: 'network',
    valueKind: 'target',
    notes: {
      en: 'Network and upstream provider latency reported separately from native engine startup.',
      de: 'Netzwerk- und Provider-Latenz werden separat von der nativen Engine-Startzeit ausgewiesen.',
    },
    measured: null,
  },
  {
    id: 'soak-8h',
    metric: {
      en: 'Long-running stability soak test',
      de: 'Langzeittest (Soak)',
    },
    target: {
      en: '8 h without crash, unbounded memory growth, or audio dropouts (target)',
      de: '8 h ohne Crash, unbeschränktes Speicherwachstum oder Audioaussetzer (Zielwert)',
    },
    scope: 'soak',
    valueKind: 'target',
    notes: {
      en: 'Combined with 100 rapid provider switches under simulated network failures to verify clean handoffs without audio overlap, token leaks, or orphaned processes.',
      de: 'Kombiniert mit 100 schnellen Providerwechseln unter simulierten Netzfehlern, um saubere Übergaben ohne Audioüberlappung, Token-Leaks oder verwaiste Prozesse zu prüfen.',
    },
    measured: null,
  },
];

export const BENCHMARK_METHODOLOGY_NOTE: BilingualText = {
  en: 'All figures above are engineering TARGETS from the V2/V3 specification, not measured guarantees. Verified benchmark numbers are recorded separately once release builds are profiled on documented hardware (Windows 11 x64 with Intel/AMD iGPU + SSD, 5 cold / 10 warm starts, median & p95, including any child processes).',
  de: 'Alle obigen Werte sind technische ZIELWERTE aus der V2/V3-Spezifikation, keine gemessenen Garantien. Verifizierte Messwerte werden separat erfasst, sobald Release-Builds auf dokumentierter Hardware profiliert wurden (Windows 11 x64 mit Intel/AMD-iGPU + SSD, 5 Kalt-/10 Warmstarts, Median & p95, inkl. aller Kindprozesse).',
};

export type ControlEnforcement =
  | 'enforced-in-code'
  | 'compile-time'
  | 'ci-and-release';

export interface SecurityControl {
  readonly id: string;
  readonly category: 'network' | 'auth' | 'privacy' | 'storage' | 'policy' | 'supply-chain';
  readonly enforcement: ControlEnforcement;
  readonly crateRef: string;
  readonly title: BilingualText;
  readonly description: BilingualText;
}

export const SECURITY_CONTROLS: readonly SecurityControl[] = [
  {
    id: 'strict-tls',
    category: 'network',
    enforcement: 'enforced-in-code',
    crateRef: 'crates/audio · crates/providers',
    title: {
      en: 'Strict TLS verification & bounded HTTP transfers',
      de: 'Strikte TLS-Zertifikatsprüfung & begrenzte HTTP-Transfers',
    },
    description: {
      en: 'Uses reqwest with rustls-tls; TLS certificate validation is never disabled. All requests enforce connect/read timeouts, redirect caps, and maximum response/artwork byte sizes.',
      de: 'Nutzt reqwest mit rustls-tls; die TLS-Zertifikatsprüfung wird niemals deaktiviert. Alle Anfragen erzwingen Connect-/Read-Timeouts, Redirect-Limits und maximale Antwort-/Cover-Grössen.',
    },
  },
  {
    id: 'ssrf-url-guard',
    category: 'network',
    enforcement: 'enforced-in-code',
    crateRef: 'crates/core',
    title: {
      en: 'SSRF protection & playlist path validation',
      de: 'SSRF-Schutz & Playlist-Pfadvalidierung',
    },
    description: {
      en: 'validate_remote_audio_url rejects non-HTTP(S) schemes, file:// URIs, embedded credentials, loopback addresses, and RFC1918/link-local private IP ranges. Local M3U/PLS parsers reject path traversal.',
      de: 'validate_remote_audio_url lehnt Nicht-HTTP(S)-Schemata, file://-URIs, eingebettete Zugangsdaten, Loopback-Adressen und private RFC1918-/Link-Local-IP-Bereiche ab. Lokale M3U/PLS-Parser verhindern Path-Traversal.',
    },
  },
  {
    id: 'pkce-loopback',
    category: 'auth',
    enforcement: 'enforced-in-code',
    crateRef: 'crates/auth',
    title: {
      en: 'OAuth 2.0 PKCE (S256) on loopback only',
      de: 'OAuth 2.0 PKCE (S256) ausschliesslich über Loopback',
    },
    description: {
      en: 'Public desktop OAuth flows open the system browser with S256 PKCE challenges, cryptographic CSRF state validation, minimal scopes, and 127.0.0.1 loopback redirects. Zero embedded client secrets or private keys.',
      de: 'Öffentliche Desktop-OAuth-Flows öffnen den Systembrowser mit S256-PKCE-Challenges, kryptographischer CSRF-State-Prüfung, minimalen Scopes und 127.0.0.1-Loopback-Redirects. Keine eingebetteten Client Secrets oder Private Keys.',
    },
  },
  {
    id: 'zero-telemetry',
    category: 'privacy',
    enforcement: 'enforced-in-code',
    crateRef: 'workspace-wide',
    title: {
      en: 'Offline-first privacy without telemetry or cookie scraping',
      de: 'Offline-Datenschutz ohne Telemetrie und Cookie-Scraping',
    },
    description: {
      en: 'Excludes analytics SDKs, crash uploaders, background beacons, browser cookie extraction, and third-party password prompts. Local playback works completely offline.',
      de: 'Verzichtet auf Analytics-SDKs, Crash-Uploader, Hintergrund-Beacons, Browser-Cookie-Auslesen und fremde Passwortabfragen. Lokale Wiedergabe funktioniert vollständig offline.',
    },
  },
  {
    id: 'os-keyring-redaction',
    category: 'auth',
    enforcement: 'enforced-in-code',
    crateRef: 'crates/auth',
    title: {
      en: 'OS Keyring secret storage & redacted logging',
      de: 'OS-Keyring-Speicherung & redigierte Logs',
    },
    description: {
      en: 'Credentials and refresh tokens are stored per (provider, account) in Windows Credential Manager or Linux Secret Service. SecretString renders as [REDACTED] in Debug/Display logs; cookies, Authorization headers, signed URLs, and personal search histories are never logged.',
      de: 'Zugangsdaten und Refresh-Tokens liegen pro (Provider, Konto) im Windows Credential Manager bzw. Linux Secret Service. SecretString gibt in Debug/Display-Logs [REDACTED] aus; Cookies, Authorization-Header, signierte URLs und persönliche Suchverläufe werden nie protokolliert.',
    },
  },
  {
    id: 'sqlite-partitioning',
    category: 'storage',
    enforcement: 'enforced-in-code',
    crateRef: 'crates/storage',
    title: {
      en: 'SQLite account partitioning & complete Disconnect purge',
      de: 'SQLite-Kontopartitionierung & vollständige Löschung bei Disconnect',
    },
    description: {
      en: 'Transactional SQLite migrations strictly partition tracks, playlists, accounts, and covers by (provider_id, account_id). Disconnecting an account removes all permission-dependent data, cached metadata, and OS keyring credentials.',
      de: 'Transaktionale SQLite-Migrationen trennen Tracks, Playlists, Konten und Cover strikt nach (provider_id, account_id). Disconnect entfernt alle erlaubnisabhängigen Daten, gecachten Metadaten und OS-Keyring-Credentials.',
    },
  },
  {
    id: 'spotify-compile-isolation',
    category: 'policy',
    enforcement: 'compile-time',
    crateRef: 'crates/providers · crates/core',
    title: {
      en: 'Compile-time Spotify policy isolation & DSP bypass',
      de: 'Compile-Time-Isolation der Spotify-Policy & DSP-Bypass',
    },
    description: {
      en: 'Cargo profiles separate multi-service builds from any spotify-standalone candidate until written Spotify approval (Policy III.5, III.7, III.11) is obtained. Native EQ/DSP is automatically bypassed whenever a provider PolicyGate prohibits audio processing.',
      de: 'Cargo-Profile trennen Mehrdienst-Builds von einem spotify-standalone-Kandidaten bis zur schriftlichen Spotify-Freigabe (Policy III.5, III.7, III.11). Natives EQ/DSP wird automatisch umgangen, sobald ein PolicyGate Audioverarbeitung untersagt.',
    },
  },
  {
    id: 'no-shell-execution',
    category: 'network',
    enforcement: 'enforced-in-code',
    crateRef: 'crates/platform',
    title: {
      en: 'Zero shell command construction from track metadata',
      de: 'Keine Shell-Konstruktion aus Track-Metadaten',
    },
    description: {
      en: 'External links pass strict https:// URL validation and invoke OS launcher APIs directly without shell interpolation, preventing command injection from untrusted track titles or playlist entries.',
      de: 'Externe Links durchlaufen eine strikte https://-Validierung und rufen OS-Launcher direkt ohne Shell-Interpolation auf. Befehlsinjektionen über Track-Titel oder Playlists sind damit ausgeschlossen.',
    },
  },
  {
    id: 'supply-chain-hygiene',
    category: 'supply-chain',
    enforcement: 'ci-and-release',
    crateRef: 'Cargo.toml · deny.toml · sbom/',
    title: {
      en: 'Locked builds, cargo-deny, SBOM & zero silent auto-updates',
      de: 'Locked Builds, cargo-deny, SBOM & keine ungeprüften Auto-Updates',
    },
    description: {
      en: 'Workspace pins dependencies via Cargo.lock, audits licenses and advisories with cargo-deny / cargo-audit, publishes SBOM and release hashes, and never silently downloads or executes unverified binaries.',
      de: 'Der Workspace pinnt Abhängigkeiten per Cargo.lock, prüft Lizenzen und Advisories mit cargo-deny / cargo-audit, liefert SBOM und Release-Hashes und führt niemals ungeprüfte Updates automatisch aus.',
    },
  },
];

export interface StackLayerSpec {
  readonly area: BilingualText;
  readonly technology: string;
  readonly notes: BilingualText;
}

export const TECH_STACK: readonly StackLayerSpec[] = [
  {
    area: { en: 'Language & Workspace', de: 'Sprache & Workspace' },
    technology: 'Rust stable (>= 1.81), Cargo Workspace, Cargo.lock',
    notes: {
      en: 'Single native Rust binary compiled directly to machine code without Electron, Node, or Python runtimes.',
      de: 'Einzelnes natives Rust-Binary direkt in Maschinencode kompiliert, ohne Electron-, Node- oder Python-Laufzeit.',
    },
  },
  {
    area: { en: 'Desktop UI', de: 'Desktop-UI' },
    technology: 'egui 0.31 + eframe + winit + AccessKit',
    notes: {
      en: 'Immediate-mode native UI with virtualized 10k-track lists and keyboard/screen-reader hooks.',
      de: 'Native Immediate-Mode-UI mit virtualisierten 10k-Track-Listen und Tastatur-/Screenreader-Unterstützung.',
    },
  },
  {
    area: { en: 'GPU & Rendering', de: 'GPU & Rendering' },
    technology: 'wgpu 24 (DX12 / Vulkan) · IntegratedGpu preferred',
    notes: {
      en: 'Explicit adapter selection (Auto / Integrated / High performance / Software fallback) with render-on-demand.',
      de: 'Explizite Adapterwahl (Auto / Integrated / High performance / Software-Fallback) mit Render-on-Demand.',
    },
  },
  {
    area: { en: 'Audio Engine', de: 'Audio-Engine' },
    technology: 'Symphonia 0.5 + CPAL 0.15 (WASAPI / ALSA / PipeWire)',
    notes: {
      en: 'CPU decoding (FLAC, MP3, AAC, Ogg/Vorbis, WAV), lock-free ringbuffer, 10-band biquad EQ, ReplayGain.',
      de: 'CPU-Dekodierung (FLAC, MP3, AAC, Ogg/Vorbis, WAV), lock-freier Ringbuffer, 10-Band-Biquad-EQ, ReplayGain.',
    },
  },
  {
    area: { en: 'Networking & Persistence', de: 'Netzwerk & Datenhaltung' },
    technology: 'reqwest (rustls-tls) + Tokio + SQLite (bundled rusqlite)',
    notes: {
      en: 'Strict TLS verification, SSRF guards, account-partitioned SQLite tables, bounded LRU cover cache.',
      de: 'Strikte TLS-Prüfung, SSRF-Schutz, kontopartitionierte SQLite-Tabellen, begrenzter LRU-Cover-Cache.',
    },
  },
  {
    area: { en: 'Secrets & OS Integration', de: 'Secrets & OS-Integration' },
    technology: 'OS Keyring (Windows Credential Manager / Secret Service) + SMTC / MPRIS',
    notes: {
      en: 'Zero plaintext tokens on disk; hardware media keys, sleep/resume hooks, and single-instance lock.',
      de: 'Keine Klartext-Tokens auf Disk; Hardware-Medientasten, Sleep/Resume-Hooks und Single-Instance-Lock.',
    },
  },
];

export interface PlatformTarget {
  readonly id: 'windows-x64' | 'linux-x64';
  readonly name: string;
  readonly tier: 'primary' | 'secondary';
  readonly graphicsBackend: string;
  readonly audioBackend: string;
  readonly mediaIntegration: string;
  readonly packaging: BilingualText;
  readonly requirements: BilingualText;
}

export interface CargoCommandSpec {
  readonly id: string;
  readonly label: BilingualText;
  readonly command: string;
  readonly purpose: BilingualText;
}

export interface BuildAndDownloadInfo {
  readonly projectName: string;
  readonly version: string;
  readonly license: 'MIT';
  readonly rustMinVersion: string;
  readonly repositoryUrl: string;
  readonly homepageUrl: string;
  readonly maintainer: string;
  readonly platforms: readonly PlatformTarget[];
  readonly commands: readonly CargoCommandSpec[];
  readonly licenseSummary: BilingualText;
}

export const BUILD_AND_DOWNLOAD: BuildAndDownloadInfo = {
  projectName: 'native-music-player',
  version: '0.1.0',
  license: 'MIT',
  rustMinVersion: '1.81',
  repositoryUrl: 'https://github.com/ZerologCH/native-music-player',
  homepageUrl: 'https://zerolog.ch/music-player/',
  maintainer: 'ZeroLog Public Good (info@zerolog.ch)',
  platforms: [
    {
      id: 'windows-x64',
      name: 'Windows 11 x64',
      tier: 'primary',
      graphicsBackend: 'wgpu DX12 / Vulkan (IntegratedGpu preferred)',
      audioBackend: 'CPAL / WASAPI',
      mediaIntegration: 'Windows SMTC, Taskbar, optional Opt-in Tray',
      packaging: {
        en: 'Portable ZIP and user-scope installer (no administrator rights required, clean uninstall with optional data-removal dialog, SHA-256 checksums, SBOM).',
        de: 'Portables ZIP und Benutzer-Installer (keine Adminrechte erforderlich, saubere Deinstallation mit optionalem Datenlöschdialog, SHA-256-Prüfsummen, SBOM).',
      },
      requirements: {
        en: 'Windows 11 x64 (or Windows 10 22H2+), DX12 or Vulkan GPU driver (software fallback supported), Rust >= 1.81 + MSVC toolchain for source builds.',
        de: 'Windows 11 x64 (oder Windows 10 22H2+), DX12- oder Vulkan-Treiber (Software-Fallback unterstützt), Rust >= 1.81 + MSVC-Toolchain für Source-Builds.',
      },
    },
    {
      id: 'linux-x64',
      name: 'Linux x64',
      tier: 'secondary',
      graphicsBackend: 'wgpu Vulkan / OpenGL (Wayland & X11)',
      audioBackend: 'CPAL (PipeWire / PulseAudio / ALSA)',
      mediaIntegration: 'MPRIS D-Bus bridge (secondary milestone)',
      packaging: {
        en: 'Source build via Cargo workspace and portable x86_64 archive with SBOM and SHA-256 checksums.',
        de: 'Source-Build über den Cargo-Workspace sowie portables x86_64-Archiv mit SBOM und SHA-256-Prüfsummen.',
      },
      requirements: {
        en: 'Linux x64 with Wayland or X11, libasound2-dev (ALSA), Vulkan/Mesa driver, Rust >= 1.81.',
        de: 'Linux x64 mit Wayland oder X11, libasound2-dev (ALSA), Vulkan-/Mesa-Treiber, Rust >= 1.81.',
      },
    },
  ],
  commands: [
    {
      id: 'fmt-check',
      label: { en: 'Format verification', de: 'Formatierung prüfen' },
      command: 'cargo fmt --all -- --check',
      purpose: {
        en: 'Ensures consistent rustfmt formatting across all 10 workspace crates.',
        de: 'Stellt einheitliche rustfmt-Formatierung über alle 10 Workspace-Crates sicher.',
      },
    },
    {
      id: 'clippy',
      label: { en: 'Strict Clippy lint gate', de: 'Strikter Clippy-Lint-Check' },
      command: 'cargo clippy --workspace --all-targets -- -D warnings',
      purpose: {
        en: 'Treats every compiler and Clippy warning as a build error.',
        de: 'Behandelt jede Compiler- und Clippy-Warnung als Build-Fehler.',
      },
    },
    {
      id: 'test-workspace',
      label: { en: 'Run full Rust test suite', de: 'Vollständige Rust-Testsuite ausführen' },
      command: 'cargo test --workspace',
      purpose: {
        en: 'Runs unit, storage migration, SSRF/PKCE security, audio DSP, and policy-gate regression tests offline.',
        de: 'Führt Unit-, SQLite-Migrations-, SSRF-/PKCE-Sicherheits-, Audio-DSP- und Policy-Gate-Regressionstests offline aus.',
      },
    },
    {
      id: 'build-release',
      label: { en: 'Build locked release binary', de: 'Release-Binary (locked) bauen' },
      command: 'cargo build --release --locked',
      purpose: {
        en: 'Compiles the optimized desktop binary (opt-level=3, thin LTO, stripped symbols) from Cargo.lock.',
        de: 'Kompiliert das optimierte Desktop-Binary (opt-level=3, thin LTO, stripped Symbols) aus Cargo.lock.',
      },
    },
    {
      id: 'run-desktop',
      label: { en: 'Launch native desktop player', de: 'Nativen Desktop-Player starten' },
      command: 'cargo run --release --locked -p native-music-player',
      purpose: {
        en: 'Starts the native egui/wgpu player with iGPU preference and offline Local Library ready out of the box.',
        de: 'Startet den nativen egui/wgpu-Player mit iGPU-Präferenz und sofort nutzbarer Offline-Local-Library.',
      },
    },
    {
      id: 'spotify-isolated',
      label: {
        en: 'Isolated Spotify policy build check',
        de: 'Isolierter Spotify-Policy-Build-Check',
      },
      command: 'cargo check -p nmp-providers --no-default-features --features spotify-standalone',
      purpose: {
        en: 'Verifies compile-time separation required by Spotify Developer Policy III.5 / III.11 prior to written approval.',
        de: 'Prüft die per Spotify Developer Policy III.5 / III.11 erforderliche Compile-Time-Trennung vor schriftlicher Freigabe.',
      },
    },
  ],
  licenseSummary: {
    en: '100% MIT licensed (source code, website, procedural audio engine, and documentation). Free for personal, academic, and commercial use with zero telemetry and zero vendor lock-in.',
    de: 'Zu 100% unter der MIT-Lizenz veröffentlicht (Quellcode, Website, prozedurale Audio-Engine und Dokumentation). Frei für private, akademische und kommerzielle Nutzung ohne Telemetrie und ohne Vendor-Lock-in.',
  },
};
