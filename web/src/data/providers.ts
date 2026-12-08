/**
 * Provider feasibility matrix, policy gates, capabilities, and honest showcase data
 * for the ZeroLog Native Music Player (100% MIT licensed).
 *
 * Every gate status and official source reflects the V2/V3 specification without
 * inventing live streaming capabilities or bypassing provider policies.
 */

export type Locale = 'en' | 'de';

export interface BilingualText {
  readonly en: string;
  readonly de: string;
}

export type ProviderId =
  | 'local'
  | 'radio'
  | 'subsonic'
  | 'jellyfin'
  | 'plex'
  | 'bandcamp'
  | 'youtube'
  | 'spotify'
  | 'apple'
  | 'tidal'
  | 'soundcloud'
  | 'deezer'
  | 'qobuz'
  | 'amazon';

export type ProviderCategory =
  | 'native'
  | 'self-hosted'
  | 'external'
  | 'streaming-gated';

export type GateStatus =
  | 'ready'
  | 'user-server'
  | 'external-only'
  | 'requires-approval'
  | 'blocked';

export type PlaybackBackend =
  | 'NativeAuthorized'
  | 'OfficialSdk'
  | 'RemoteControl'
  | 'Preview'
  | 'ExternalLink'
  | 'Unavailable';

export interface OfficialSource {
  readonly label: string;
  readonly url: string;
}

export interface ProviderSampleTrack {
  readonly id: string;
  readonly title: string;
  readonly artist: string;
  readonly album: string;
  readonly durationSec: number;
  readonly codec?: string;
  readonly sampleRateHz?: number;
  readonly bitrateKbps?: number;
  readonly synthTrackId?: string;
  readonly externalUrl?: string;
  readonly playableInPreview: boolean;
  readonly statusNote?: BilingualText;
}

export interface ProviderRecord {
  readonly id: ProviderId;
  readonly name: string;
  readonly category: ProviderCategory;
  readonly gateStatus: GateStatus;
  readonly playbackBackend: PlaybackBackend;
  readonly adrId: string;
  readonly adrFile: string;
  readonly adrDate: string;
  readonly officialSources: readonly OfficialSource[];
  readonly plannedPath: BilingualText;
  readonly gateSummary: BilingualText;
  readonly authModel: BilingualText;
  readonly regionCh: BilingualText;
  readonly subscription: BilingualText;
  readonly quotas: BilingualText;
  readonly cacheAndBranding: BilingualText;
  readonly multiServiceRule: BilingualText;
  readonly search: boolean;
  readonly library: boolean;
  readonly playlists: boolean;
  readonly likes: boolean;
  readonly seek: boolean;
  readonly backgroundPlayback: boolean;
  readonly dspAllowed: boolean;
  readonly offlineCache: boolean;
  readonly multiServiceQueueAllowed: boolean;
  readonly multiServiceSearchAllowed: boolean;
  readonly sampleTracks: readonly ProviderSampleTrack[];
}

export const PROVIDERS: readonly ProviderRecord[] = [
  {
    id: 'local',
    name: 'Local Library',
    category: 'native',
    gateStatus: 'ready',
    playbackBackend: 'NativeAuthorized',
    adrId: 'ADR-0001',
    adrFile: 'docs/adr/ADR-0001-local-library.md',
    adrDate: '2026-12-07',
    officialSources: [
      {
        label: 'CPAL Rust Audio Output',
        url: 'https://github.com/RustAudio/cpal',
      },
      {
        label: 'egui Immediate-Mode GUI',
        url: 'https://github.com/emilk/egui',
      },
      {
        label: 'egui-wgpu Renderer',
        url: 'https://docs.rs/egui-wgpu/latest/egui_wgpu/',
      },
    ],
    plannedPath: {
      en: 'Full native decoding (FLAC, MP3, AAC, Ogg/Vorbis, Opus, WAV) via Symphonia and CPAL/WASAPI with local SQLite indexing and M3U/M3U8 playlist import.',
      de: 'Vollständige native Dekodierung (FLAC, MP3, AAC, Ogg/Vorbis, Opus, WAV) über Symphonia und CPAL/WASAPI mit lokaler SQLite-Indexierung und M3U/M3U8-Playlist-Import.',
    },
    gateSummary: {
      en: 'Complete native reference implementation. Works fully offline with zero accounts, zero network requests, and full native 10-band EQ / ReplayGain DSP.',
      de: 'Vollständige native Referenzimplementierung. Funktioniert komplett offline ohne Konto, ohne Netzwerkanfragen und mit vollem nativem 10-Band-EQ- und ReplayGain-DSP.',
    },
    authModel: {
      en: 'No authentication required. Uses standard OS file permissions on user-selected folders.',
      de: 'Keine Authentifizierung erforderlich. Nutzt reguläre OS-Dateirechte auf nutzergewählten Ordnern.',
    },
    regionCh: {
      en: 'Unrestricted worldwide, including Switzerland (CH). No regional catalog locks.',
      de: 'Weltweit uneingeschränkt, einschliesslich Schweiz (CH). Keine regionalen Katalogsperren.',
    },
    subscription: {
      en: 'None. Free, 100% MIT-licensed local playback of user-owned audio files.',
      de: 'Keines. Kostenlose, zu 100% MIT-lizenzierte lokale Wiedergabe eigener Audiodateien.',
    },
    quotas: {
      en: 'No API quotas. Bounded only by local disk throughput and configured cover-cache byte limits.',
      de: 'Keine API-Quotas. Nur durch lokalen Datenträgerdurchsatz und konfigurierte Cover-Cache-Limits begrenzt.',
    },
    cacheAndBranding: {
      en: 'Bounded local SQLite metadata index and LRU cover cache under OS user directory. No external branding constraints.',
      de: 'Begrenzter lokaler SQLite-Metadatenindex und LRU-Cover-Cache im OS-Benutzerverzeichnis. Keine fremden Branding-Auflagen.',
    },
    multiServiceRule: {
      en: 'May only share queues or search with other providers whose policy gates explicitly allow combination. Never mixed with Spotify.',
      de: 'Darf Queue oder Suche nur mit anderen Providern teilen, deren Policy-Gates diese Kombination ausdrücklich erlauben. Niemals mit Spotify vermischt.',
    },
    search: true,
    library: true,
    playlists: true,
    likes: true,
    seek: true,
    backgroundPlayback: true,
    dspAllowed: true,
    offlineCache: true,
    multiServiceQueueAllowed: true,
    multiServiceSearchAllowed: true,
    sampleTracks: [
      {
        id: 'synth-01',
        title: 'Alpine Drift',
        artist: 'ZeroLog Synth Lab',
        album: 'Procedural Suite Vol. 1',
        durationSec: 120,
        codec: 'WebAudio PCM',
        sampleRateHz: 48000,
        synthTrackId: 'synth-01',
        playableInPreview: true,
      },
      {
        id: 'synth-02',
        title: 'Lucerne Rain',
        artist: 'ZeroLog Synth Lab',
        album: 'Procedural Suite Vol. 1',
        durationSec: 135,
        codec: 'WebAudio PCM',
        sampleRateHz: 48000,
        synthTrackId: 'synth-02',
        playableInPreview: true,
      },
      {
        id: 'synth-03',
        title: 'Low-Power Pulse',
        artist: 'ZeroLog Synth Lab',
        album: 'Procedural Suite Vol. 1',
        durationSec: 112,
        codec: 'WebAudio PCM',
        sampleRateHz: 48000,
        synthTrackId: 'synth-03',
        playableInPreview: true,
      },
      {
        id: 'synth-04',
        title: 'Aare Horizon',
        artist: 'ZeroLog Synth Lab',
        album: 'Procedural Suite Vol. 1',
        durationSec: 144,
        codec: 'WebAudio PCM',
        sampleRateHz: 48000,
        synthTrackId: 'synth-04',
        playableInPreview: true,
      },
      {
        id: 'synth-05',
        title: 'Glass Vector',
        artist: 'ZeroLog Synth Lab',
        album: 'Procedural Suite Vol. 1',
        durationSec: 108,
        codec: 'WebAudio PCM',
        sampleRateHz: 48000,
        synthTrackId: 'synth-05',
        playableInPreview: true,
      },
      {
        id: 'synth-06',
        title: 'Nocturne in 440',
        artist: 'ZeroLog Synth Lab',
        album: 'Procedural Suite Vol. 1',
        durationSec: 128,
        codec: 'WebAudio PCM',
        sampleRateHz: 48000,
        synthTrackId: 'synth-06',
        playableInPreview: true,
      },
    ],
  },
  {
    id: 'radio',
    name: 'Internet Radio',
    category: 'native',
    gateStatus: 'ready',
    playbackBackend: 'NativeAuthorized',
    adrId: 'ADR-0002',
    adrFile: 'docs/adr/ADR-0002-internet-radio.md',
    adrDate: '2026-12-07',
    officialSources: [
      {
        label: 'RFC 8216 (HTTP Live Streaming / M3U8)',
        url: 'https://datatracker.ietf.org/doc/html/rfc8216',
      },
      {
        label: 'CPAL Rust Audio Output',
        url: 'https://github.com/RustAudio/cpal',
      },
    ],
    plannedPath: {
      en: 'Native playback of user-provided authorized HTTP(S) radio streams and M3U/PLS playlists with strict TLS verification and SSRF protection.',
      de: 'Native Wiedergabe nutzerseitig eingetragener, autorisierter HTTP(S)-Radiostreams und M3U/PLS-Playlists mit strikter TLS-Prüfung und SSRF-Schutz.',
    },
    gateSummary: {
      en: 'Native streaming ready for user-configured authorized stream URLs. Rejects non-HTTP(S) schemes, credentials in URLs, loopback/private IPs, and oversized playlists.',
      de: 'Natives Streaming bereit für nutzerkonfigurierte, autorisierte Stream-URLs. Lehnt Nicht-HTTP(S)-Schemata, URL-Credentials, Loopback-/Privat-IPs und übergrosse Playlists ab.',
    },
    authModel: {
      en: 'Public stream URLs configured by the user; no credentials embedded in playlist URLs.',
      de: 'Öffentliche, vom Nutzer konfigurierte Stream-URLs; keine Zugangsdaten in Playlist-URLs erlaubt.',
    },
    regionCh: {
      en: 'Available in Switzerland (CH); individual broadcaster geo-restrictions depend on the chosen station.',
      de: 'In der Schweiz (CH) verfügbar; einzelne Sender-Geoblocks hängen vom gewählten Radiosender ab.',
    },
    subscription: {
      en: 'None required by the player. Broadcaster terms apply per station.',
      de: 'Kein Abo durch den Player erforderlich. Es gelten die Bedingungen des jeweiligen Senders.',
    },
    quotas: {
      en: 'Bounded stream read buffers, strict connect/read timeouts, and redirect limits prevent runaway traffic.',
      de: 'Begrenzte Stream-Lesepuffer, strikte Connect-/Read-Timeouts und Redirect-Limits verhindern unkontrollierten Datenverkehr.',
    },
    cacheAndBranding: {
      en: 'Live streams are not persisted as offline audio files. Station titles and user bookmarks stay local in SQLite.',
      de: 'Livestreams werden nicht als Offline-Audiodateien gespeichert. Sendernamen und Lesezeichen bleiben lokal in SQLite.',
    },
    multiServiceRule: {
      en: 'Live radio stations can coexist in user-authorized native queues when combined only with Local or self-hosted providers.',
      de: 'Live-Radiosender dürfen nur mit Local oder selbstgehosteten Providern kombiniert werden, sofern alle beteiligten Gates dies zulassen.',
    },
    search: true,
    library: true,
    playlists: true,
    likes: true,
    seek: false,
    backgroundPlayback: true,
    dspAllowed: true,
    offlineCache: false,
    multiServiceQueueAllowed: true,
    multiServiceSearchAllowed: true,
    sampleTracks: [
      {
        id: 'radio-demo-01',
        title: 'User HTTP(S) Radio Stream Slot 01 (Desktop Only)',
        artist: 'Authorized M3U / PLS Station',
        album: 'Live Broadcast: Configure URL in Desktop App',
        durationSec: 0,
        codec: 'HTTP(S) Stream',
        playableInPreview: false,
        statusNote: {
          en: 'Web preview makes zero external network requests. Add authorized HTTP(S) M3U/PLS streams in the native Rust desktop app.',
          de: 'Die Web-Vorschau führt keine externen Netzwerkanfragen aus. Autorisierte HTTP(S)-M3U/PLS-Streams lassen sich in der nativen Rust-Desktop-App hinzufügen.',
        },
      },
      {
        id: 'radio-demo-02',
        title: 'User HTTP(S) Radio Stream Slot 02 (Desktop Only)',
        artist: 'Authorized Broadcaster',
        album: 'Live Broadcast: Strict TLS & SSRF Guard',
        durationSec: 0,
        codec: 'HTTP(S) Stream',
        playableInPreview: false,
        statusNote: {
          en: 'Live radio playback requires the native desktop client; seeking is disabled for live streams.',
          de: 'Live-Radio-Wiedergabe erfordert den nativen Desktop-Client; Seek ist bei Livestreams deaktiviert.',
        },
      },
    ],
  },
  {
    id: 'subsonic',
    name: 'OpenSubsonic / Navidrome',
    category: 'self-hosted',
    gateStatus: 'user-server',
    playbackBackend: 'NativeAuthorized',
    adrId: 'ADR-0003',
    adrFile: 'docs/adr/ADR-0003-opensubsonic-navidrome.md',
    adrDate: '2026-12-07',
    officialSources: [
      {
        label: 'OpenSubsonic API Specification',
        url: 'https://opensubsonic.netlify.app/',
      },
    ],
    plannedPath: {
      en: 'Native HTTP(S) client for user-operated OpenSubsonic and Navidrome servers using salted token authentication and verified streaming endpoints.',
      de: 'Nativer HTTP(S)-Client für nutzerbetriebene OpenSubsonic- und Navidrome-Server mit gesalzener Token-Authentifizierung und verifizierten Streaming-Endpunkten.',
    },
    gateSummary: {
      en: 'User-authorized self-hosted server adapter. Requires the user to supply their own server base URL and credentials stored in the OS keyring.',
      de: 'Nutzerautorisierter Self-Hosted-Adapter. Erfordert eine eigene Server-Basis-URL und im OS-Keyring gespeicherte Zugangsdaten des Nutzers.',
    },
    authModel: {
      en: 'OpenSubsonic token + random salt (or API key where supported) over HTTPS; credentials stored per account in OS keyring and never logged.',
      de: 'OpenSubsonic-Token + zufälliger Salt (oder API-Key soweit unterstützt) über HTTPS; Zugangsdaten pro Konto im OS-Keyring gespeichert und niemals protokolliert.',
    },
    regionCh: {
      en: 'Unrestricted in Switzerland (CH); depends exclusively on the user-controlled server.',
      de: 'In der Schweiz (CH) uneingeschränkt; hängt ausschliesslich vom nutzerkontrollierten Server ab.',
    },
    subscription: {
      en: 'None. Requires a user-operated OpenSubsonic-compatible server (e.g., Navidrome).',
      de: 'Keines. Erfordert einen selbst betriebenen OpenSubsonic-kompatiblen Server (z.B. Navidrome).',
    },
    quotas: {
      en: 'Controlled by the user server. Client enforces pagination, timeouts, and retry backoff.',
      de: 'Durch den eigenen Server gesteuert. Der Client erzwingt Paginierung, Timeouts und Retry-Backoff.',
    },
    cacheAndBranding: {
      en: 'Partitioned SQLite cache per (provider, account) with bounded cover cache and full purge on Disconnect.',
      de: 'Partitionierter SQLite-Cache pro (Provider, Konto) mit begrenztem Cover-Cache und vollständiger Löschung bei Disconnect.',
    },
    multiServiceRule: {
      en: 'Allowed with other user-owned native/self-hosted sources when all involved policy gates permit combination.',
      de: 'Zulässig mit anderen nutzereigenen nativen/selbstgehosteten Quellen, sofern alle beteiligten Policy-Gates die Kombination erlauben.',
    },
    search: true,
    library: true,
    playlists: true,
    likes: true,
    seek: true,
    backgroundPlayback: true,
    dspAllowed: true,
    offlineCache: true,
    multiServiceQueueAllowed: true,
    multiServiceSearchAllowed: true,
    sampleTracks: [
      {
        id: 'subsonic-demo-01',
        title: 'Self-Hosted Catalog Track 01 (Connect Server)',
        artist: 'User Navidrome Instance',
        album: 'OpenSubsonic Library Preview',
        durationSec: 214,
        codec: 'FLAC / HTTP(S)',
        playableInPreview: false,
        statusNote: {
          en: 'Connect your own OpenSubsonic/Navidrome server in the desktop app. No public streaming server is bundled.',
          de: 'Verbinden Sie Ihren eigenen OpenSubsonic-/Navidrome-Server in der Desktop-App. Es ist kein öffentlicher Streaming-Server eingebunden.',
        },
      },
      {
        id: 'subsonic-demo-02',
        title: 'Self-Hosted Catalog Track 02 (Connect Server)',
        artist: 'User Navidrome Instance',
        album: 'OpenSubsonic Library Preview',
        durationSec: 188,
        codec: 'Opus / HTTP(S)',
        playableInPreview: false,
        statusNote: {
          en: 'Requires user-authorized server credentials stored in the desktop OS keyring.',
          de: 'Erfordert nutzerautorisierte Server-Zugangsdaten im Desktop-OS-Keyring.',
        },
      },
    ],
  },
  {
    id: 'jellyfin',
    name: 'Jellyfin',
    category: 'self-hosted',
    gateStatus: 'user-server',
    playbackBackend: 'NativeAuthorized',
    adrId: 'ADR-0004',
    adrFile: 'docs/adr/ADR-0004-jellyfin.md',
    adrDate: '2026-12-07',
    officialSources: [
      {
        label: 'Jellyfin Official Documentation',
        url: 'https://jellyfin.org/docs/',
      },
    ],
    plannedPath: {
      en: 'Native HTTP(S) integration with user-operated Jellyfin servers using MediaBrowser token headers for music search, library browsing, playlists, and audio streaming.',
      de: 'Native HTTP(S)-Integration mit nutzerbetriebenen Jellyfin-Servern über MediaBrowser-Token-Header für Musiksuche, Bibliothek, Playlists und Audiostreaming.',
    },
    gateSummary: {
      en: 'User-authorized self-hosted server adapter. Validates HTTPS endpoints and server permissions before enabling native audio playback.',
      de: 'Nutzerautorisierter Self-Hosted-Adapter. Prüft HTTPS-Endpunkte und Serverberechtigungen vor Freischaltung der nativen Audiowiedergabe.',
    },
    authModel: {
      en: 'Jellyfin API access token stored per account in the OS keyring; transmitted only via Authorization headers over TLS.',
      de: 'Jellyfin-API-Access-Token pro Konto im OS-Keyring gespeichert; Übertragung ausschliesslich über Authorization-Header via TLS.',
    },
    regionCh: {
      en: 'Unrestricted in Switzerland (CH); depends exclusively on the user-controlled Jellyfin server.',
      de: 'In der Schweiz (CH) uneingeschränkt; hängt ausschliesslich vom nutzerkontrollierten Jellyfin-Server ab.',
    },
    subscription: {
      en: 'None. Requires a user-operated Jellyfin server.',
      de: 'Keines. Erfordert einen selbst betriebenen Jellyfin-Server.',
    },
    quotas: {
      en: 'Controlled by the user server; client applies pagination, timeouts, and bounded response limits.',
      de: 'Durch den eigenen Server gesteuert; der Client nutzt Paginierung, Timeouts und begrenzte Antwortgrössen.',
    },
    cacheAndBranding: {
      en: 'Strict SQLite account partitioning, bounded cover cache, and complete credential/cache removal on Disconnect.',
      de: 'Strikte SQLite-Kontotrennung, begrenzter Cover-Cache und vollständige Entfernung von Credentials und Cache bei Disconnect.',
    },
    multiServiceRule: {
      en: 'Allowed with other user-owned native/self-hosted sources when all involved policy gates permit combination.',
      de: 'Zulässig mit anderen nutzereigenen nativen/selbstgehosteten Quellen, sofern alle beteiligten Policy-Gates die Kombination erlauben.',
    },
    search: true,
    library: true,
    playlists: true,
    likes: true,
    seek: true,
    backgroundPlayback: true,
    dspAllowed: true,
    offlineCache: true,
    multiServiceQueueAllowed: true,
    multiServiceSearchAllowed: true,
    sampleTracks: [
      {
        id: 'jellyfin-demo-01',
        title: 'Jellyfin Archive Track 01 (Connect Server)',
        artist: 'User Jellyfin Server',
        album: 'Self-Hosted Music Library',
        durationSec: 236,
        codec: 'FLAC / HTTP(S)',
        playableInPreview: false,
        statusNote: {
          en: 'Connect your own Jellyfin server in the native desktop app to browse and stream your personal library.',
          de: 'Verbinden Sie Ihren eigenen Jellyfin-Server in der nativen Desktop-App, um Ihre persönliche Bibliothek zu durchsuchen und abzuspielen.',
        },
      },
      {
        id: 'jellyfin-demo-02',
        title: 'Jellyfin Archive Track 02 (Connect Server)',
        artist: 'User Jellyfin Server',
        album: 'Self-Hosted Music Library',
        durationSec: 194,
        codec: 'AAC / HTTP(S)',
        playableInPreview: false,
        statusNote: {
          en: 'No external server is contacted by this browser preview.',
          de: 'Diese Browser-Vorschau kontaktiert keinen externen Server.',
        },
      },
    ],
  },
  {
    id: 'plex',
    name: 'Plex',
    category: 'self-hosted',
    gateStatus: 'user-server',
    playbackBackend: 'NativeAuthorized',
    adrId: 'ADR-0005',
    adrFile: 'docs/adr/ADR-0005-plex.md',
    adrDate: '2026-12-07',
    officialSources: [
      {
        label: 'Plex Support & Server Documentation',
        url: 'https://support.plex.tv/',
      },
    ],
    plannedPath: {
      en: 'Optional self-hosted adapter for user-operated Plex Media Servers with verified token authentication and direct audio streaming.',
      de: 'Optionaler Self-Hosted-Adapter für nutzerbetriebene Plex Media Server mit verifizierter Token-Authentifizierung und direktem Audiostreaming.',
    },
    gateSummary: {
      en: 'Optional user-authorized server integration. Requires verifying server protocol, user token scoping, and streaming permissions before activation.',
      de: 'Optionale nutzerautorisierte Server-Integration. Erfordert Prüfung von Serverprotokoll, Token-Scope und Streaming-Rechten vor Aktivierung.',
    },
    authModel: {
      en: 'User-authorized Plex token stored per account in the OS keyring; never embedded or exported.',
      de: 'Nutzerautorisiertes Plex-Token pro Konto im OS-Keyring gespeichert; niemals eingebettet oder exportiert.',
    },
    regionCh: {
      en: 'Available in Switzerland (CH) for user-owned Plex Media Server libraries.',
      de: 'In der Schweiz (CH) für nutzereigene Plex-Media-Server-Bibliotheken verfügbar.',
    },
    subscription: {
      en: 'User-operated Plex Media Server required; advanced server features may depend on Plex Pass.',
      de: 'Eigener Plex Media Server erforderlich; erweiterte Serverfunktionen hängen ggf. von Plex Pass ab.',
    },
    quotas: {
      en: 'Server-bound rate limits; client enforces pagination, request timeouts, and bounded cover caching.',
      de: 'Serverabhängige Limits; der Client erzwingt Paginierung, Timeouts und begrenztes Cover-Caching.',
    },
    cacheAndBranding: {
      en: 'Account-partitioned SQLite metadata and cover cache; Disconnect removes tokens and cached metadata.',
      de: 'Kontopartitionierte SQLite-Metadaten und Cover-Cache; Disconnect entfernt Tokens und zwischengespeicherte Metadaten.',
    },
    multiServiceRule: {
      en: 'Optional self-hosted source; only combinable with Local/self-hosted queues when policy gates allow.',
      de: 'Optionale selbstgehostete Quelle; nur mit Local-/Self-Hosted-Queues kombinierbar, wenn alle Policy-Gates dies zulassen.',
    },
    search: true,
    library: true,
    playlists: true,
    likes: false,
    seek: true,
    backgroundPlayback: true,
    dspAllowed: true,
    offlineCache: false,
    multiServiceQueueAllowed: true,
    multiServiceSearchAllowed: true,
    sampleTracks: [
      {
        id: 'plex-demo-01',
        title: 'Plex Media Library Track 01 (Optional Server)',
        artist: 'User Plex Server',
        album: 'Self-Hosted Plex Catalog',
        durationSec: 205,
        codec: 'FLAC / HTTP(S)',
        playableInPreview: false,
        statusNote: {
          en: 'Optional self-hosted provider. Configure your own Plex Media Server in the desktop app.',
          de: 'Optionaler Self-Hosted-Provider. Konfigurieren Sie Ihren eigenen Plex Media Server in der Desktop-App.',
        },
      },
    ],
  },
  {
    id: 'bandcamp',
    name: 'Bandcamp',
    category: 'external',
    gateStatus: 'external-only',
    playbackBackend: 'ExternalLink',
    adrId: 'ADR-0006',
    adrFile: 'docs/adr/ADR-0006-bandcamp.md',
    adrDate: '2026-12-07',
    officialSources: [
      {
        label: 'Bandcamp Developer Documentation',
        url: 'https://bandcamp.com/developer',
      },
    ],
    plannedPath: {
      en: 'Import user-purchased local audio downloads (FLAC/MP3/WAV) into Local Library plus clearly marked external HTTPS links to Bandcamp pages.',
      de: 'Import selbst gekaufter lokaler Audio-Downloads (FLAC/MP3/WAV) in die lokale Bibliothek sowie klar markierte externe HTTPS-Links zu Bandcamp-Seiten.',
    },
    gateSummary: {
      en: 'External-only for online catalog. No full third-party streaming API is assumed; online items open explicitly in the system browser while purchased files play natively via Local.',
      de: 'Nur extern für den Online-Katalog. Kein vollständiges Drittanbieter-Streaming-API vorausgesetzt; Online-Einträge öffnen explizit im Systembrowser, gekaufte Dateien spielen nativ über Local.',
    },
    authModel: {
      en: 'No scraping or session cookie harvesting. Purchased downloads use local filesystem access; web links open in system browser.',
      de: 'Kein Scraping und kein Auslesen von Browser-Cookies. Gekaufte Downloads nutzen lokalen Dateizugriff; Web-Links öffnen im Systembrowser.',
    },
    regionCh: {
      en: 'Available in Switzerland (CH) via browser and purchased local downloads.',
      de: 'In der Schweiz (CH) über den Browser und gekaufte lokale Downloads verfügbar.',
    },
    subscription: {
      en: 'No subscription required; individual artist/album purchases belong to the user.',
      de: 'Kein Abo erforderlich; gekaufte Alben und Titel gehören dem Nutzer.',
    },
    quotas: {
      en: 'No online streaming API calls made by the app.',
      de: 'Die App führt keine Online-Streaming-API-Aufrufe aus.',
    },
    cacheAndBranding: {
      en: 'External Bandcamp links are visibly labeled as external playback; no unauthorized stream caching.',
      de: 'Externe Bandcamp-Links werden sichtbar als externe Wiedergabe markiert; kein unautorisiertes Stream-Caching.',
    },
    multiServiceRule: {
      en: 'Online Bandcamp links stay isolated as ExternalOnly; user-downloaded files imported into Local follow Local policy.',
      de: 'Online-Bandcamp-Links bleiben als ExternalOnly isoliert; heruntergeladene Dateien in Local folgen den Local-Regeln.',
    },
    search: false,
    library: false,
    playlists: false,
    likes: false,
    seek: false,
    backgroundPlayback: false,
    dspAllowed: false,
    offlineCache: false,
    multiServiceQueueAllowed: false,
    multiServiceSearchAllowed: false,
    sampleTracks: [
      {
        id: 'bandcamp-demo-01',
        title: 'Independent Release Entry (External Link Only)',
        artist: 'Artist Page on Bandcamp',
        album: 'Import Purchased FLAC into Local Library',
        durationSec: 242,
        externalUrl: 'https://bandcamp.com/',
        playableInPreview: false,
        statusNote: {
          en: 'External-only provider: no native streaming API. Open in system browser or drop your purchased FLAC/MP3 files into Local.',
          de: 'Nur externer Provider: kein natives Streaming-API. Im Systembrowser öffnen oder gekaufte FLAC-/MP3-Dateien in Local ablegen.',
        },
      },
    ],
  },
  {
    id: 'youtube',
    name: 'YouTube Music',
    category: 'streaming-gated',
    gateStatus: 'blocked',
    playbackBackend: 'Unavailable',
    adrId: 'ADR-0007',
    adrFile: 'docs/adr/ADR-0007-youtube-music.md',
    adrDate: '2026-12-07',
    officialSources: [
      {
        label: 'YouTube API Services Developer Policies',
        url: 'https://developers.google.com/youtube/terms/developer-policies',
      },
      {
        label: 'YouTube Developer Policies Guide',
        url: 'https://developers.google.com/youtube/terms/developer-policies-guide',
      },
      {
        label: 'ytmusicapi FAQ (Unofficial Feasibility Reference Only, Not Authorization)',
        url: 'https://ytmusicapi.readthedocs.io/en/latest/faq.html',
      },
    ],
    plannedPath: {
      en: 'Native audio streaming is blocked. Only documented official paths are permitted: verified Google OAuth 2.0 PKCE (youtube.readonly) + YouTube Data API v3 metadata, visible official YouTube IFrame Player (controls=1, pauses on hide/background), and official system-browser handoff to music.youtube.com.',
      de: 'Natives Audiostreaming ist blockiert. Ausschliesslich dokumentierte offizielle Pfade sind zulässig: verifiziertes Google OAuth 2.0 PKCE (youtube.readonly) + YouTube Data API v3 Metadaten, sichtbarer offizieller YouTube IFrame Player (controls=1, pausiert beim Ausblenden/Hintergrund) sowie offizielle Systembrowser-Übergabe an music.youtube.com.',
    },
    gateSummary: {
      en: 'BLOCKED for native audio streaming (ADR-002). YouTube Music offers no public native streaming API; ZeroLog excludes all stream extractors and supports official YouTube Music browser handoff plus verification-gated Data API v3 / visible IFrame playback only.',
      de: 'BLOCKIERT für natives Audiostreaming (ADR-002). YouTube Music bietet kein öffentliches natives Streaming-API; ZeroLog schliesst jegliche Stream-Extraktoren aus und unterstützt ausschliesslich offizielle YouTube-Music-Browser-Übergabe sowie verifizierungsgebundene Data-API-v3- und sichtbare IFrame-Wiedergabe.',
    },
    authModel: {
      en: 'OAuth 2.0 Authorization Code + PKCE in system browser with minimal scopes once configured; never asks for Google passwords or reads browser cookies.',
      de: 'OAuth 2.0 Authorization Code + PKCE im Systembrowser mit minimalen Scopes bei Konfiguration; niemals Google-Passwörter abfragen oder Browser-Cookies auslesen.',
    },
    regionCh: {
      en: 'YouTube Music operates in Switzerland (CH), but API playback restrictions apply globally regardless of region.',
      de: 'YouTube Music ist in der Schweiz (CH) verfügbar, die API-Wiedergabebeschränkungen gelten jedoch weltweit unabhängig von der Region.',
    },
    subscription: {
      en: 'YouTube Premium does not authorize arbitrary third-party native audio extraction or background playback outside official player rules.',
      de: 'YouTube Premium autorisiert keine beliebige native Drittanbieter-Audioextraktion oder Hintergrundwiedergabe ausserhalb offizieller Player-Regeln.',
    },
    quotas: {
      en: 'YouTube Data API enforces strict daily unit quotas (default 10,000 units/day; search costs 100 units per call).',
      de: 'Die YouTube Data API erzwingt strenge Tages-Quotas (Standard 10 000 Units/Tag; eine Suche kostet 100 Units).',
    },
    cacheAndBranding: {
      en: 'No persisted YouTube audio files or offline downloads; any official embedded player must remain visible and comply with YouTube branding and minimum-size policies.',
      de: 'Keine persistierten YouTube-Audiodateien oder Offline-Downloads; ein offiziell eingebetteter Player muss sichtbar bleiben und alle YouTube-Branding- und Mindestgrössenregeln einhalten.',
    },
    multiServiceRule: {
      en: 'Isolated view and data store. Never silently falls back to another provider or merges YouTube streams into DSP pipelines.',
      de: 'Isolierte Ansicht und Datenhaltung. Niemals stiller Fallback auf einen anderen Provider und keine Weiterleitung in eigene DSP-Pipelines.',
    },
    search: false,
    library: false,
    playlists: false,
    likes: false,
    seek: false,
    backgroundPlayback: false,
    dspAllowed: false,
    offlineCache: false,
    multiServiceQueueAllowed: false,
    multiServiceSearchAllowed: false,
    sampleTracks: [
      {
        id: 'youtube-roadmap-01',
        title: 'Roadmap: Native Streaming Blocked (ADR-0007)',
        artist: 'YouTube Music Feasibility Gate',
        album: 'No Public Native Full-Streaming API',
        durationSec: 0,
        playableInPreview: false,
        statusNote: {
          en: 'BLOCKED: Full native YouTube Music streaming is not available via public official APIs. Playback buttons remain disabled until an approved visible player path is signed off.',
          de: 'BLOCKIERT: Vollständiges natives YouTube-Music-Streaming ist über öffentliche offizielle APIs nicht verfügbar. Wiedergabeschaltflächen bleiben deaktiviert bis zur Freigabe eines erlaubten sichtbaren Player-Pfads.',
        },
      },
    ],
  },
  {
    id: 'spotify',
    name: 'Spotify',
    category: 'streaming-gated',
    gateStatus: 'requires-approval',
    playbackBackend: 'RemoteControl',
    adrId: 'ADR-0008',
    adrFile: 'docs/adr/ADR-0008-spotify.md',
    adrDate: '2026-12-07',
    officialSources: [
      {
        label: 'Spotify Developer Policy',
        url: 'https://developer.spotify.com/policy',
      },
      {
        label: 'Spotify Web API: Start a User Playback (Connect)',
        url: 'https://developer.spotify.com/documentation/web-api/reference/start-a-users-playback',
      },
      {
        label: 'Spotify Web Playback SDK',
        url: 'https://developer.spotify.com/documentation/web-playback-sdk',
      },
      {
        label: 'Spotify OAuth Authorization Code with PKCE',
        url: 'https://developer.spotify.com/documentation/web-api/tutorials/code-pkce-flow',
      },
    ],
    plannedPath: {
      en: 'Official Spotify Web API + Spotify Connect remote device control (OAuth PKCE); Web Playback SDK or multi-service integration only after written Spotify approval.',
      de: 'Offizielle Spotify Web API + Spotify-Connect-Gerätesteuerung (OAuth PKCE); Web Playback SDK oder Mehrdienst-Integration erst nach schriftlicher Spotify-Freigabe.',
    },
    gateSummary: {
      en: 'Requires written Spotify approval before multi-service shipping (Policy III.5, III.7, III.11). Enforced at compile time via separate Cargo build profiles; Connect is remote control, not native audio.',
      de: 'Erfordert schriftliche Spotify-Freigabe vor Mehrdienst-Auslieferung (Policy III.5, III.7, III.11). Per separatem Cargo-Build-Profil zur Kompilierzeit erzwungen; Connect ist Remote-Control, kein natives Audio.',
    },
    authModel: {
      en: 'OAuth 2.0 Authorization Code with PKCE via system browser and loopback redirect (127.0.0.1); zero client secrets in desktop binaries; tokens isolated in OS keyring.',
      de: 'OAuth 2.0 Authorization Code mit PKCE über Systembrowser und Loopback-Redirect (127.0.0.1); keine Client Secrets im Binary; Tokens isoliert im OS-Keyring.',
    },
    regionCh: {
      en: 'Spotify is available in Switzerland (CH); Development Mode apps are limited to allowlisted test users until Extended Quota approval.',
      de: 'Spotify ist in der Schweiz (CH) verfügbar; Apps im Development Mode sind bis zur Extended-Quota-Freigabe auf freigeschaltete Testkonten begrenzt.',
    },
    subscription: {
      en: 'Spotify Premium is required for Connect playback control endpoints and Web Playback SDK.',
      de: 'Spotify Premium ist für Connect-Wiedergabesteuerung und das Web Playback SDK erforderlich.',
    },
    quotas: {
      en: 'Strict Web API rate limits (HTTP 429 with Retry-After) and Development Mode user caps.',
      de: 'Strikte Web-API-Rate-Limits (HTTP 429 mit Retry-After) sowie Nutzerlimits im Development Mode.',
    },
    cacheAndBranding: {
      en: 'No Spotify audio caching, no EQ/crossfade/mixing/analysis on Spotify audio; mandatory Spotify attribution and back-links on metadata and artwork; full purge on Disconnect.',
      de: 'Kein Spotify-Audio-Cache, kein EQ/Crossfade/Mixing/Analyse auf Spotify-Audio; verpflichtende Spotify-Attribution und Rückverlinkung bei Metadaten/Covern; vollständige Löschung bei Disconnect.',
    },
    multiServiceRule: {
      en: 'STRICTLY ISOLATED (Policy III.5 & III.11): No combined search, no combined queue, no shared distribution with other streaming services without written Spotify approval.',
      de: 'STRIKT ISOLIERT (Policy III.5 & III.11): Keine kombinierte Suche, keine kombinierte Queue und keine gemeinsame Auslieferung mit anderen Diensten ohne schriftliche Spotify-Freigabe.',
    },
    search: false,
    library: false,
    playlists: false,
    likes: false,
    seek: false,
    backgroundPlayback: false,
    dspAllowed: false,
    offlineCache: false,
    multiServiceQueueAllowed: false,
    multiServiceSearchAllowed: false,
    sampleTracks: [
      {
        id: 'spotify-roadmap-01',
        title: 'Roadmap: Written Approval Required (ADR-0008)',
        artist: 'Spotify Developer Policy III.5 / III.11',
        album: 'Connect Remote-Control Only in Separate Build Profile',
        durationSec: 0,
        playableInPreview: false,
        statusNote: {
          en: 'REQUIRES APPROVAL: Spotify multi-service integration is compile-time isolated until written Spotify approval is granted. Connect controls an external official device and never exposes native audio or DSP.',
          de: 'FREIGABE ERFORDERLICH: Die Spotify-Mehrdienst-Integration ist bis zur schriftlichen Spotify-Freigabe per Build-Profil isoliert. Connect steuert ein externes offizielles Gerät und bietet weder natives Audio noch DSP.',
        },
      },
    ],
  },
  {
    id: 'apple',
    name: 'Apple Music',
    category: 'streaming-gated',
    gateStatus: 'requires-approval',
    playbackBackend: 'OfficialSdk',
    adrId: 'ADR-0009',
    adrFile: 'docs/adr/ADR-0009-apple-music.md',
    adrDate: '2026-12-07',
    officialSources: [
      {
        label: 'Apple MusicKit Overview',
        url: 'https://developer.apple.com/musickit/',
      },
      {
        label: 'Apple Music API Documentation',
        url: 'https://developer.apple.com/documentation/applemusicapi',
      },
      {
        label: 'Apple Developer Program License Agreement',
        url: 'https://developer.apple.com/support/terms/apple-developer-program-license-agreement/',
      },
    ],
    plannedPath: {
      en: 'Apple Music API + MusicKit JS inside an explicitly approved isolated SDK host on Windows, or native MusicKit bridge on Apple platforms.',
      de: 'Apple Music API + MusicKit JS in einem explizit freigegebenen, isolierten SDK-Host auf Windows oder native MusicKit-Brücke auf Apple-Plattformen.',
    },
    gateSummary: {
      en: 'Requires Apple Developer Program enrollment, verified MusicKit host compatibility, and architectural decision on Developer Token signing (private keys must never ship inside desktop binaries).',
      de: 'Erfordert Apple-Developer-Program-Registrierung, geprüfte MusicKit-Host-Kompatibilität und Grundsatzentscheid zur Developer-Token-Signatur (Private Keys dürfen niemals im Desktop-Binary ausgeliefert werden).',
    },
    authModel: {
      en: 'Signed Developer Token (JWT) plus Music User Token. Because distributing Apple Media Services Private Keys in a binary is forbidden, any token-signer backend conflicts with the no-cloud rule and must be escalated.',
      de: 'Signiertes Developer-Token (JWT) plus Music User Token. Da Apple Media Services Private Keys nicht im Binary liegen dürfen, steht ein Token-Signer im Konflikt zur No-Cloud-Vorgabe und erfordert Eskalation.',
    },
    regionCh: {
      en: 'Apple Music storefront ch is supported in Switzerland (CH) with active Apple Music subscription.',
      de: 'Der Apple-Music-Storefront ch wird in der Schweiz (CH) mit aktivem Apple-Music-Abo unterstützt.',
    },
    subscription: {
      en: 'Requires paid Apple Developer Program account for developer tokens and active Apple Music subscription for full user playback.',
      de: 'Erfordert kostenpflichtiges Apple-Developer-Program-Konto für Developer-Tokens sowie aktives Apple-Music-Abo für volle Nutzerwiedergabe.',
    },
    quotas: {
      en: 'Apple Music API rate limits and token lifetime caps (max 6 months per signed JWT).',
      de: 'Apple-Music-API-Rate-Limits und maximale Token-Laufzeit (höchstens 6 Monate pro signiertem JWT).',
    },
    cacheAndBranding: {
      en: 'SDK audio remains inside MusicKit (no custom DSP, no local audio caching); Apple branding and attribution guidelines apply.',
      de: 'SDK-Audio verbleibt innerhalb von MusicKit (kein eigenes DSP, kein lokales Audio-Caching); Apple-Branding- und Attributionsregeln gelten.',
    },
    multiServiceRule: {
      en: 'Isolated account, database partition, and playback lease; no cross-provider mixing without verified policy clearance.',
      de: 'Isoliertes Konto, eigene Datenbankpartition und exklusiver Playback-Lease; keine anbieterübergreifende Vermischung ohne geprüfte Freigabe.',
    },
    search: false,
    library: false,
    playlists: false,
    likes: false,
    seek: false,
    backgroundPlayback: false,
    dspAllowed: false,
    offlineCache: false,
    multiServiceQueueAllowed: false,
    multiServiceSearchAllowed: false,
    sampleTracks: [
      {
        id: 'apple-roadmap-01',
        title: 'Roadmap: MusicKit Gate & Key Signer Pending (ADR-0009)',
        artist: 'Apple Music / MusicKit JS',
        album: 'No Private Developer Key in Desktop Binary',
        durationSec: 0,
        playableInPreview: false,
        statusNote: {
          en: 'REQUIRES APPROVAL: Pending Apple Developer enrollment, MusicKit JS host decision, and resolution of the Developer Token signing constraint.',
          de: 'FREIGABE ERFORDERLICH: Wartet auf Apple-Developer-Registrierung, MusicKit-JS-Host-Entscheidung und Klärung der Developer-Token-Signatur.',
        },
      },
    ],
  },
  {
    id: 'tidal',
    name: 'TIDAL',
    category: 'streaming-gated',
    gateStatus: 'requires-approval',
    playbackBackend: 'OfficialSdk',
    adrId: 'ADR-0010',
    adrFile: 'docs/adr/ADR-0010-tidal.md',
    adrDate: '2026-12-07',
    officialSources: [
      {
        label: 'TIDAL API & SDK Overview',
        url: 'https://developer.tidal.com/documentation/api-sdk/api-sdk-overview',
      },
    ],
    plannedPath: {
      en: 'Official TIDAL Web API for catalog/library metadata and the official TIDAL SDK Player as the sole permitted third-party playback path.',
      de: 'Offizielle TIDAL Web API für Katalog-/Bibliotheksmetadaten und der offizielle TIDAL SDK Player als einzig erlaubter Drittanbieter-Wiedergabepfad.',
    },
    gateSummary: {
      en: 'Requires TIDAL developer approval and verification of the official SDK Player inside a Windows-compatible host. Direct raw stream extraction is disallowed.',
      de: 'Erfordert TIDAL-Developer-Freigabe und Prüfung des offiziellen SDK Players in einem Windows-kompatiblen Host. Direkte Stream-Extraktion ist unzulässig.',
    },
    authModel: {
      en: 'OAuth 2.0 Authorization Code with PKCE via system browser; tokens isolated per account in the OS keyring.',
      de: 'OAuth 2.0 Authorization Code mit PKCE über Systembrowser; Tokens pro Konto isoliert im OS-Keyring.',
    },
    regionCh: {
      en: 'TIDAL operates in Switzerland (CH); catalog availability and lossless tiers depend on regional entitlements.',
      de: 'TIDAL ist in der Schweiz (CH) verfügbar; Katalogverfügbarkeit und Lossless-Stufen hängen von regionalen Rechten ab.',
    },
    subscription: {
      en: 'Active TIDAL subscription required for full-length SDK playback.',
      de: 'Aktives TIDAL-Abo für vollständige SDK-Wiedergabe erforderlich.',
    },
    quotas: {
      en: 'Subject to TIDAL Developer API rate limits and per-app quota allocation.',
      de: 'Unterliegt den TIDAL-Developer-API-Rate-Limits und App-spezifischen Quotas.',
    },
    cacheAndBranding: {
      en: 'Audio remains strictly within the official TIDAL SDK Player (no custom DSP routing, no offline audio file caching).',
      de: 'Audio verbleibt strikt im offiziellen TIDAL SDK Player (kein eigenes DSP-Routing, kein Offline-Audio-Caching).',
    },
    multiServiceRule: {
      en: 'Separate namespace, queue, and search until multi-service terms are explicitly verified in ADR-0010.',
      de: 'Getrennter Namespace, getrennte Queue und Suche bis zur ausdrücklichen Prüfung der Mehrdienst-Regeln in ADR-0010.',
    },
    search: false,
    library: false,
    playlists: false,
    likes: false,
    seek: false,
    backgroundPlayback: false,
    dspAllowed: false,
    offlineCache: false,
    multiServiceQueueAllowed: false,
    multiServiceSearchAllowed: false,
    sampleTracks: [
      {
        id: 'tidal-roadmap-01',
        title: 'Roadmap: Official SDK Player Host Required (ADR-0010)',
        artist: 'TIDAL Developer Gate',
        album: 'SDK Player Is the Sole Permitted Playback Path',
        durationSec: 0,
        playableInPreview: false,
        statusNote: {
          en: 'REQUIRES APPROVAL: TIDAL playback is gated on official SDK Player host verification and developer app approval.',
          de: 'FREIGABE ERFORDERLICH: TIDAL-Wiedergabe ist abhängig von der Prüfung des offiziellen SDK-Player-Hosts und der Developer-Freigabe.',
        },
      },
    ],
  },
  {
    id: 'soundcloud',
    name: 'SoundCloud',
    category: 'streaming-gated',
    gateStatus: 'requires-approval',
    playbackBackend: 'Preview',
    adrId: 'ADR-0011',
    adrFile: 'docs/adr/ADR-0011-soundcloud.md',
    adrDate: '2026-12-07',
    officialSources: [
      {
        label: 'SoundCloud Official API Guide',
        url: 'https://developers.soundcloud.com/docs/api/guide',
      },
      {
        label: 'SoundCloud API Rate Limits',
        url: 'https://developers.soundcloud.com/docs/api/rate-limits',
      },
    ],
    plannedPath: {
      en: 'Official SoundCloud API / authorized Widget integration with explicit per-track entitlement checks (distinguishing preview vs. full stream).',
      de: 'Offizielle SoundCloud-API- / autorisierte Widget-Integration mit expliziter Pro-Track-Entitlement-Prüfung (klare Trennung zwischen Vorschau und Volltrack).',
    },
    gateSummary: {
      en: 'Requires approved SoundCloud developer application and verification of current streaming endpoints and track entitlements. Previews are never presented as full tracks.',
      de: 'Erfordert freigegebene SoundCloud-Developer-App sowie Prüfung aktueller Streaming-Endpunkte und Track-Rechte. Vorschauen werden niemals als Volltracks dargestellt.',
    },
    authModel: {
      en: 'OAuth 2.1 / Authorization Code with PKCE via system browser; tokens isolated per account in the OS keyring.',
      de: 'OAuth 2.1 / Authorization Code mit PKCE über Systembrowser; Tokens pro Konto isoliert im OS-Keyring.',
    },
    regionCh: {
      en: 'SoundCloud operates in Switzerland (CH); Go+ and geo-blocked tracks vary by territory.',
      de: 'SoundCloud ist in der Schweiz (CH) verfügbar; Go+- und regional gesperrte Tracks variieren nach Land.',
    },
    subscription: {
      en: 'Free and SoundCloud Go+ tiers yield different track entitlements; full Go+ catalog access requires explicit API entitlement.',
      de: 'Kostenlose Konten und SoundCloud Go+ liefern unterschiedliche Rechte; voller Go+-Katalog erfordert explizite API-Freigabe.',
    },
    quotas: {
      en: 'Enforces SoundCloud daily stream/API request limits (HTTP 429 handling with backoff required).',
      de: 'Erzwingt tägliche SoundCloud-Stream- und API-Limits (HTTP-429-Behandlung mit Backoff erforderlich).',
    },
    cacheAndBranding: {
      en: 'No unauthorized stream downloads or offline caching; SoundCloud attribution and track links preserved.',
      de: 'Keine unautorisierten Stream-Downloads oder Offline-Caches; SoundCloud-Attribution und Track-Links bleiben erhalten.',
    },
    multiServiceRule: {
      en: 'Isolated queue and search until SoundCloud API terms and entitlements are verified live.',
      de: 'Isolierte Queue und Suche bis zur Live-Verifikation der SoundCloud-API-Bedingungen und Entitlements.',
    },
    search: false,
    library: false,
    playlists: false,
    likes: false,
    seek: false,
    backgroundPlayback: false,
    dspAllowed: false,
    offlineCache: false,
    multiServiceQueueAllowed: false,
    multiServiceSearchAllowed: false,
    sampleTracks: [
      {
        id: 'soundcloud-roadmap-01',
        title: 'Roadmap: API App & Entitlement Gate (ADR-0011)',
        artist: 'SoundCloud API / Widget',
        album: 'Preview Clips Never Marked as Full Playback',
        durationSec: 0,
        playableInPreview: false,
        statusNote: {
          en: 'REQUIRES APPROVAL: Pending SoundCloud developer app access and live entitlement verification.',
          de: 'FREIGABE ERFORDERLICH: Wartet auf SoundCloud-Developer-App-Zugang und Live-Prüfung der Track-Entitlements.',
        },
      },
    ],
  },
  {
    id: 'deezer',
    name: 'Deezer',
    category: 'streaming-gated',
    gateStatus: 'blocked',
    playbackBackend: 'Unavailable',
    adrId: 'ADR-0012',
    adrFile: 'docs/adr/ADR-0012-deezer.md',
    adrDate: '2026-12-07',
    officialSources: [
      {
        label: 'Deezer Developers Portal',
        url: 'https://developers.deezer.com/',
      },
      {
        label: 'Deezer Community Manager: API Registration Status',
        url: 'https://en.deezercommunity.com/features-feedback-44/request-for-permission-to-use-the-deezer-api-for-a-commercial-web-application-83619?postid=269448',
      },
    ],
    plannedPath: {
      en: 'Official Deezer API and Partner SDK only if commercial/partner developer access is granted by Deezer.',
      de: 'Offizielle Deezer API und Partner-SDK nur bei Erteilung eines Partner-Entwicklerzugangs durch Deezer.',
    },
    gateSummary: {
      en: 'BLOCKED: New public Deezer developer app registrations are currently closed according to Deezer Community Manager statements. Full streaming is not promised.',
      de: 'BLOCKIERT: Neue öffentliche Deezer-App-Registrierungen sind laut Community Manager derzeit geschlossen. Vollstreaming wird nicht versprochen.',
    },
    authModel: {
      en: 'Blocked pending new app registration or direct Deezer partner agreement.',
      de: 'Blockiert bis zur Wiederöffnung von App-Registrierungen oder direkter Deezer-Partnervereinbarung.',
    },
    regionCh: {
      en: 'Deezer is commercially available in Switzerland (CH), but third-party developer onboarding is closed.',
      de: 'Deezer ist in der Schweiz (CH) regulär verfügbar, das Drittanbieter-Developer-Onboarding ist jedoch geschlossen.',
    },
    subscription: {
      en: 'Partner SDK full playback would require both a Deezer partner agreement and a paid user subscription.',
      de: 'Partner-SDK-Vollwiedergabe würde sowohl einen Deezer-Partnervertrag als auch ein bezahltes Nutzerabo voraussetzen.',
    },
    quotas: {
      en: 'Public API quota limits apply only to legacy registered apps; new registrations unavailable.',
      de: 'Öffentliche API-Quotas gelten nur für bestehende Altanwendungen; Neuregistrierungen nicht verfügbar.',
    },
    cacheAndBranding: {
      en: 'No 30-second previews misrepresented as full tracks; no unauthorized stream capture.',
      de: 'Keine 30-Sekunden-Vorschauen als Volltracks ausgeben; kein unautorisiertes Mitschneiden von Streams.',
    },
    multiServiceRule: {
      en: 'Blocked and isolated. Shown exclusively as a transparent roadmap status.',
      de: 'Blockiert und isoliert. Ausschliesslich als transparenter Roadmap-Status angezeigt.',
    },
    search: false,
    library: false,
    playlists: false,
    likes: false,
    seek: false,
    backgroundPlayback: false,
    dspAllowed: false,
    offlineCache: false,
    multiServiceQueueAllowed: false,
    multiServiceSearchAllowed: false,
    sampleTracks: [
      {
        id: 'deezer-roadmap-01',
        title: 'Roadmap: Developer Registrations Closed (ADR-0012)',
        artist: 'Deezer Partner Gate',
        album: 'Partner Access Required: Playback Unavailable',
        durationSec: 0,
        playableInPreview: false,
        statusNote: {
          en: 'BLOCKED: New Deezer developer app registrations are currently closed. Partner onboarding is required before any integration.',
          de: 'BLOCKIERT: Neue Deezer-App-Registrierungen sind derzeit geschlossen. Vor einer Integration ist ein Partnerzugang erforderlich.',
        },
      },
    ],
  },
  {
    id: 'qobuz',
    name: 'Qobuz',
    category: 'streaming-gated',
    gateStatus: 'requires-approval',
    playbackBackend: 'Unavailable',
    adrId: 'ADR-0013',
    adrFile: 'docs/adr/ADR-0013-qobuz.md',
    adrDate: '2026-12-07',
    officialSources: [
      {
        label: 'Qobuz Partnerships & Partner Access',
        url: 'https://www.qobuz.com/us-en/page/annonceurs-partenariats',
      },
    ],
    plannedPath: {
      en: 'Official Qobuz partner API integration once formal partner credentials, audio-tier rights, and redistribution terms are signed off.',
      de: 'Offizielle Qobuz-Partner-API-Integration erst nach formaler Freigabe von Partner-Zugangsdaten, Audio-Qualitätsrechten und Nutzungsbedingungen.',
    },
    gateSummary: {
      en: 'Requires formal Qobuz partner access. No unofficial or reverse-engineered app secrets are ever used; audio quality tiers are confirmed only after authorization.',
      de: 'Erfordert offiziellen Qobuz-Partnerzugang. Es werden niemals inoffizielle oder extrahierte App-Secrets verwendet; Audioqualitäten erst nach Freigabe bestätigen.',
    },
    authModel: {
      en: 'Official partner authentication flow to be verified upon Qobuz partner onboarding; zero reverse-engineered credentials.',
      de: 'Offizieller Partner-Auth-Flow nach Qobuz-Partner-Onboarding zu prüfen; keine reverse-engineerten Credentials.',
    },
    regionCh: {
      en: 'Qobuz operates in Switzerland (CH), subject to official partner API availability.',
      de: 'Qobuz ist in der Schweiz (CH) verfügbar, vorbehaltlich offizieller Partner-API-Freigabe.',
    },
    subscription: {
      en: 'Requires both official Qobuz partner agreement and active user Qobuz subscription.',
      de: 'Erfordert sowohl offiziellen Qobuz-Partnervertrag als auch aktives Qobuz-Nutzerabo.',
    },
    quotas: {
      en: 'Defined per Qobuz partner agreement; currently unavailable without partner credentials.',
      de: 'Wird im Qobuz-Partnervertrag definiert; ohne Partnerzugang derzeit nicht verfügbar.',
    },
    cacheAndBranding: {
      en: 'No local audio caching or custom DSP until explicitly permitted under Qobuz partner terms.',
      de: 'Kein lokales Audio-Caching und kein eigenes DSP ohne ausdrückliche Erlaubnis im Qobuz-Partnervertrag.',
    },
    multiServiceRule: {
      en: 'Isolated until Qobuz partner terms explicitly clarify multi-service presentation rules.',
      de: 'Isoliert bis Qobuz-Partnerbedingungen die Zulässigkeit im Mehrdienst-Produkt ausdrücklich klären.',
    },
    search: false,
    library: false,
    playlists: false,
    likes: false,
    seek: false,
    backgroundPlayback: false,
    dspAllowed: false,
    offlineCache: false,
    multiServiceQueueAllowed: false,
    multiServiceSearchAllowed: false,
    sampleTracks: [
      {
        id: 'qobuz-roadmap-01',
        title: 'Roadmap: Partner Access Request Pending (ADR-0013)',
        artist: 'Qobuz Partner Gate',
        album: 'No Reverse-Engineered Secrets Permitted',
        durationSec: 0,
        playableInPreview: false,
        statusNote: {
          en: 'REQUIRES APPROVAL: Official Qobuz partner access must be requested and approved before confirming streaming capabilities.',
          de: 'FREIGABE ERFORDERLICH: Offizieller Partnerzugang bei Qobuz muss angefragt und genehmigt werden, bevor Streaming-Funktionen bestätigt werden.',
        },
      },
    ],
  },
  {
    id: 'amazon',
    name: 'Amazon Music',
    category: 'streaming-gated',
    gateStatus: 'requires-approval',
    playbackBackend: 'Unavailable',
    adrId: 'ADR-0014',
    adrFile: 'docs/adr/ADR-0014-amazon-music.md',
    adrDate: '2026-12-07',
    officialSources: [
      {
        label: 'Amazon Music Web API v2 Overview',
        url: 'https://developer.amazon.com/docs/music/API_web_overview_v2.html',
      },
      {
        label: 'Login with Amazon (LWA) for Amazon Music API',
        url: 'https://developer.amazon.com/docs/music/API_web_LWA.html',
      },
    ],
    plannedPath: {
      en: 'Official Amazon Music Web API v2 with Login with Amazon (LWA) and authorized playback integration after Business Development approval.',
      de: 'Offizielle Amazon Music Web API v2 mit Login with Amazon (LWA) und autorisierter Playback-Integration nach Business-Development-Freigabe.',
    },
    gateSummary: {
      en: 'Requires Amazon Music Business Development approval and verification of device, region, and subscription tier restrictions before live integration.',
      de: 'Erfordert Amazon-Music-Business-Development-Zugang und Freigabe sowie Prüfung von Geräte-, Regions- und Abo-Limits vor Live-Integration.',
    },
    authModel: {
      en: 'Login with Amazon (LWA) OAuth flow once Business Development client credentials and approved redirect configuration are issued.',
      de: 'Login-with-Amazon-(LWA)-OAuth-Flow nach Erteilung freigegebener Business-Development-Client-Zugänge und Redirect-Konfiguration.',
    },
    regionCh: {
      en: 'Amazon Music operates in Switzerland (CH) with catalog and tier rules dependent on Amazon marketplace and partner approval.',
      de: 'Amazon Music ist in der Schweiz (CH) verfügbar; Katalog- und Tarifregeln hängen von Marktplatz und Partnerfreigabe ab.',
    },
    subscription: {
      en: 'Depends on Amazon Prime / Amazon Music Unlimited tier and approved device class entitlements.',
      de: 'Hängt von Amazon Prime / Amazon Music Unlimited sowie den freigegebenen Geräteklassen-Rechten ab.',
    },
    quotas: {
      en: 'Defined per Amazon Music Web API v2 partner onboarding.',
      de: 'Werden im Rahmen des Amazon-Music-Web-API-v2-Partner-Onboardings festgelegt.',
    },
    cacheAndBranding: {
      en: 'Strict Amazon branding and DRM playback rules; no local audio caching or custom DSP on Amazon streams.',
      de: 'Strikte Amazon-Branding- und DRM-Wiedergaberegeln; kein lokales Audio-Caching und kein eigenes DSP auf Amazon-Streams.',
    },
    multiServiceRule: {
      en: 'Isolated until Amazon Music Business Development confirms permitted multi-service UI rules.',
      de: 'Isoliert bis Amazon Music Business Development zulässige Mehrdienst-UI-Regeln ausdrücklich bestätigt.',
    },
    search: false,
    library: false,
    playlists: false,
    likes: false,
    seek: false,
    backgroundPlayback: false,
    dspAllowed: false,
    offlineCache: false,
    multiServiceQueueAllowed: false,
    multiServiceSearchAllowed: false,
    sampleTracks: [
      {
        id: 'amazon-roadmap-01',
        title: 'Roadmap: Business Development Approval Required (ADR-0014)',
        artist: 'Amazon Music Web API v2',
        album: 'LWA & Authorized Playback Gate Pending',
        durationSec: 0,
        playableInPreview: false,
        statusNote: {
          en: 'REQUIRES APPROVAL: Amazon Music Web API v2 requires Business Development onboarding and approval before playback can be enabled.',
          de: 'FREIGABE ERFORDERLICH: Amazon Music Web API v2 erfordert Business-Development-Onboarding und Freigabe vor Aktivierung der Wiedergabe.',
        },
      },
    ],
  },
];

export const PROVIDER_MAP: Readonly<Record<ProviderId, ProviderRecord>> =
  PROVIDERS.reduce(
    (acc, provider) => {
      acc[provider.id] = provider;
      return acc;
    },
    {} as Record<ProviderId, ProviderRecord>,
  );

export function getProviderById(id: ProviderId): ProviderRecord {
  return PROVIDER_MAP[id];
}

export function getProvidersByCategory(
  category: ProviderCategory,
): ProviderRecord[] {
  return PROVIDERS.filter((provider) => provider.category === category);
}

export function isPlaybackAvailableInWebPreview(
  provider: ProviderRecord,
): boolean {
  return (
    provider.id === 'local' &&
    provider.gateStatus === 'ready' &&
    provider.playbackBackend === 'NativeAuthorized'
  );
}

export interface ProviderGateCounts {
  readonly total: number;
  readonly ready: number;
  readonly userServer: number;
  readonly externalOnly: number;
  readonly requiresApproval: number;
  readonly blocked: number;
}

export function getProviderGateCounts(): ProviderGateCounts {
  let ready = 0;
  let userServer = 0;
  let externalOnly = 0;
  let requiresApproval = 0;
  let blocked = 0;

  for (const provider of PROVIDERS) {
    switch (provider.gateStatus) {
      case 'ready':
        ready += 1;
        break;
      case 'user-server':
        userServer += 1;
        break;
      case 'external-only':
        externalOnly += 1;
        break;
      case 'requires-approval':
        requiresApproval += 1;
        break;
      case 'blocked':
        blocked += 1;
        break;
    }
  }

  return {
    total: PROVIDERS.length,
    ready,
    userServer,
    externalOnly,
    requiresApproval,
    blocked,
  };
}
