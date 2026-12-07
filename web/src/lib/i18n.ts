import {
  createContext,
  createElement,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from 'react';

export type Lang = 'en' | 'de';

export const LANG_STORAGE_KEY = 'zl_nmp_lang';
export const LEGACY_LANG_STORAGE_KEY = 'zl-lang';

export type ProviderFeasibilityStatus =
  | 'NativeAuthorized'
  | 'UserAuthorizedServer'
  | 'RemoteControl'
  | 'Preview'
  | 'ExternalLink'
  | 'Blocked / Roadmap';

export type PolicyStatusKey =
  | 'ApprovedNative'
  | 'UserAuthorizedServer'
  | 'ExternalOnly'
  | 'RequiresApproval'
  | 'Blocked';

export function getInitialLang(search?: string): Lang {
  if (typeof window !== 'undefined') {
    const params = new URLSearchParams(search ?? window.location.search);
    const paramLang = params.get('lang');
    if (paramLang === 'en' || paramLang === 'de') {
      return paramLang;
    }
    try {
      const stored = window.localStorage.getItem(LANG_STORAGE_KEY);
      if (stored === 'en' || stored === 'de') {
        return stored;
      }
      const legacy = window.localStorage.getItem(LEGACY_LANG_STORAGE_KEY);
      if (legacy === 'en' || legacy === 'de') {
        return legacy;
      }
    } catch {
      // Ignore storage access errors in restricted browsing contexts.
    }
  }
  return 'en';
}

export function persistLang(lang: Lang): void {
  if (typeof document !== 'undefined') {
    document.documentElement.lang = lang === 'de' ? 'de-CH' : 'en';
  }
  if (typeof window !== 'undefined') {
    try {
      window.localStorage.setItem(LANG_STORAGE_KEY, lang);
    } catch {
      // Ignore storage access errors in restricted browsing contexts.
    }
  }
}

export interface Translations {
  brandSubtitle: string;
  skipToContent: string;
  nav: {
    playerPreview: string;
    providersAdrs: string;
    architectureSecurity: string;
    downloadsBuild: string;
    backToPublicGood: string;
    publicGood: string;
    openMenu: string;
    closeMenu: string;
    switchLang: string;
    themeLabel: string;
    themeSystem: string;
    themeLight: string;
    themeDark: string;
    switchThemeToDark: string;
    switchThemeToLight: string;
    switchThemeToSystem: string;
    primaryNavAria: string;
  };
  badges: {
    mitLicense: string;
    zeroTelemetry: string;
    localOnly: string;
    rustNative: string;
  };
  player: {
    heading: string;
    subtitle: string;
    webPreviewNotice: string;
    layouts: {
      label: string;
      library: string;
      libraryShort: string;
      libraryDesc: string;
      discovery: string;
      discoveryShort: string;
      discoveryDesc: string;
      classic: string;
      classicShort: string;
      classicDesc: string;
      preserveStateNote: string;
    };
    sources: {
      heading: string;
      allTracks: string;
      localFiles: string;
      synthTestTracks: string;
      radioStreams: string;
      playlists: string;
      artists: string;
      albums: string;
      dropTitle: string;
      dropSubtitle: string;
      chooseAudioFiles: string;
      clearLocalFiles: string;
      loadedLocalFiles: string;
      builtInMitTracksHeading: string;
      builtInMitTracksNote: string;
      searchPlaceholder: string;
      noTracksMatch: string;
      resetFilters: string;
    };
    transport: {
      play: string;
      pause: string;
      stop: string;
      previous: string;
      next: string;
      seek: string;
      shuffle: string;
      shuffleOn: string;
      shuffleOff: string;
      repeat: string;
      repeatOff: string;
      repeatOne: string;
      repeatAll: string;
      volume: string;
      mute: string;
      unmute: string;
      nowPlaying: string;
      noTrackSelected: string;
      stateIdle: string;
      stateLoading: string;
      statePlaying: string;
      statePaused: string;
      stateBuffering: string;
      stateEnded: string;
      stateError: string;
      addToQueue: string;
      playNext: string;
      openExternal: string;
    };
    queue: {
      title: string;
      upNext: string;
      empty: string;
      clear: string;
      remove: string;
      moveUp: string;
      moveDown: string;
      countLabel: string;
      singleProviderPolicyTitle: string;
      singleProviderPolicyBody: string;
    };
    eq: {
      title: string;
      enable: string;
      disable: string;
      resetFlat: string;
      replayGain: string;
      replayGainHint: string;
      nativeOnlyBadge: string;
      nativeOnlyPolicyTitle: string;
      nativeOnlyPolicyBody: string;
      bypassedBanner: string;
      activeBanner: string;
      presetsLabel: string;
      presetFlat: string;
      presetWarmBass: string;
      presetVocal: string;
      presetAcoustic: string;
      presetStudio: string;
      bandAriaSuffix: string;
    };
    appearance: {
      densityLabel: string;
      densityComfortable: string;
      densityCompact: string;
      fontScaleLabel: string;
      fontScaleSmall: string;
      fontScaleNormal: string;
      fontScaleLarge: string;
      sidebarCollapse: string;
      sidebarExpand: string;
      queueToggle: string;
      eqToggle: string;
      accountsToggle: string;
      diagnosticsToggle: string;
    };
    accounts: {
      drawerTitle: string;
      drawerSubtitle: string;
      connect: string;
      disconnect: string;
      disconnectPurgeHint: string;
      close: string;
      statusConnected: string;
      statusDisconnected: string;
      statusNeedsRefresh: string;
      statusRestricted: string;
      statusBlocked: string;
      browserPreviewNotice: string;
      partitionedStorageNote: string;
    };
    diagnostics: {
      title: string;
      subtitle: string;
      audioEngine: string;
      audioEngineValue: string;
      sampleRate: string;
      activeProvider: string;
      playbackBackend: string;
      dspPipeline: string;
      dspEnabled: string;
      dspBypassed: string;
      gpuPreference: string;
      gpuAuto: string;
      gpuIntegrated: string;
      gpuHighPerformance: string;
      gpuSoftware: string;
      renderPolicy: string;
      renderPolicyValue: string;
      textureCache: string;
      sessionPolicy: string;
      sessionPolicyValue: string;
      telemetry: string;
      telemetryValue: string;
    };
    table: {
      colIndex: string;
      colTitle: string;
      colArtist: string;
      colAlbum: string;
      colFormat: string;
      colProvider: string;
      colDuration: string;
      colActions: string;
    };
  };
  providers: {
    heading: string;
    subtitle: string;
    complianceBannerTitle: string;
    complianceBannerBody: string;
    filterAll: string;
    searchPlaceholder: string;
    noMatch: string;
    colProvider: string;
    colPlaybackMode: string;
    colPolicyStatus: string;
    colAuth: string;
    colCapabilities: string;
    colDspCache: string;
    colAdr: string;
    viewAdr: string;
    closeAdr: string;
    adrDrawerTitle: string;
    adrContext: string;
    adrDecision: string;
    adrConsequences: string;
    adrReferences: string;
    capabilityLabels: {
      search: string;
      library: string;
      playlists: string;
      seek: string;
      dspAllowed: string;
      offlineCache: string;
      multiServiceQueue: string;
      attributionRequired: string;
    };
    statusLabels: Record<ProviderFeasibilityStatus, string>;
    statusDescriptions: Record<ProviderFeasibilityStatus, string>;
    policyStatusLabels: Record<PolicyStatusKey, string>;
    legendHeading: string;
    yes: string;
    no: string;
  };
  architecture: {
    heading: string;
    subtitle: string;
    cratesHeading: string;
    cratesSubtitle: string;
    gpuHeading: string;
    gpuBody: string;
    audioHeading: string;
    audioBody: string;
    storageHeading: string;
    storageBody: string;
    securityHeading: string;
    securitySubtitle: string;
    securityGuarantees: {
      oauthTitle: string;
      oauthBody: string;
      keyringTitle: string;
      keyringBody: string;
      ssrfTitle: string;
      ssrfBody: string;
      isolationTitle: string;
      isolationBody: string;
      noDrmBypassTitle: string;
      noDrmBypassBody: string;
      zeroTelemetryTitle: string;
      zeroTelemetryBody: string;
    };
    benchmarksHeading: string;
    benchmarksSubtitle: string;
    benchmarksDisclaimer: string;
    privacyTitle: string;
    privacyBody: string;
    licenseTitle: string;
    licenseBody: string;
  };
  downloads: {
    heading: string;
    subtitle: string;
    platformsHeading: string;
    linuxTitle: string;
    linuxNotes: string;
    windowsTitle: string;
    windowsNotes: string;
    macosTitle: string;
    macosNotes: string;
    buildHeading: string;
    buildSubtitle: string;
    prereqsTitle: string;
    commandsTitle: string;
    featureFlagsTitle: string;
    featureFlagsBody: string;
    verifyHeading: string;
    verifyBody: string;
    copyCommand: string;
    copied: string;
    mitLicenseNotice: string;
    sbomNotice: string;
    sourceRepoLabel: string;
    publicGoodLabel: string;
  };
  footer: {
    tagline: string;
    mitNotice: string;
    privacyNotice: string;
    publicGood: string;
    repository: string;
    statusJson: string;
  };
}

export const TRANSLATIONS: Record<Lang, Translations> = {
  en: {
    brandSubtitle: 'Native Music Player',
    skipToContent: 'Skip to main content',
    nav: {
      playerPreview: 'Player Preview',
      providersAdrs: 'Providers & ADRs',
      architectureSecurity: 'Architecture & Security',
      downloadsBuild: 'Downloads & Build',
      backToPublicGood: 'Back to Public Good',
      publicGood: 'Public Good',
      openMenu: 'Open navigation menu',
      closeMenu: 'Close navigation menu',
      switchLang: 'Switch language',
      themeLabel: 'Theme',
      themeSystem: 'System',
      themeLight: 'Light',
      themeDark: 'Dark',
      switchThemeToDark: 'Switch to dark theme',
      switchThemeToLight: 'Switch to light theme',
      switchThemeToSystem: 'Follow system theme',
      primaryNavAria: 'Primary navigation',
    },
    badges: {
      mitLicense: 'MIT License',
      zeroTelemetry: 'Zero Telemetry',
      localOnly: '100% Local Processing',
      rustNative: 'Rust · egui/wgpu · Symphonia',
    },
    player: {
      heading: 'Interactive Player Preview',
      subtitle:
        'Test all 3 switchable desktop layouts, local audio file playback, built-in MIT synth test tracks, 10-band EQ policy enforcement, and queue isolation directly in your browser.',
      webPreviewNotice:
        'Browser preview runs 100% locally via Web Audio API with zero server uploads. The native desktop binary uses Rust, egui/eframe, wgpu (iGPU-preferred), Symphonia, and cpal.',
      layouts: {
        label: 'Layout',
        library: 'Library',
        libraryShort: 'Library',
        libraryDesc: 'Spotify-inspired sidebar, playlists, and dense track table',
        discovery: 'Discovery',
        discoveryShort: 'Discovery',
        discoveryDesc: 'YouTube-inspired visual card grid and category filter rail',
        classic: 'Classic',
        classicShort: 'Classic',
        classicDesc: 'VLC-inspired menu strip, compact table, and docked playlist',
        preserveStateNote:
          'Switching layouts preserves your queue, playback position, and active search query.',
      },
      sources: {
        heading: 'Sources',
        allTracks: 'All Tracks',
        localFiles: 'Local Audio Files',
        synthTestTracks: 'MIT Synth Test Tracks',
        radioStreams: 'Internet Radio',
        playlists: 'Playlists',
        artists: 'Artists',
        albums: 'Albums',
        dropTitle: 'Drop local audio files here (FLAC, MP3, WAV, OGG, M4A)',
        dropSubtitle: 'Decoded strictly inside your browser; never uploaded to any server.',
        chooseAudioFiles: 'Choose audio files',
        clearLocalFiles: 'Clear local files',
        loadedLocalFiles: 'Local files loaded',
        builtInMitTracksHeading: 'Built-in MIT Synth Test Tracks',
        builtInMitTracksNote:
          'Procedurally synthesized in-browser with Web Audio API under the MIT license for zero-network verification.',
        searchPlaceholder: 'Filter tracks, artists, albums, or codecs...',
        noTracksMatch: 'No tracks match your current filter.',
        resetFilters: 'Reset filters',
      },
      transport: {
        play: 'Play',
        pause: 'Pause',
        stop: 'Stop',
        previous: 'Previous track',
        next: 'Next track',
        seek: 'Seek playback position',
        shuffle: 'Shuffle',
        shuffleOn: 'Shuffle enabled',
        shuffleOff: 'Shuffle disabled',
        repeat: 'Repeat',
        repeatOff: 'Repeat off',
        repeatOne: 'Repeat current track',
        repeatAll: 'Repeat queue',
        volume: 'Volume',
        mute: 'Mute',
        unmute: 'Unmute',
        nowPlaying: 'Now Playing',
        noTrackSelected: 'Select a track or drop local audio to start playback',
        stateIdle: 'Idle',
        stateLoading: 'Loading',
        statePlaying: 'Playing',
        statePaused: 'Paused',
        stateBuffering: 'Buffering',
        stateEnded: 'Ended',
        stateError: 'Playback error',
        addToQueue: 'Add to queue',
        playNext: 'Play next',
        openExternal: 'Open externally',
      },
      queue: {
        title: 'Playback Queue',
        upNext: 'Up Next',
        empty: 'Queue is empty. Select a track to populate the active provider queue.',
        clear: 'Clear queue',
        remove: 'Remove from queue',
        moveUp: 'Move up',
        moveDown: 'Move down',
        countLabel: 'tracks',
        singleProviderPolicyTitle: 'Single-Provider Queue Isolation',
        singleProviderPolicyBody:
          'PolicyGate enforces strict per-provider queues. Tracks from restricted third-party providers are never mixed into the same queue.',
      },
      eq: {
        title: '10-Band Equalizer',
        enable: 'Enable 10-Band EQ',
        disable: 'Disable 10-Band EQ',
        resetFlat: 'Reset flat (0 dB)',
        replayGain: 'ReplayGain normalization',
        replayGainHint: 'Applies track ReplayGain metadata on native-authorized streams.',
        nativeOnlyBadge: 'Native-Only Policy',
        nativeOnlyPolicyTitle: 'Native-Only DSP Policy Enforcement',
        nativeOnlyPolicyBody:
          'The 10-band biquad EQ (31 Hz to 16 kHz) and ReplayGain pipeline run exclusively on NativeAuthorized local files and UserAuthorizedServer streams. Third-party SDK, RemoteControl, and Preview providers strictly bypass DSP to comply with provider Terms of Service.',
        bypassedBanner:
          'DSP bypassed: active provider policy forbids audio signal modification.',
        activeBanner: 'DSP active: 10-band biquad filter bank applied locally.',
        presetsLabel: 'Preset',
        presetFlat: 'Flat',
        presetWarmBass: 'Warm Bass',
        presetVocal: 'Vocal Clarity',
        presetAcoustic: 'Acoustic',
        presetStudio: 'Studio Reference',
        bandAriaSuffix: 'gain in decibels',
      },
      appearance: {
        densityLabel: 'Density',
        densityComfortable: 'Comfortable',
        densityCompact: 'Compact',
        fontScaleLabel: 'Font scale',
        fontScaleSmall: '90%',
        fontScaleNormal: '100%',
        fontScaleLarge: '112%',
        sidebarCollapse: 'Collapse sidebar',
        sidebarExpand: 'Expand sidebar',
        queueToggle: 'Queue',
        eqToggle: '10-Band EQ',
        accountsToggle: 'Accounts',
        diagnosticsToggle: 'Diagnostics',
      },
      accounts: {
        drawerTitle: 'Provider Accounts',
        drawerSubtitle:
          'Each provider runs in an isolated account scope with OS keyring credentials and complete local purge on disconnect.',
        connect: 'Connect',
        disconnect: 'Disconnect & Purge',
        disconnectPurgeHint:
          'Removes OAuth tokens from OS keyring and purges partitioned SQLite metadata and cover cache for this account.',
        close: 'Close drawer',
        statusConnected: 'Connected',
        statusDisconnected: 'Disconnected',
        statusNeedsRefresh: 'Needs refresh',
        statusRestricted: 'Restricted',
        statusBlocked: 'Blocked / Roadmap',
        browserPreviewNotice:
          'In the browser preview, account toggles simulate provider policy states without making third-party network calls.',
        partitionedStorageNote:
          'Desktop storage partitions every table by (provider_id, account_id). No cross-provider metadata mixing.',
      },
      diagnostics: {
        title: 'Engine & GPU Diagnostics',
        subtitle:
          'Live runtime inspection mirroring the desktop nmp-gpu and nmp-audio diagnostics panel.',
        audioEngine: 'Audio Engine',
        audioEngineValue: 'Web Audio API (Preview) / Symphonia + cpal (Desktop)',
        sampleRate: 'Sample Rate',
        activeProvider: 'Active Provider',
        playbackBackend: 'Playback Backend',
        dspPipeline: 'DSP Pipeline',
        dspEnabled: 'Active (NativeAuthorized)',
        dspBypassed: 'Bypassed by PolicyGate',
        gpuPreference: 'GPU Preference',
        gpuAuto: 'Auto (iGPU-first)',
        gpuIntegrated: 'Integrated GPU',
        gpuHighPerformance: 'High Performance',
        gpuSoftware: 'Software Fallback',
        renderPolicy: 'Render Policy',
        renderPolicyValue: 'Render-on-demand (0% idle repaint)',
        textureCache: 'Artwork Texture Cache',
        sessionPolicy: 'Restart Autoplay Policy',
        sessionPolicyValue: 'Disabled (autoplay_on_restart = false)',
        telemetry: 'Telemetry & Analytics',
        telemetryValue: 'None (0 outbound tracking requests)',
      },
      table: {
        colIndex: '#',
        colTitle: 'Title',
        colArtist: 'Artist',
        colAlbum: 'Album',
        colFormat: 'Format',
        colProvider: 'Provider',
        colDuration: 'Duration',
        colActions: 'Actions',
      },
    },
    providers: {
      heading: 'Multi-Provider Feasibility Matrix & ADRs',
      subtitle:
        'Honest, legally compliant architecture for 14 music sources. Every provider declares its verified playback backend, policy gates, and formal Architecture Decision Record.',
      complianceBannerTitle: 'Strict ToS Compliance: No DRM Bypass or Unofficial Scraping',
      complianceBannerBody:
        'ZeroLog Native Music Player blocks unauthorized stream extraction and DRM circumvention, and isolates restricted third-party catalogs in separate queues. Where a provider restricts third-party playback, the policy gate enforces RemoteControl, Preview, ExternalLink, or Blocked / Roadmap explicitly.',
      filterAll: 'All statuses',
      searchPlaceholder: 'Search providers, auth models, or ADR references...',
      noMatch: 'No providers match the active filter criteria.',
      colProvider: 'Provider',
      colPlaybackMode: 'Playback Mode',
      colPolicyStatus: 'Policy Gate',
      colAuth: 'Auth Model',
      colCapabilities: 'Capabilities',
      colDspCache: 'DSP & Cache',
      colAdr: 'ADR',
      viewAdr: 'View ADR',
      closeAdr: 'Close ADR drawer',
      adrDrawerTitle: 'Architecture Decision Record',
      adrContext: 'Context',
      adrDecision: 'Decision',
      adrConsequences: 'Consequences & Policy Gates',
      adrReferences: 'References',
      capabilityLabels: {
        search: 'Search',
        library: 'Library',
        playlists: 'Playlists',
        seek: 'Seek',
        dspAllowed: 'DSP / EQ',
        offlineCache: 'Offline Cache',
        multiServiceQueue: 'Multi-Queue',
        attributionRequired: 'Attribution',
      },
      statusLabels: {
        NativeAuthorized: 'NativeAuthorized',
        UserAuthorizedServer: 'UserAuthorizedServer',
        RemoteControl: 'RemoteControl',
        Preview: 'Preview',
        ExternalLink: 'ExternalLink',
        'Blocked / Roadmap': 'Blocked / Roadmap',
      },
      statusDescriptions: {
        NativeAuthorized:
          'Direct native Symphonia decoding of user-owned local files or authorized open internet radio streams with full 10-band EQ and ReplayGain support.',
        UserAuthorizedServer:
          'Direct streaming from a self-hosted personal media server (Subsonic/OpenSubsonic, Jellyfin, Plex) explicitly authorized by the server owner.',
        RemoteControl:
          'Playback controlled via official remote device APIs (such as Spotify Connect) without intercepting audio buffers or applying local DSP.',
        Preview:
          'Official catalog discovery and bounded 30-second preview playback where full-track native streaming is restricted by provider terms.',
        ExternalLink:
          'Metadata browsing or collection reference with strict HTTPS handoff to the official provider app or website; no unauthorized stream extraction.',
        'Blocked / Roadmap':
          'Intentionally blocked until official partner approval, compliant SDK availability, or explicit written authorization is obtained.',
      },
      policyStatusLabels: {
        ApprovedNative: 'Approved Native',
        UserAuthorizedServer: 'User-Authorized Server',
        ExternalOnly: 'External Only',
        RequiresApproval: 'Requires Approval',
        Blocked: 'Blocked',
      },
      legendHeading: 'Playback Mode & Policy Definitions',
      yes: 'Allowed',
      no: 'Forbidden',
    },
    architecture: {
      heading: 'Architecture, Performance & Security',
      subtitle:
        'A modular 10-crate Rust workspace engineered for instant startup, low idle RAM, integrated-GPU efficiency, and verifiable security boundaries.',
      cratesHeading: 'Modular Rust Workspace (10 Crates)',
      cratesSubtitle:
        'Clear separation between domain core, policy gates, GPU adapter management, lock-free audio DSP, partitioned SQLite storage, OAuth2 PKCE auth, and egui views.',
      gpuHeading: 'iGPU-First wgpu Rendering & Render-on-Demand',
      gpuBody:
        'nmp-gpu prefers integrated GPUs by default (avoiding unnecessary discrete GPU wakeups on laptops), enforces a bounded LRU RGBA texture cache for album artwork, and uses render-on-demand repaints so idle CPU and GPU usage stay near zero.',
      audioHeading: 'Lock-Free Symphonia Audio Engine & Policy-Gated DSP',
      audioBody:
        'nmp-audio decodes FLAC, MP3, AAC, Ogg/Vorbis, and WAV natively via pure-Rust Symphonia into a bounded atomic SPSC ring buffer. The 10-band biquad EQ and ReplayGain stage execute only when MultiServicePolicy::can_apply_dsp permits it.',
      storageHeading: 'Partitioned SQLite Storage & Clean Disconnect Purge',
      storageBody:
        'nmp-storage partitions tracks, playlists, accounts, cover cache, and playback sessions by (provider_id, account_id). Disconnecting an account triggers purge_provider_account to wipe credentials, metadata, and cached covers cleanly.',
      securityHeading: 'Security & Privacy Guarantees',
      securitySubtitle:
        'Defense-in-depth defaults built directly into every workspace crate.',
      securityGuarantees: {
        oauthTitle: 'OAuth 2.0 PKCE + 127.0.0.1 Loopback',
        oauthBody:
          'Strict S256 PKCE challenges, state verification, and loopback-only redirect validation (127.0.0.1). No custom URI scheme hijacking and no embedded client secrets.',
        keyringTitle: 'OS Keyring & Redacted Secrets',
        keyringBody:
          'Tokens are stored exclusively in the operating system keyring via nmp-auth. SecretString always prints [REDACTED] in Debug and Display logs.',
        ssrfTitle: 'Strict Stream & Playlist Validation',
        ssrfBody:
          'Remote audio URL validation rejects non-HTTP(S) schemes, credentials in URLs, file:// links, and loopback/private IP ranges; local playlist imports block path traversal.',
        isolationTitle: 'Strict Provider & Queue Isolation',
        isolationBody:
          'PolicyGate prevents illegal multi-service search/queue mixing and isolates compile-time feature builds (multi-service vs spotify-standalone).',
        noDrmBypassTitle: 'Zero DRM Bypass & Zero Shell Execution',
        noDrmBypassBody:
          'External handoffs validate https:// URLs directly without shell interpolation. The player excludes yt-dlp wrappers, Widevine circumvention, and private API scraping.',
        zeroTelemetryTitle: 'Zero Telemetry & Strict CSP',
        zeroTelemetryBody:
          'Neither the Rust desktop binary nor this web preview phones home. All fonts and assets are bundled locally without analytics scripts or external CDNs.',
      },
      benchmarksHeading: 'Engineering Targets & Resource Budgets',
      benchmarksSubtitle:
        'Unmeasured V2/V3 engineering budgets for the native Rust/egui workspace. Run the local CLI benchmark harness to verify numbers on your own hardware.',
      benchmarksDisclaimer:
        'Note: Desktop performance targets depend on OS, library size, and audio hardware. Run the included Criterion and startup harness on your own machine to verify locally.',
      privacyTitle: 'Zero-Telemetry Public Good Commitment',
      privacyBody:
        'All audio decoding in this web preview happens locally inside your browser using the Web Audio API. No filenames, playlists, or audio buffers ever leave your device.',
      licenseTitle: '100% MIT Licensed',
      licenseBody:
        'All Rust crates, the desktop application, and this web preview are released under the permissive MIT License with automated license and dependency checks via cargo-deny and SBOM generation.',
    },
    downloads: {
      heading: 'Downloads & Build from Source',
      subtitle:
        '100% MIT-licensed Rust workspace. Compile reproducibly from source on Windows 11 x64 and Linux x64 with standard Cargo tooling.',
      platformsHeading: 'Target Desktop Platforms',
      linuxTitle: 'Linux (x86_64)',
      linuxNotes:
        'Supports Wayland and X11 via eframe/wgpu, ALSA/PipeWire/PulseAudio via cpal, Secret Service keyring, and MPRIS media controls.',
      windowsTitle: 'Windows 11 (x86_64)',
      windowsNotes:
        'Native DirectX 12 / Vulkan via wgpu (iGPU-preferred), WASAPI audio output via cpal, Windows Credential Manager, and SMTC media keys.',
      macosTitle: 'Other desktop platforms',
      macosNotes:
        'Not a primary release target; official build profiles target Windows 11 x64 and Linux x64.',
      buildHeading: 'Build & Test from Source',
      buildSubtitle:
        'Requires Rust 1.81+ (edition 2021). All audio codecs are pure Rust via Symphonia with no FFmpeg system dependency.',
      prereqsTitle: 'System Prerequisites',
      commandsTitle: 'Reproducible Cargo Commands',
      featureFlagsTitle: 'Compliance Feature Flags',
      featureFlagsBody:
        'Use default features for local + user-authorized servers, or compile with explicit provider profile flags (multi-service vs spotify-standalone) enforced by nmp-providers.',
      verifyHeading: 'Verification & Quality Gates',
      verifyBody:
        'Run the full Rust workspace tests, Clippy lints, cargo-deny MIT/security audit, and web Vitest suite locally before packaging.',
      copyCommand: 'Copy',
      copied: 'Copied',
      mitLicenseNotice:
        'Distributed under the MIT License. Free to inspect, audit, modify, and redistribute.',
      sbomNotice:
        'Reproducible CycloneDX / SPDX SBOM metadata is tracked in the repository sbom/ directory alongside deny.toml license policies.',
      sourceRepoLabel: 'View source on GitHub',
      publicGoodLabel: 'Explore ZeroLog Public Good',
    },
    footer: {
      tagline:
        'ZeroLog Native Music Player · 100% MIT Licensed · Zero Telemetry · Local Web Audio Preview',
      mitNotice: 'MIT License',
      privacyNotice: 'Zero Telemetry',
      publicGood: 'ZeroLog Public Good',
      repository: 'GitHub',
      statusJson: 'status.json',
    },
  },
  de: {
    brandSubtitle: 'Native Music Player',
    skipToContent: 'Zum Hauptinhalt springen',
    nav: {
      playerPreview: 'Player-Vorschau',
      providersAdrs: 'Provider & ADRs',
      architectureSecurity: 'Architektur & Sicherheit',
      downloadsBuild: 'Downloads & Build',
      backToPublicGood: 'Zurück zu Public Good',
      publicGood: 'Public Good',
      openMenu: 'Navigation öffnen',
      closeMenu: 'Navigation schliessen',
      switchLang: 'Sprache wechseln',
      themeLabel: 'Design',
      themeSystem: 'System',
      themeLight: 'Hell',
      themeDark: 'Dunkel',
      switchThemeToDark: 'Zu dunklem Erscheinungsbild wechseln',
      switchThemeToLight: 'Zu hellem Erscheinungsbild wechseln',
      switchThemeToSystem: 'System-Erscheinungsbild verwenden',
      primaryNavAria: 'Hauptnavigation',
    },
    badges: {
      mitLicense: 'MIT-Lizenz',
      zeroTelemetry: 'Keine Telemetrie',
      localOnly: '100% lokale Verarbeitung',
      rustNative: 'Rust · egui/wgpu · Symphonia',
    },
    player: {
      heading: 'Interaktive Player-Vorschau',
      subtitle:
        'Testen Sie alle 3 umschaltbaren Desktop-Ansichten, lokale Audiodateien, integrierte MIT-Synth-Testtitel, 10-Band-EQ-Richtlinien und Warteschlangen-Isolation direkt im Browser.',
      webPreviewNotice:
        'Die Browser-Vorschau läuft zu 100% lokal über die Web Audio API ohne Server-Uploads. Die native Desktop-Anwendung nutzt Rust, egui/eframe, wgpu (iGPU-bevorzugt), Symphonia und cpal.',
      layouts: {
        label: 'Ansicht',
        library: 'Mediathek',
        libraryShort: 'Mediathek',
        libraryDesc: 'Spotify-inspirierte Seitenleiste, Playlists und dichte Titelliste',
        discovery: 'Entdecken',
        discoveryShort: 'Entdecken',
        discoveryDesc: 'YouTube-inspiriertes Kartenraster und Kategorie-Filterleiste',
        classic: 'Klassisch',
        classicShort: 'Klassisch',
        classicDesc: 'VLC-inspirierte Menüleiste, kompakte Tabelle und angedockte Playlist',
        preserveStateNote:
          'Der Ansichtswechsel behält Warteschlange, Wiedergabeposition und aktive Suche bei.',
      },
      sources: {
        heading: 'Quellen',
        allTracks: 'Alle Titel',
        localFiles: 'Lokale Audiodateien',
        synthTestTracks: 'MIT-Synth-Testtitel',
        radioStreams: 'Internetradio',
        playlists: 'Playlists',
        artists: 'Interpreten',
        albums: 'Alben',
        dropTitle: 'Lokale Audiodateien hier ablegen (FLAC, MP3, WAV, OGG, M4A)',
        dropSubtitle:
          'Wird ausschliesslich lokal im Browser dekodiert und niemals auf einen Server hochgeladen.',
        chooseAudioFiles: 'Audiodateien auswählen',
        clearLocalFiles: 'Lokale Dateien entfernen',
        loadedLocalFiles: 'Lokale Dateien geladen',
        builtInMitTracksHeading: 'Integrierte MIT-Synth-Testtitel',
        builtInMitTracksNote:
          'Prozedural im Browser per Web Audio API unter MIT-Lizenz erzeugt, komplett ohne Netzwerkzugriff.',
        searchPlaceholder: 'Titel, Interpreten, Alben oder Codecs filtern...',
        noTracksMatch: 'Keine Titel entsprechen der aktuellen Filterauswahl.',
        resetFilters: 'Filter zurücksetzen',
      },
      transport: {
        play: 'Abspielen',
        pause: 'Pausieren',
        stop: 'Stopp',
        previous: 'Vorheriger Titel',
        next: 'Nächster Titel',
        seek: 'Wiedergabeposition suchen',
        shuffle: 'Zufallswiedergabe',
        shuffleOn: 'Zufallswiedergabe aktiv',
        shuffleOff: 'Zufallswiedergabe aus',
        repeat: 'Wiederholen',
        repeatOff: 'Wiederholung aus',
        repeatOne: 'Aktuellen Titel wiederholen',
        repeatAll: 'Warteschlange wiederholen',
        volume: 'Lautstärke',
        mute: 'Stummschalten',
        unmute: 'Stummschaltung aufheben',
        nowPlaying: 'Aktuelle Wiedergabe',
        noTrackSelected: 'Titel auswählen oder lokale Audiodateien ablegen, um zu starten',
        stateIdle: 'Bereit',
        stateLoading: 'Lädt',
        statePlaying: 'Wiedergabe',
        statePaused: 'Pausiert',
        stateBuffering: 'Puffert',
        stateEnded: 'Beendet',
        stateError: 'Wiedergabefehler',
        addToQueue: 'Zur Warteschlange hinzufügen',
        playNext: 'Als Nächstes abspielen',
        openExternal: 'Extern öffnen',
      },
      queue: {
        title: 'Warteschlange',
        upNext: 'Als Nächstes',
        empty:
          'Die Warteschlange ist leer. Wählen Sie einen Titel, um die aktive Provider-Warteschlange zu füllen.',
        clear: 'Warteschlange leeren',
        remove: 'Aus Warteschlange entfernen',
        moveUp: 'Nach oben verschieben',
        moveDown: 'Nach unten verschieben',
        countLabel: 'Titel',
        singleProviderPolicyTitle: 'Strikte Single-Provider-Warteschlange',
        singleProviderPolicyBody:
          'PolicyGate erzwingt pro Provider getrennte Warteschlangen. Titel eingeschränkter Drittanbieter werden niemals vermischt.',
      },
      eq: {
        title: '10-Band-Equalizer',
        enable: '10-Band-EQ aktivieren',
        disable: '10-Band-EQ deaktivieren',
        resetFlat: 'Linear zurücksetzen (0 dB)',
        replayGain: 'ReplayGain-Normalisierung',
        replayGainHint: 'Wendet ReplayGain-Metadaten auf nativ autorisierte Streams an.',
        nativeOnlyBadge: 'Nur-Nativ-Richtlinie',
        nativeOnlyPolicyTitle: 'Nur-Nativ-DSP-Richtlinie',
        nativeOnlyPolicyBody:
          'Der 10-Band-Biquad-EQ (31 Hz bis 16 kHz) und die ReplayGain-Pipeline laufen ausschliesslich für NativeAuthorized-Dateien und UserAuthorizedServer-Streams. Drittanbieter-SDK-, RemoteControl- und Preview-Provider umgehen DSP strikt gemäss Nutzungsbedingungen.',
        bypassedBanner:
          'DSP umgangen: Die aktive Provider-Richtlinie untersagt Klangbearbeitung.',
        activeBanner: 'DSP aktiv: 10-Band-Biquad-Filterbank wird lokal angewendet.',
        presetsLabel: 'Voreinstellung',
        presetFlat: 'Linear',
        presetWarmBass: 'Warmer Bass',
        presetVocal: 'Stimmklarheit',
        presetAcoustic: 'Akustik',
        presetStudio: 'Studio-Referenz',
        bandAriaSuffix: 'Verstärkung in Dezibel',
      },
      appearance: {
        densityLabel: 'Dichte',
        densityComfortable: 'Komfortabel',
        densityCompact: 'Kompakt',
        fontScaleLabel: 'Schriftgrösse',
        fontScaleSmall: '90%',
        fontScaleNormal: '100%',
        fontScaleLarge: '112%',
        sidebarCollapse: 'Seitenleiste einklappen',
        sidebarExpand: 'Seitenleiste ausklappen',
        queueToggle: 'Warteschlange',
        eqToggle: '10-Band-EQ',
        accountsToggle: 'Konten',
        diagnosticsToggle: 'Diagnose',
      },
      accounts: {
        drawerTitle: 'Provider-Konten',
        drawerSubtitle:
          'Jeder Provider läuft in einem isolierten Kontobereich mit OS-Keyring-Zugangsdaten und sauberer Löschung beim Trennen.',
        connect: 'Verbinden',
        disconnect: 'Trennen & bereinigen',
        disconnectPurgeHint:
          'Entfernt OAuth-Tokens aus dem OS-Keyring und löscht partitionierte SQLite-Metadaten sowie den Cover-Cache dieses Kontos.',
        close: 'Schublade schliessen',
        statusConnected: 'Verbunden',
        statusDisconnected: 'Getrennt',
        statusNeedsRefresh: 'Erneuerung nötig',
        statusRestricted: 'Eingeschränkt',
        statusBlocked: 'Blockiert / Roadmap',
        browserPreviewNotice:
          'In der Browser-Vorschau simulieren Kontoschalter die Provider-Richtlinien ohne Netzwerkzugriffe auf Drittanbieter.',
        partitionedStorageNote:
          'Die Desktop-Datenbank partitioniert jede Tabelle nach (provider_id, account_id). Keine Vermischung zwischen Providern.',
      },
      diagnostics: {
        title: 'Engine- & GPU-Diagnose',
        subtitle:
          'Live-Laufzeitansicht analog zum nativen Diagnosepanel von nmp-gpu und nmp-audio.',
        audioEngine: 'Audio-Engine',
        audioEngineValue: 'Web Audio API (Vorschau) / Symphonia + cpal (Desktop)',
        sampleRate: 'Abtastrate',
        activeProvider: 'Aktiver Provider',
        playbackBackend: 'Wiedergabe-Backend',
        dspPipeline: 'DSP-Pipeline',
        dspEnabled: 'Aktiv (NativeAuthorized)',
        dspBypassed: 'Durch PolicyGate umgangen',
        gpuPreference: 'GPU-Präferenz',
        gpuAuto: 'Automatisch (iGPU zuerst)',
        gpuIntegrated: 'Integrierte GPU',
        gpuHighPerformance: 'Hohe Leistung',
        gpuSoftware: 'Software-Fallback',
        renderPolicy: 'Render-Richtlinie',
        renderPolicyValue: 'Render-on-Demand (0% Ruhe-Redraw)',
        textureCache: 'Cover-Textur-Cache',
        sessionPolicy: 'Neustart-Autoplay',
        sessionPolicyValue: 'Deaktiviert (autoplay_on_restart = false)',
        telemetry: 'Telemetrie & Analyse',
        telemetryValue: 'Keine (0 ausgehende Tracking-Anfragen)',
      },
      table: {
        colIndex: '#',
        colTitle: 'Titel',
        colArtist: 'Interpret',
        colAlbum: 'Album',
        colFormat: 'Format',
        colProvider: 'Provider',
        colDuration: 'Dauer',
        colActions: 'Aktionen',
      },
    },
    providers: {
      heading: 'Multi-Provider-Machbarkeitsmatrix & ADRs',
      subtitle:
        'Transparente, rechtskonforme Architektur für 14 Musikquellen. Jeder Provider deklariert sein geprüftes Wiedergabe-Backend, seine Policy-Gates und seinen formalen Architecture Decision Record.',
      complianceBannerTitle:
        'Strikte ToS-Konformität: Kein DRM-Bypass, kein inoffizielles Scraping',
      complianceBannerBody:
        'ZeroLog Native Music Player blockiert unautorisierte Stream-Extraktion und DRM-Umgehung und trennt eingeschränkte Drittanbieter-Kataloge strikt in eigenen Warteschlangen. Wo ein Anbieter Drittanbieter-Wiedergabe einschränkt, erzwingt das Policy-Gate explizit RemoteControl, Preview, ExternalLink oder Blocked / Roadmap.',
      filterAll: 'Alle Status',
      searchPlaceholder: 'Provider, Auth-Modelle oder ADR-Referenzen suchen...',
      noMatch: 'Keine Provider entsprechen der aktuellen Filterauswahl.',
      colProvider: 'Provider',
      colPlaybackMode: 'Wiedergabemodus',
      colPolicyStatus: 'Policy-Gate',
      colAuth: 'Auth-Modell',
      colCapabilities: 'Fähigkeiten',
      colDspCache: 'DSP & Cache',
      colAdr: 'ADR',
      viewAdr: 'ADR öffnen',
      closeAdr: 'ADR-Schublade schliessen',
      adrDrawerTitle: 'Architecture Decision Record',
      adrContext: 'Kontext',
      adrDecision: 'Entscheidung',
      adrConsequences: 'Konsequenzen & Policy-Gates',
      adrReferences: 'Referenzen',
      capabilityLabels: {
        search: 'Suche',
        library: 'Mediathek',
        playlists: 'Playlists',
        seek: 'Suchen/Seek',
        dspAllowed: 'DSP / EQ',
        offlineCache: 'Offline-Cache',
        multiServiceQueue: 'Multi-Queue',
        attributionRequired: 'Quellenangabe',
      },
      statusLabels: {
        NativeAuthorized: 'NativeAuthorized',
        UserAuthorizedServer: 'UserAuthorizedServer',
        RemoteControl: 'RemoteControl',
        Preview: 'Preview',
        ExternalLink: 'ExternalLink',
        'Blocked / Roadmap': 'Blocked / Roadmap',
      },
      statusDescriptions: {
        NativeAuthorized:
          'Direkte native Symphonia-Dekodierung lokaler Dateien oder autorisierter Internetradio-Streams mit vollem 10-Band-EQ und ReplayGain.',
        UserAuthorizedServer:
          'Direktes Streaming von einem selbst betriebenen Medienserver (Subsonic/OpenSubsonic, Jellyfin, Plex) mit expliziter Autorisierung durch den Betreiber.',
        RemoteControl:
          'Steuerung über offizielle Remote-Geräte-APIs (wie Spotify Connect) ohne Abfangen von Audiopuffern und ohne lokalen DSP.',
        Preview:
          'Offizielle Katalogsuche und begrenzte 30-Sekunden-Vorschau, wo Voll-Streaming durch Anbieterbedingungen eingeschränkt ist.',
        ExternalLink:
          'Metadaten-Ansicht oder Sammlungsreferenz mit strikter HTTPS-Übergabe an die offizielle App oder Website ohne Stream-Extraktion.',
        'Blocked / Roadmap':
          'Bewusst blockiert, bis eine offizielle Partner-Freigabe, ein konformes SDK oder eine schriftliche Genehmigung vorliegt.',
      },
      policyStatusLabels: {
        ApprovedNative: 'Nativ freigegeben',
        UserAuthorizedServer: 'Eigener Server',
        ExternalOnly: 'Nur extern',
        RequiresApproval: 'Freigabe erforderlich',
        Blocked: 'Blockiert',
      },
      legendHeading: 'Definition der Wiedergabemodi & Richtlinien',
      yes: 'Erlaubt',
      no: 'Untersagt',
    },
    architecture: {
      heading: 'Architektur, Leistung & Sicherheit',
      subtitle:
        'Ein modularer Rust-Workspace aus 10 Crates für schnellen Start, geringen Ruhe-RAM, iGPU-Effizienz und prüfbare Sicherheitsgrenzen.',
      cratesHeading: 'Modularer Rust-Workspace (10 Crates)',
      cratesSubtitle:
        'Klare Trennung zwischen Domain-Kern, Policy-Gates, GPU-Adapterwahl, Lock-free-Audio-DSP, partitionierter SQLite-Speicherung, OAuth2-PKCE-Auth und egui-Oberfläche.',
      gpuHeading: 'iGPU-bevorzugtes wgpu-Rendering & Render-on-Demand',
      gpuBody:
        'nmp-gpu bevorzugt standardmässig integrierte GPUs (vermeidet unnötiges Aufwecken dedizierter Laptop-GPUs), nutzt einen byte-begrenzten LRU-RGBA-Textur-Cache für Cover und zeichnet ausschliesslich bei Bedarf neu.',
      audioHeading: 'Lock-free Symphonia-Audio-Engine & Policy-gesteuerter DSP',
      audioBody:
        'nmp-audio dekodiert FLAC, MP3, AAC, Ogg/Vorbis und WAV nativ in reinem Rust über Symphonia in einen begrenzten atomaren SPSC-Ringpuffer. 10-Band-Biquad-EQ und ReplayGain laufen nur bei Freigabe durch MultiServicePolicy::can_apply_dsp.',
      storageHeading: 'Partitionierte SQLite-Datenbank & sauberes Trennen',
      storageBody:
        'nmp-storage partitioniert Titel, Playlists, Konten, Cover-Cache und Wiedergabesitzungen strikt nach (provider_id, account_id). Beim Trennen löscht purge_provider_account Zugangsdaten, Metadaten und Cover rückstandsfrei.',
      securityHeading: 'Sicherheits- & Datenschutzgarantien',
      securitySubtitle:
        'Defense-in-Depth-Standards direkt in jedem Crate verankert.',
      securityGuarantees: {
        oauthTitle: 'OAuth 2.0 PKCE + 127.0.0.1-Loopback',
        oauthBody:
          'Strikte S256-PKCE-Challenges, State-Prüfung und reine Loopback-Weiterleitungen (127.0.0.1). Kein Custom-URI-Hijacking und keine eingebetteten Client-Secrets.',
        keyringTitle: 'OS-Keyring & maskierte Geheimnisse',
        keyringBody:
          'Tokens liegen ausschliesslich im Betriebssystem-Schlüsselbund via nmp-auth. SecretString gibt in Debug- und Display-Logs immer [REDACTED] aus.',
        ssrfTitle: 'Strikte Stream- & Playlist-Validierung',
        ssrfBody:
          'Remote-Audio-URLs lehnen Nicht-HTTP(S)-Schemata, Zugangsdaten in URLs, file://-Links und private/Loopback-IPs ab; lokale Playlists blockieren Pfad-Traversal.',
        isolationTitle: 'Strikte Provider- & Queue-Isolation',
        isolationBody:
          'PolicyGate verhindert unzulässige Multi-Service-Mischungen und trennt Compile-Time-Feature-Profile (multi-service vs. spotify-standalone).',
        noDrmBypassTitle: 'Kein DRM-Bypass & keine Shell-Ausführung',
        noDrmBypassBody:
          'Externe Übergaben validieren https://-URLs direkt ohne Shell-Aufrufe. Der Player verzichtet auf yt-dlp-Wrapper, Widevine-Umgehung und privates API-Scraping.',
        zeroTelemetryTitle: 'Null Telemetrie & strikte CSP',
        zeroTelemetryBody:
          'Weder die Rust-Desktop-App noch diese Web-Vorschau senden Nutzungsdaten. Alle Schriften und Medien liegen lokal im Build ohne Analyse-Skripte oder externe CDNs.',
      },
      benchmarksHeading: 'Zielwerte & Ressourcenbudgets',
      benchmarksSubtitle:
        'Ungemessene V2/V3-Zielbudgets für den nativen Rust/egui-Workspace. Mit den lokalen CLI-Benchmarks lassen sich reale Werte auf eigener Hardware messen.',
      benchmarksDisclaimer:
        'Hinweis: Tatsächliche Werte hängen von Betriebssystem, Bibliotheksgrösse und Audio-Hardware ab. Prüfen Sie die enthaltenen Criterion- und Startzeit-Benchmarks lokal auf Ihrem System.',
      privacyTitle: 'Zero-Telemetry Public-Good-Versprechen',
      privacyBody:
        'Die gesamte Audiodekodierung dieser Web-Vorschau erfolgt lokal im Browser über die Web Audio API. Dateinamen, Playlists und Audiodaten verlassen Ihr Endgerät nicht.',
      licenseTitle: '100% MIT-lizenziert',
      licenseBody:
        'Alle Rust-Crates, die Desktop-Anwendung und diese Web-Vorschau stehen unter der freien MIT-Lizenz, abgesichert durch automatische cargo-deny-Lizenzprüfungen und SBOM-Erzeugung.',
    },
    downloads: {
      heading: 'Downloads & selbst kompilieren',
      subtitle:
        '100% MIT-lizenzierter Rust-Workspace. Reproduzierbar aus dem Quellcode für Windows 11 x64 und Linux x64 mit Standard-Cargo-Werkzeugen kompilierbar.',
      platformsHeading: 'Unterstützte Desktop-Plattformen',
      linuxTitle: 'Linux (x86_64)',
      linuxNotes:
        'Unterstützt Wayland und X11 über eframe/wgpu, ALSA/PipeWire/PulseAudio via cpal, Secret-Service-Keyring und MPRIS-Mediensteuerung.',
      windowsTitle: 'Windows 11 (x86_64)',
      windowsNotes:
        'Natives DirectX 12 / Vulkan via wgpu (iGPU-bevorzugt), WASAPI-Audioausgabe via cpal, Windows Credential Manager und SMTC-Medientasten.',
      macosTitle: 'Weitere Desktop-Plattformen',
      macosNotes:
        'Kein primäres Release-Ziel; offizielle Build-Profile richten sich an Windows 11 x64 und Linux x64.',
      buildHeading: 'Aus Quellcode bauen & testen',
      buildSubtitle:
        'Benötigt Rust 1.81+ (Edition 2021). Alle Audio-Codecs laufen in reinem Rust via Symphonia ohne FFmpeg-Systemabhängigkeit.',
      prereqsTitle: 'Systemvoraussetzungen',
      commandsTitle: 'Reproduzierbare Cargo-Befehle',
      featureFlagsTitle: 'Compliance-Feature-Flags',
      featureFlagsBody:
        'Nutzen Sie die Standard-Features für lokale Dateien und eigene Server oder explizite Provider-Profile (multi-service vs. spotify-standalone) in nmp-providers.',
      verifyHeading: 'Verifikation & Qualitäts-Gates',
      verifyBody:
        'Führen Sie vor dem Paketieren lokal die Rust-Workspace-Tests, Clippy-Prüfungen, das cargo-deny-Lizenz-/Sicherheits-Audit und die Web-Vitest-Suite aus.',
      copyCommand: 'Kopieren',
      copied: 'Kopiert',
      mitLicenseNotice:
        'Veröffentlicht unter der MIT-Lizenz. Frei prüfbar, auditierbar, anpassbar und weiterverteilbar.',
      sbomNotice:
        'Reproduzierbare CycloneDX-/SPDX-SBOM-Metadaten werden im Verzeichnis sbom/ zusammen mit den deny.toml-Lizenzregeln gepflegt.',
      sourceRepoLabel: 'Quellcode auf GitHub ansehen',
      publicGoodLabel: 'ZeroLog Public Good entdecken',
    },
    footer: {
      tagline:
        'ZeroLog Native Music Player · 100% MIT-lizenziert · Keine Telemetrie · Lokale Web-Audio-Vorschau',
      mitNotice: 'MIT-Lizenz',
      privacyNotice: 'Keine Telemetrie',
      publicGood: 'ZeroLog Public Good',
      repository: 'GitHub',
      statusJson: 'status.json',
    },
  },
};

export interface I18nContextValue {
  lang: Lang;
  setLang: (next: Lang) => void;
  toggleLang: () => void;
  t: Translations;
}

const I18nContext = createContext<I18nContextValue | null>(null);

export interface I18nProviderProps {
  initialLang?: Lang;
  children: ReactNode;
}

export function I18nProvider({ initialLang, children }: I18nProviderProps) {
  const [lang, setLangState] = useState<Lang>(() => initialLang ?? getInitialLang());

  useEffect(() => {
    persistLang(lang);
  }, [lang]);

  const setLang = useCallback((next: Lang) => {
    setLangState(next);
    persistLang(next);
  }, []);

  const toggleLang = useCallback(() => {
    setLangState((prev) => {
      const next: Lang = prev === 'en' ? 'de' : 'en';
      persistLang(next);
      return next;
    });
  }, []);

  const value = useMemo<I18nContextValue>(
    () => ({
      lang,
      setLang,
      toggleLang,
      t: TRANSLATIONS[lang],
    }),
    [lang, setLang, toggleLang],
  );

  return createElement(I18nContext.Provider, { value }, children);
}

export function useI18n(): I18nContextValue {
  const ctx = useContext(I18nContext);
  if (ctx) {
    return ctx;
  }
  return {
    lang: 'en',
    setLang: () => undefined,
    toggleLang: () => undefined,
    t: TRANSLATIONS.en,
  };
}
