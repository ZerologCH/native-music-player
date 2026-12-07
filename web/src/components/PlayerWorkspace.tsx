import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ChangeEvent,
  type DragEvent,
  type KeyboardEvent,
} from 'react';
import {
  ArrowDown,
  ArrowUp,
  ChevronDown,
  ChevronUp,
  Compass,
  ExternalLink,
  FileText,
  HardDrive,
  Info,
  LayoutGrid,
  ListMusic,
  Lock,
  Music,
  Pause,
  Play,
  Plus,
  Radio,
  Repeat,
  Repeat1,
  RotateCcw,
  Search,
  Server,
  ShieldAlert,
  Shuffle,
  SkipBack,
  SkipForward,
  Sliders,
  Table2,
  Trash2,
  Upload,
  Volume2,
  VolumeX,
  X,
} from 'lucide-react';
import {
  getProviderById,
  isPlaybackAvailableInWebPreview,
  PROVIDERS,
  type ProviderCategory,
  type ProviderId,
  type ProviderRecord,
} from '../data/providers';
import {
  BrowserAudioEngine,
  BUILTIN_SYNTH_TRACKS,
  formatDuration,
  type AudioTrack,
} from '../lib/audio-engine';
import { useI18n, type Lang } from '../lib/i18n';
import { EqDrawer } from './EqDrawer';

export type PlayerLayout = 'library' | 'discovery' | 'classic';
export type PlayerDensity = 'comfortable' | 'compact';

export interface PlaybackSyncState {
  isPlaying: boolean;
  trackTitle: string;
  trackArtist: string;
  energy: number;
}

export interface PlayerWorkspaceProps {
  layout?: PlayerLayout;
  onLayoutChange?: (layout: PlayerLayout) => void;
  onPlaybackChange?: (state: PlaybackSyncState) => void;
  onInspectAdr?: (providerId: string) => void;
  engine?: BrowserAudioEngine;
}

type SortColumn = 'index' | 'title' | 'artist' | 'album' | 'format' | 'duration';
type SortDirection = 'asc' | 'desc';

interface DisplayTrack {
  readonly id: string;
  readonly index: number;
  readonly title: string;
  readonly artist: string;
  readonly album: string;
  readonly durationSec: number;
  readonly codec: string;
  readonly sampleRateHz?: number;
  readonly photoSrc: string;
  readonly photoAlt: string;
  readonly playable: boolean;
  readonly externalUrl?: string;
  readonly statusNote?: string;
  readonly audioTrack?: AudioTrack;
}

interface DiscoveryMoodCard {
  readonly id: string;
  readonly photoSrc: string;
  readonly photoAlt: string;
  readonly tag: { readonly en: string; readonly de: string };
  readonly title: { readonly en: string; readonly de: string };
  readonly subtitle: { readonly en: string; readonly de: string };
  readonly targetTrackId: string;
}

const SYNTH_PHOTO_MAP: Readonly<Record<string, { src: string; alt: string }>> = {
  'synth-01': {
    src: './assets/photos/piano-keys.jpg',
    alt: 'Grand piano keys in warm studio light',
  },
  'synth-02': {
    src: './assets/photos/guitar-light.jpg',
    alt: 'Acoustic guitar illuminated on a quiet stage',
  },
  'synth-03': {
    src: './assets/photos/live-stage.jpg',
    alt: 'Live stage lighting and performance space',
  },
  'synth-04': {
    src: './assets/photos/concert-hall.jpg',
    alt: 'Acoustic concert hall seating and warm woodwork',
  },
  'synth-05': {
    src: './assets/photos/stage-gear.jpg',
    alt: 'Audio stage hardware and studio cables',
  },
  'synth-06': {
    src: './assets/photos/headphones-studio.jpg',
    alt: 'Studio reference headphones resting on desk',
  },
};

const LOCAL_FILE_PHOTOS: readonly { src: string; alt: string }[] = [
  {
    src: './assets/photos/vinyl-turntable.jpg',
    alt: 'Analog vinyl turntable in studio lighting',
  },
  {
    src: './assets/photos/hero-console.jpg',
    alt: 'Audio mixing console faders in close-up',
  },
];

const DISCOVERY_MOOD_SHELF: readonly DiscoveryMoodCard[] = [
  {
    id: 'mood-studio-focus',
    photoSrc: './assets/photos/hero-console.jpg',
    photoAlt: 'Mixing console faders in a studio',
    tag: { en: 'Studio Focus', de: 'Studio-Fokus' },
    title: { en: 'Alpine Drift & Glass Vector', de: 'Alpine Drift & Glass Vector' },
    subtitle: {
      en: 'Procedural ambient PCM · 48 kHz local Web Audio',
      de: 'Prozedurales Ambient-PCM · 48 kHz lokales Web Audio',
    },
    targetTrackId: 'synth-01',
  },
  {
    id: 'mood-live-energy',
    photoSrc: './assets/photos/live-stage.jpg',
    photoAlt: 'Concert stage under warm lights',
    tag: { en: 'Pulse', de: 'Puls' },
    title: { en: 'Low-Power Pulse', de: 'Low-Power Pulse' },
    subtitle: {
      en: 'Rhythmic synth study · Real-time 10-band EQ ready',
      de: 'Rhythmische Synth-Studie · Bereit für 10-Band-EQ',
    },
    targetTrackId: 'synth-03',
  },
  {
    id: 'mood-acoustic-calm',
    photoSrc: './assets/photos/guitar-light.jpg',
    photoAlt: 'Guitar under soft warm spotlight',
    tag: { en: 'Calm', de: 'Ruhig' },
    title: { en: 'Lucerne Rain & Aare Horizon', de: 'Lucerne Rain & Aare Horizon' },
    subtitle: {
      en: 'Warm harmonic progressions · Zero telemetry',
      de: 'Warme Akkordfolgen · Null Telemetrie',
    },
    targetTrackId: 'synth-02',
  },
  {
    id: 'mood-late-vinyl',
    photoSrc: './assets/photos/vinyl-turntable.jpg',
    photoAlt: 'Vinyl turntable platter close-up',
    tag: { en: 'Late Night', de: 'Spätabend' },
    title: { en: 'Nocturne in 440 & Local Files', de: 'Nocturne in 440 & Lokale Dateien' },
    subtitle: {
      en: 'Drop FLAC, MP3, WAV, OGG or M4A directly onto workspace',
      de: 'FLAC, MP3, WAV, OGG oder M4A direkt hier ablegen',
    },
    targetTrackId: 'synth-06',
  },
];

const PROVIDER_GROUPS: readonly {
  readonly category: ProviderCategory;
  readonly label: { readonly en: string; readonly de: string };
}[] = [
  { category: 'native', label: { en: 'Ready', de: 'Bereit' } },
  { category: 'self-hosted', label: { en: 'Self-hosted', de: 'Self-Hosted' } },
  { category: 'external', label: { en: 'External', de: 'Extern' } },
  {
    category: 'streaming-gated',
    label: { en: 'Blocked / Roadmap', de: 'Blockiert / Roadmap' },
  },
];

const LAYOUT_TAB_ORDER: readonly PlayerLayout[] = [
  'library',
  'discovery',
  'classic',
];

function getTrackPhoto(track: Pick<AudioTrack, 'id' | 'source'>, fallbackIndex = 0): {
  src: string;
  alt: string;
} {
  if (track.source === 'synth' && SYNTH_PHOTO_MAP[track.id]) {
    return SYNTH_PHOTO_MAP[track.id];
  }
  return LOCAL_FILE_PHOTOS[fallbackIndex % LOCAL_FILE_PHOTOS.length];
}

function getProviderRailStatus(provider: ProviderRecord, lang: Lang): {
  label: string;
  dotColor: string;
} {
  if (provider.id === 'local') {
    return {
      label: lang === 'de' ? 'Bereit' : 'Ready',
      dotColor: 'var(--status-ok)',
    };
  }
  if (provider.id === 'radio') {
    return {
      label: 'Desktop',
      dotColor: 'var(--status-info, var(--accent-text))',
    };
  }
  if (provider.gateStatus === 'user-server') {
    return {
      label: 'Server',
      dotColor: 'var(--status-info, var(--accent-text))',
    };
  }
  if (provider.gateStatus === 'external-only') {
    return {
      label: lang === 'de' ? 'Extern' : 'External',
      dotColor: 'var(--ink-3)',
    };
  }
  if (provider.gateStatus === 'blocked') {
    return {
      label: lang === 'de' ? 'Blockiert' : 'Blocked',
      dotColor: 'var(--status-danger, var(--status-error))',
    };
  }
  if (provider.playbackBackend === 'Preview') {
    return {
      label: lang === 'de' ? 'Vorschau' : 'Preview',
      dotColor: 'var(--status-warn)',
    };
  }
  return {
    label: lang === 'de' ? 'Freigabe' : 'Approval',
    dotColor: 'var(--status-warn)',
  };
}

function getGateStatusHeadline(provider: ProviderRecord, lang: Lang): string {
  if (provider.id === 'radio') {
    return lang === 'de'
      ? 'Nativ in der Desktop-App (kein Browser-Stream)'
      : 'Native in Desktop App (No Browser Stream)';
  }
  if (provider.gateStatus === 'user-server') {
    return lang === 'de'
      ? 'Nutzerautorisierter eigener Server (Desktop)'
      : 'User-Authorized Self-Hosted Server (Desktop)';
  }
  if (provider.gateStatus === 'external-only') {
    return lang === 'de'
      ? 'ExternalLink: Nur Systembrowser-Übergabe'
      : 'ExternalLink — System Browser Handoff Only';
  }
  if (provider.gateStatus === 'blocked') {
    return lang === 'de'
      ? 'Blockiert: Kein öffentliches Vollstreaming-API'
      : 'Blocked — No Public Full-Streaming API';
  }
  if (provider.playbackBackend === 'Preview') {
    return lang === 'de'
      ? 'Nur Vorschau · Schriftliche Freigabe erforderlich'
      : 'Preview Only · Requires Written Approval';
  }
  return lang === 'de'
    ? 'Schriftliche Freigabe erforderlich'
    : 'Requires Written Approval';
}

function getTransportBackendBadge(
  activeProvider: ProviderRecord,
  isLocalPlayingWhileViewingOther: boolean,
  lang: Lang,
): { text: string; className: string } {
  if (activeProvider.id === 'local' || isLocalPlayingWhileViewingOther) {
    return {
      text:
        lang === 'de'
          ? 'Natives Web Audio · Nur lokal'
          : 'Native Web Audio · Local only',
      className: 'status-badge status-native-authorized',
    };
  }
  if (activeProvider.gateStatus === 'blocked') {
    return {
      text:
        lang === 'de' ? 'Blockiert · Policy-Gate' : 'Blocked · Policy gate',
      className: 'status-badge status-blocked',
    };
  }
  if (activeProvider.gateStatus === 'requires-approval') {
    if (activeProvider.playbackBackend === 'Preview') {
      return {
        text:
          lang === 'de'
            ? 'Nur Vorschau · Policy-Gate'
            : 'Preview only · Policy gate',
        className: 'status-badge status-warn',
      };
    }
    return {
      text:
        lang === 'de'
          ? 'Freigabe nötig · Policy-Gate'
          : 'Requires approval · Policy gate',
      className: 'status-badge status-warn',
    };
  }
  if (activeProvider.gateStatus === 'external-only') {
    return {
      text:
        lang === 'de'
          ? 'ExternalLink · Browser-Übergabe'
          : 'ExternalLink · Browser handoff',
      className: 'status-badge status-external-link',
    };
  }
  return {
    text:
      lang === 'de'
        ? 'Desktop nativ · Offline-Vorschau'
        : 'Desktop Native · Offline preview',
    className: 'status-badge status-info',
  };
}

function renderProviderIcon(provider: ProviderRecord) {
  if (provider.id === 'local') {
    return <HardDrive size={14} aria-hidden="true" />;
  }
  if (provider.id === 'radio') {
    return <Radio size={14} aria-hidden="true" />;
  }
  if (provider.category === 'self-hosted') {
    return <Server size={14} aria-hidden="true" />;
  }
  if (provider.category === 'external') {
    return <ExternalLink size={14} aria-hidden="true" />;
  }
  return <Lock size={14} aria-hidden="true" />;
}

const TRANSPORT_BTN_STYLE = {
  minWidth: 44,
  minHeight: 44,
  width: 44,
  height: 44,
} as const;

const PLAY_BTN_STYLE = {
  minWidth: 46,
  minHeight: 46,
  width: 46,
  height: 46,
} as const;

export function PlayerWorkspace({
  layout: controlledLayout,
  onLayoutChange,
  onPlaybackChange,
  onInspectAdr,
  engine: externalEngine,
}: PlayerWorkspaceProps) {
  const { lang, t } = useI18n();

  // Own a BrowserAudioEngine instance unless injected by parent/tests
  // (StrictMode-safe: recovers cleanly if dev double-effect disposes the first instance)
  const [ownedEngine, setOwnedEngine] = useState<BrowserAudioEngine>(
    () => externalEngine ?? new BrowserAudioEngine(),
  );
  const disposedOwnedRef = useRef(false);
  const audioEngine = externalEngine ?? ownedEngine;

  useEffect(() => {
    if (externalEngine !== undefined) {
      return;
    }
    if (disposedOwnedRef.current) {
      disposedOwnedRef.current = false;
      setOwnedEngine(new BrowserAudioEngine());
      return;
    }
    const currentOwned = ownedEngine;
    return () => {
      disposedOwnedRef.current = true;
      currentOwned.dispose();
    };
  }, [externalEngine, ownedEngine]);

  const snapshot = useSyncExternalStore(
    useCallback((listener) => audioEngine.subscribe(listener), [audioEngine]),
    useCallback(() => audioEngine.getSnapshot(), [audioEngine]),
    useCallback(() => audioEngine.getSnapshot(), [audioEngine]),
  );

  // Layout (supports both controlled and uncontrolled usage)
  const [internalLayout, setInternalLayout] = useState<PlayerLayout>(
    controlledLayout ?? 'library',
  );
  const activeLayout: PlayerLayout = controlledLayout ?? internalLayout;

  const handleLayoutChange = useCallback(
    (next: PlayerLayout) => {
      setInternalLayout(next);
      onLayoutChange?.(next);
    },
    [onLayoutChange],
  );

  const layoutTabRefs = useRef<
    Partial<Record<PlayerLayout, HTMLButtonElement | null>>
  >({});

  const handleLayoutTabKeyDown = useCallback(
    (event: KeyboardEvent<HTMLButtonElement>, current: PlayerLayout) => {
      const idx = LAYOUT_TAB_ORDER.indexOf(current);
      let nextLayout: PlayerLayout | null = null;
      if (event.key === 'ArrowRight') {
        nextLayout = LAYOUT_TAB_ORDER[(idx + 1) % LAYOUT_TAB_ORDER.length];
      } else if (event.key === 'ArrowLeft') {
        nextLayout =
          LAYOUT_TAB_ORDER[
            (idx - 1 + LAYOUT_TAB_ORDER.length) % LAYOUT_TAB_ORDER.length
          ];
      } else if (event.key === 'Home') {
        nextLayout = LAYOUT_TAB_ORDER[0];
      } else if (event.key === 'End') {
        nextLayout = LAYOUT_TAB_ORDER[LAYOUT_TAB_ORDER.length - 1];
      }
      if (nextLayout) {
        event.preventDefault();
        handleLayoutChange(nextLayout);
        layoutTabRefs.current[nextLayout]?.focus();
      }
    },
    [handleLayoutChange],
  );

  // Workspace UI state — preserved across layout changes
  const [activeProviderId, setActiveProviderId] = useState<ProviderId>('local');
  const [density, setDensity] = useState<PlayerDensity>('comfortable');
  const [searchQuery, setSearchQuery] = useState('');
  const [queueOpen, setQueueOpen] = useState(false);
  const [eqOpen, setEqOpen] = useState(false);
  const [sortColumn, setSortColumn] = useState<SortColumn>('index');
  const [sortDirection, setSortDirection] = useState<SortDirection>('asc');
  const [isDraggingFiles, setIsDraggingFiles] = useState(false);
  const [dropNotice, setDropNotice] = useState<string | null>(null);
  const [uploadedLocalCatalog, setUploadedLocalCatalog] = useState<AudioTrack[]>([]);
  const [youtubeOptInEnabled, setYoutubeOptInEnabled] = useState<boolean>(() => {
    try {
      const raw = window.localStorage.getItem('nmp.youtube_opt_in.v1');
      if (!raw) return false;
      const parsed = JSON.parse(raw) as { enabled?: boolean; riskAcknowledged?: boolean };
      return Boolean(parsed.enabled && parsed.riskAcknowledged);
    } catch {
      return false;
    }
  });
  const [youtubeRiskChecked, setYoutubeRiskChecked] = useState<boolean>(() => {
    try {
      const raw = window.localStorage.getItem('nmp.youtube_opt_in.v1');
      if (!raw) return false;
      const parsed = JSON.parse(raw) as { riskAcknowledged?: boolean };
      return Boolean(parsed.riskAcknowledged);
    } catch {
      return false;
    }
  });
  const [youtubeResolverBin, setYoutubeResolverBin] = useState<string>(() => {
    try {
      const raw = window.localStorage.getItem('nmp.youtube_opt_in.v1');
      if (!raw) return 'yt-dlp';
      const parsed = JSON.parse(raw) as { resolverBinary?: string };
      return typeof parsed.resolverBinary === 'string' && parsed.resolverBinary.trim().length > 0
        ? parsed.resolverBinary.trim()
        : 'yt-dlp';
    } catch {
      return 'yt-dlp';
    }
  });

  const handleToggleYouTubeOptIn = useCallback(
    (connect: boolean) => {
      const trimmed = youtubeResolverBin.trim();
      if (connect) {
        if (!youtubeRiskChecked || trimmed.length === 0) {
          return;
        }
        setYoutubeOptInEnabled(true);
        setYoutubeResolverBin(trimmed);
        try {
          window.localStorage.setItem(
            'nmp.youtube_opt_in.v1',
            JSON.stringify({
              enabled: true,
              riskAcknowledged: true,
              resolverBinary: trimmed,
            }),
          );
        } catch {
          // Ignore storage quota or sandbox errors
        }
      } else {
        setYoutubeOptInEnabled(false);
        setYoutubeRiskChecked(false);
        try {
          window.localStorage.removeItem('nmp.youtube_opt_in.v1');
        } catch {
          // Ignore storage quota or sandbox errors
        }
      }
    },
    [youtubeResolverBin, youtubeRiskChecked],
  );

  const dragDepthRef = useRef(0);
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const freqBufferRef = useRef<Uint8Array<ArrayBuffer> | null>(null);
  const lastTelemetryRef = useRef<PlaybackSyncState | null>(null);

  const activeProvider = useMemo(
    () => getProviderById(activeProviderId),
    [activeProviderId],
  );
  const isLocalPlayable = isPlaybackAvailableInWebPreview(activeProvider);
  const isEnginePlaying = snapshot.state === 'playing';
  const isLocalPlayingWhileViewingOther = !isLocalPlayable && isEnginePlaying;

  // Sync live playback telemetry (isPlaying, trackTitle, trackArtist, energy) to parent
  const emitTelemetry = useCallback(
    (energy: number) => {
      if (!onPlaybackChange) {
        return;
      }
      const next: PlaybackSyncState = {
        isPlaying: snapshot.state === 'playing',
        trackTitle: snapshot.currentTrack?.title ?? '',
        trackArtist: snapshot.currentTrack?.artist ?? '',
        energy: Math.round(energy * 1000) / 1000,
      };
      const prev = lastTelemetryRef.current;
      if (
        prev !== null &&
        prev.isPlaying === next.isPlaying &&
        prev.trackTitle === next.trackTitle &&
        prev.trackArtist === next.trackArtist &&
        Math.abs(prev.energy - next.energy) < 0.005
      ) {
        return;
      }
      lastTelemetryRef.current = next;
      onPlaybackChange(next);
    },
    [onPlaybackChange, snapshot.currentTrack, snapshot.state],
  );

  useEffect(() => {
    if (!onPlaybackChange) {
      return;
    }

    if (snapshot.state !== 'playing') {
      emitTelemetry(0);
      return;
    }

    const sampleEnergy = () => {
      const bins = audioEngine.getFrequencyData();
      freqBufferRef.current = bins;

      let sum = 0;
      for (let i = 0; i < bins.length; i += 1) {
        sum += bins[i];
      }
      const avg = bins.length > 0 ? sum / (bins.length * 255) : 0;

      if (avg > 0.001) {
        emitTelemetry(Math.min(1, avg * 1.9));
        return;
      }

      // Deterministic gentle pulse when running in fallback mode or silent gap
      const phase = audioEngine.getSnapshot().positionSec;
      const syntheticEnergy = 0.28 + 0.16 * Math.abs(Math.sin(phase * 1.7));
      emitTelemetry(syntheticEnergy);
    };

    sampleEnergy();
    const timer = window.setInterval(sampleEnergy, 100);
    return () => {
      window.clearInterval(timer);
    };
  }, [audioEngine, emitTelemetry, onPlaybackChange, snapshot.state]);

  // Build deduplicated Local Library catalog (built-in MIT tracks + loaded local files)
  const localCatalogTracks = useMemo<AudioTrack[]>(() => {
    const byId = new Map<string, AudioTrack>();
    for (const track of BUILTIN_SYNTH_TRACKS) {
      byId.set(track.id, track);
    }
    for (const track of uploadedLocalCatalog) {
      byId.set(track.id, track);
    }
    for (const track of snapshot.queue) {
      if (track.source === 'local-file' && !byId.has(track.id)) {
        byId.set(track.id, track);
      }
    }
    return Array.from(byId.values());
  }, [snapshot.queue, uploadedLocalCatalog]);

  // Build DisplayTracks for the currently viewed provider
  const allProviderTracks = useMemo<DisplayTrack[]>(() => {
    if (isLocalPlayable) {
      return localCatalogTracks.map((track, idx) => {
        const photo = getTrackPhoto(track, idx);
        return {
          id: track.id,
          index: idx + 1,
          title: track.title,
          artist: track.artist,
          album: track.album,
          durationSec: track.durationSec,
          codec: track.codec,
          sampleRateHz: track.sampleRateHz,
          photoSrc: photo.src,
          photoAlt: photo.alt,
          playable: true,
          audioTrack: track,
        };
      });
    }

    return activeProvider.sampleTracks.map((sample, idx) => ({
      id: sample.id,
      index: idx + 1,
      title: sample.title,
      artist: sample.artist,
      album: sample.album,
      durationSec: sample.durationSec,
      codec: sample.codec ?? activeProvider.playbackBackend,
      sampleRateHz: sample.sampleRateHz,
      photoSrc: './assets/photos/stage-gear.jpg',
      photoAlt: `${activeProvider.name} policy preview placeholder`,
      playable: false,
      externalUrl: sample.externalUrl,
      statusNote: sample.statusNote?.[lang],
    }));
  }, [activeProvider, isLocalPlayable, lang, localCatalogTracks]);

  // Filter tracks by search query (preserved across layout changes)
  const filteredTracks = useMemo<DisplayTrack[]>(() => {
    const q = searchQuery.trim().toLowerCase();
    if (!q) {
      return allProviderTracks;
    }
    return allProviderTracks.filter(
      (track) =>
        track.title.toLowerCase().includes(q) ||
        track.artist.toLowerCase().includes(q) ||
        track.album.toLowerCase().includes(q) ||
        track.codec.toLowerCase().includes(q),
    );
  }, [allProviderTracks, searchQuery]);

  // Sortable rows for Classic layout
  const sortedClassicTracks = useMemo<DisplayTrack[]>(() => {
    const copy = [...filteredTracks];
    const dir = sortDirection === 'asc' ? 1 : -1;
    copy.sort((a, b) => {
      switch (sortColumn) {
        case 'index':
          return (a.index - b.index) * dir;
        case 'title':
          return a.title.localeCompare(b.title) * dir;
        case 'artist':
          return a.artist.localeCompare(b.artist) * dir;
        case 'album':
          return a.album.localeCompare(b.album) * dir;
        case 'format':
          return a.codec.localeCompare(b.codec) * dir;
        case 'duration':
          return (a.durationSec - b.durationSec) * dir;
      }
    });
    return copy;
  }, [filteredTracks, sortColumn, sortDirection]);

  const totalFilteredDurationSec = useMemo(
    () => filteredTracks.reduce((acc, track) => acc + Math.max(0, track.durationSec), 0),
    [filteredTracks],
  );

  // Actions
  const handleSelectProvider = useCallback((providerId: ProviderId) => {
    // Strictly never start playback when switching providers
    setActiveProviderId(providerId);
  }, []);

  const handlePlayLocalTrack = useCallback(
    (track: AudioTrack) => {
      if (!isLocalPlayable) {
        return;
      }
      if (snapshot.currentTrack?.id === track.id) {
        audioEngine.togglePlayPause();
        return;
      }
      const played = audioEngine.playTrackById(track.id);
      if (!played) {
        audioEngine.enqueue(track);
        audioEngine.playTrackById(track.id);
      }
    },
    [audioEngine, isLocalPlayable, snapshot.currentTrack],
  );

  const handlePlayMoodCard = useCallback(
    (targetTrackId: string) => {
      if (!isLocalPlayable) {
        return;
      }
      const target =
        localCatalogTracks.find((track) => track.id === targetTrackId) ??
        localCatalogTracks[0];
      if (target) {
        handlePlayLocalTrack(target);
      }
    },
    [handlePlayLocalTrack, isLocalPlayable, localCatalogTracks],
  );

  const handleToggleTransportPlayPause = useCallback(() => {
    if (isLocalPlayable) {
      if (snapshot.queue.length === 0 && localCatalogTracks.length > 0) {
        audioEngine.setQueue(localCatalogTracks, 0, true);
        return;
      }
      audioEngine.togglePlayPause();
      return;
    }

    // If viewing another provider while local audio is playing, allow pausing only
    if (snapshot.state === 'playing') {
      audioEngine.pause();
    }
  }, [audioEngine, isLocalPlayable, localCatalogTracks, snapshot.queue.length, snapshot.state]);

  const handleFilesSelected = useCallback(
    async (files: FileList | readonly File[]) => {
      const added = await audioEngine.loadLocalFiles(files);
      if (added.length > 0) {
        setUploadedLocalCatalog((prev) => [...prev, ...added]);
        setActiveProviderId('local');
        setDropNotice(
          lang === 'de'
            ? `${added.length} lokale Audiodatei(en) im Browser-RAM geladen, 0 Bytes hochgeladen.`
            : `Loaded ${added.length} local audio file(s) in browser RAM — 0 bytes uploaded.`,
        );
      } else {
        setDropNotice(
          lang === 'de'
            ? 'Keine unterstützten Audiodateien erkannt (FLAC, MP3, WAV, OGG, M4A, OPUS).'
            : 'No supported audio files detected (FLAC, MP3, WAV, OGG, M4A, OPUS).',
        );
      }
    },
    [audioEngine, lang],
  );

  const handleFileInputChange = useCallback(
    (event: ChangeEvent<HTMLInputElement>) => {
      if (event.target.files && event.target.files.length > 0) {
        void handleFilesSelected(event.target.files);
      }
      event.target.value = '';
    },
    [handleFilesSelected],
  );

  const handleClearLocalFiles = useCallback(() => {
    setUploadedLocalCatalog([]);
    audioEngine.resetToBuiltinTracks();
    setDropNotice(null);
  }, [audioEngine]);

  const handleDragEnter = useCallback((event: DragEvent<HTMLDivElement>) => {
    event.preventDefault();
    event.stopPropagation();
    dragDepthRef.current += 1;
    setIsDraggingFiles(true);
  }, []);

  const handleDragOver = useCallback((event: DragEvent<HTMLDivElement>) => {
    event.preventDefault();
    event.stopPropagation();
  }, []);

  const handleDragLeave = useCallback((event: DragEvent<HTMLDivElement>) => {
    event.preventDefault();
    event.stopPropagation();
    dragDepthRef.current = Math.max(0, dragDepthRef.current - 1);
    if (dragDepthRef.current === 0) {
      setIsDraggingFiles(false);
    }
  }, []);

  const handleDrop = useCallback(
    (event: DragEvent<HTMLDivElement>) => {
      event.preventDefault();
      event.stopPropagation();
      dragDepthRef.current = 0;
      setIsDraggingFiles(false);
      if (event.dataTransfer.files && event.dataTransfer.files.length > 0) {
        void handleFilesSelected(event.dataTransfer.files);
      }
    },
    [handleFilesSelected],
  );

  const handleSortClick = useCallback((column: SortColumn) => {
    setSortColumn((prevCol) => {
      if (prevCol === column) {
        setSortDirection((prevDir) => (prevDir === 'asc' ? 'desc' : 'asc'));
        return prevCol;
      }
      setSortDirection('asc');
      return column;
    });
  }, []);

  const handleWorkspaceKeyDown = useCallback(
    (event: KeyboardEvent<HTMLDivElement>) => {
      const target = event.target as HTMLElement | null;
      const tag = target?.tagName.toLowerCase();
      if (
        tag === 'input' ||
        tag === 'textarea' ||
        tag === 'select' ||
        tag === 'button' ||
        tag === 'a'
      ) {
        return;
      }

      if (event.code === 'Space') {
        event.preventDefault();
        handleToggleTransportPlayPause();
      } else if (event.key === 'm' || event.key === 'M') {
        event.preventDefault();
        audioEngine.toggleMute();
      } else if (event.shiftKey && event.key === 'ArrowRight' && isLocalPlayable) {
        event.preventDefault();
        audioEngine.seek(snapshot.positionSec + 5);
      } else if (event.shiftKey && event.key === 'ArrowLeft' && isLocalPlayable) {
        event.preventDefault();
        audioEngine.seek(snapshot.positionSec - 5);
      }
    },
    [audioEngine, handleToggleTransportPlayPause, isLocalPlayable, snapshot.positionSec],
  );

  // Active artwork & transport info
  const activeTrack = snapshot.currentTrack;
  const activeTrackPhoto = useMemo(() => {
    if (!activeTrack) {
      return null;
    }
    return getTrackPhoto(activeTrack, Math.max(0, snapshot.currentIndex));
  }, [activeTrack, snapshot.currentIndex]);

  const transportBackendBadge = useMemo(
    () =>
      getTransportBackendBadge(
        activeProvider,
        isLocalPlayingWhileViewingOther,
        lang,
      ),
    [activeProvider, isLocalPlayingWhileViewingOther, lang],
  );

  const transportPlayDisabled =
    !isLocalPlayable && snapshot.state !== 'playing';
  const transportNavDisabled = !isLocalPlayable || snapshot.queue.length === 0;
  const transportSeekDisabled =
    !isLocalPlayable || !activeTrack || snapshot.durationSec <= 0;

  const repeatAriaLabel =
    snapshot.repeatMode === 'one'
      ? t.player.transport.repeatOne
      : snapshot.repeatMode === 'all'
        ? t.player.transport.repeatAll
        : t.player.transport.repeatOff;

  const readAdrLabel = lang === 'de' ? 'ADR lesen' : 'Read ADR';
  const listenAgainLabel = lang === 'de' ? 'Erneut anhören' : 'Listen again';
  const editorialShelfHeading =
    lang === 'de' ? 'Ausgewählte lokale Aufnahmen' : 'Featured local sessions';
  const moodShelfHeading =
    lang === 'de' ? 'Stimmungen & Schnellwahl' : 'Moods & quick picks';

  const renderPolicyOrProviderBanner = () => {
    if (isLocalPlayable) {
      return null;
    }

    const isYouTube = activeProvider.id === 'youtube';
    const isYouTubeConnected = isYouTube && youtubeOptInEnabled;
    const isBlocked = activeProvider.gateStatus === 'blocked';
    const isApproval = activeProvider.gateStatus === 'requires-approval';
    const bannerClass = isYouTubeConnected
      ? 'policy-banner is-warn'
      : isBlocked
        ? 'policy-banner is-error'
        : isApproval
          ? 'policy-banner is-warn'
          : 'policy-banner is-info';

    return (
      <div
        className={bannerClass}
        role="region"
        aria-label={`${activeProvider.name} policy status`}
        data-testid="provider-policy-banner"
        style={{ flexWrap: 'wrap', alignItems: 'center' }}
      >
        {isBlocked || isApproval ? (
          <ShieldAlert
            size={18}
            className="policy-banner-icon"
            aria-hidden="true"
          />
        ) : activeProvider.category === 'external' ? (
          <ExternalLink
            size={18}
            className="policy-banner-icon"
            aria-hidden="true"
          />
        ) : (
          <Info
            size={18}
            className="policy-banner-icon"
            aria-hidden="true"
          />
        )}

        <div className="policy-banner-content">
          <div
            style={{
              display: 'flex',
              flexWrap: 'wrap',
              alignItems: 'center',
              gap: 8,
              marginBottom: 4,
            }}
          >
            <p className="policy-banner-title" style={{ margin: 0 }}>
              {activeProvider.name}:{' '}
              {isYouTubeConnected
                ? lang === 'de'
                  ? 'Auf eigene Gefahr verbunden (eigenes yt-dlp)'
                  : 'Connected at your own risk (BYO yt-dlp)'
                : getGateStatusHeadline(activeProvider, lang)}
            </p>
            <span className="track-codec-pill">
              {isYouTubeConnected ? 'BYO yt-dlp (Opt-In)' : activeProvider.playbackBackend}
            </span>
            <span className="track-codec-pill">{activeProvider.adrId}</span>
          </div>

          <p className="policy-banner-text" style={{ marginBottom: 6 }}>
            {activeProvider.gateSummary[lang]}
          </p>

          <p
            className="policy-banner-text"
            style={{ fontSize: 12, opacity: 0.92 }}
          >
            {activeProvider.category === 'self-hosted' || activeProvider.id === 'radio'
              ? activeProvider.authModel[lang]
              : activeProvider.multiServiceRule[lang]}
          </p>

          <div
            className="cap-chip-list"
            style={{ marginTop: 8 }}
          >
            <span className={`cap-chip ${activeProvider.dspAllowed ? 'is-yes' : 'is-no'}`}>
              {t.providers.capabilityLabels.dspAllowed}:{' '}
              {activeProvider.dspAllowed ? t.providers.yes : t.providers.no}
            </span>
            <span
              className={`cap-chip ${
                activeProvider.multiServiceQueueAllowed ? 'is-yes' : 'is-no'
              }`}
            >
              {t.providers.capabilityLabels.multiServiceQueue}:{' '}
              {activeProvider.multiServiceQueueAllowed
                ? t.providers.yes
                : t.providers.no}
            </span>
            <span className="cap-chip">
              {lang === 'de' ? 'Browser-Vorschau' : 'Browser preview'}:{' '}
              {lang === 'de' ? '0 Netzwerkaufrufe' : '0 network calls'}
            </span>
          </div>

          {isYouTube ? (
            <div
              data-testid="yt-opt-in-panel"
              style={{
                marginTop: 12,
                padding: '10px 12px',
                borderRadius: 10,
                border: '1px solid var(--border)',
                background: 'var(--surface-2)',
                display: 'flex',
                flexDirection: 'column',
                gap: 8,
              }}
            >
              {isYouTubeConnected ? (
                <>
                  <p
                    className="policy-banner-text"
                    style={{ margin: 0, fontSize: 12 }}
                    data-testid="yt-opt-in-active-note"
                  >
                    {lang === 'de'
                      ? `Opt-In aktiv für lokalen Resolver „${youtubeResolverBin}“. Die eigentliche Ausführung erfolgt ausschliesslich lokal in der nativen Rust-Desktop-App (0 Browser-Netzwerkaufrufe, kein gebündelter DRM-/Werbe-Bypass).`
                      : `Opt-in active for local resolver "${youtubeResolverBin}". Actual execution runs locally only inside the native Rust desktop app (0 browser network calls, zero bundled DRM/ad bypass).`}
                  </p>
                  <div style={{ display: 'flex', flexWrap: 'wrap', gap: 8, alignItems: 'center' }}>
                    <button
                      type="button"
                      className="btn-secondary"
                      onClick={() => handleToggleYouTubeOptIn(false)}
                      data-testid="yt-disconnect-risk-btn"
                    >
                      {lang === 'de'
                        ? 'Trennen (ADR-002-Standard wiederherstellen)'
                        : 'Disconnect (restore ADR-002 default)'}
                    </button>
                  </div>
                </>
              ) : (
                <>
                  <div style={{ display: 'flex', flexWrap: 'wrap', gap: 8, alignItems: 'center' }}>
                    <label
                      htmlFor="yt-resolver-input"
                      style={{ fontSize: 12, color: 'var(--ink-2)', fontWeight: 500 }}
                    >
                      {lang === 'de' ? 'Lokales yt-dlp-Binary:' : 'Local yt-dlp binary:'}
                    </label>
                    <input
                      id="yt-resolver-input"
                      data-testid="yt-resolver-input"
                      type="text"
                      value={youtubeResolverBin}
                      onChange={(e) => setYoutubeResolverBin(e.target.value)}
                      placeholder="yt-dlp"
                      style={{
                        background: 'var(--surface)',
                        color: 'var(--ink)',
                        border: '1px solid var(--border)',
                        borderRadius: 6,
                        padding: '4px 8px',
                        fontSize: 12,
                        fontFamily: 'var(--font-mono)',
                        minWidth: 160,
                      }}
                    />
                  </div>
                  <label
                    style={{
                      display: 'flex',
                      alignItems: 'flex-start',
                      gap: 8,
                      fontSize: 12,
                      color: 'var(--ink-2)',
                      cursor: 'pointer',
                    }}
                  >
                    <input
                      type="checkbox"
                      data-testid="yt-risk-checkbox"
                      checked={youtubeRiskChecked}
                      onChange={(e) => setYoutubeRiskChecked(e.target.checked)}
                      style={{ marginTop: 2 }}
                    />
                    <span>
                      {lang === 'de'
                        ? 'Ich übernehme die alleinige Verantwortung für YouTube-Nutzungsbedingungen (ToS) und nutze mein eigenes lokales yt-dlp-Binary in der Desktop-App.'
                        : 'I accept sole responsibility for YouTube Terms of Service (ToS) risks and use my own locally installed yt-dlp binary in the desktop app.'}
                    </span>
                  </label>
                  <div style={{ display: 'flex', flexWrap: 'wrap', gap: 8, alignItems: 'center' }}>
                    <button
                      type="button"
                      className="btn-primary"
                      disabled={!youtubeRiskChecked || youtubeResolverBin.trim().length === 0}
                      onClick={() => handleToggleYouTubeOptIn(true)}
                      data-testid="yt-connect-risk-btn"
                      style={{
                        opacity:
                          !youtubeRiskChecked || youtubeResolverBin.trim().length === 0 ? 0.5 : 1,
                      }}
                    >
                      {lang === 'de'
                        ? 'Auf eigene Gefahr verbinden'
                        : 'Connect at your own risk'}
                    </button>
                    <a
                      href="https://music.youtube.com/"
                      target="_blank"
                      rel="noopener noreferrer"
                      className="btn-secondary"
                    >
                      <ExternalLink size={14} aria-hidden="true" />
                      <span>
                        {lang === 'de' ? 'Im Browser öffnen' : 'Open in browser'}
                      </span>
                    </a>
                  </div>
                </>
              )}
            </div>
          ) : null}
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexShrink: 0 }}>
          {onInspectAdr ? (
            <button
              type="button"
              className="btn-secondary"
              onClick={() => onInspectAdr(activeProvider.id)}
              data-testid="provider-read-adr-btn"
            >
              <FileText size={14} aria-hidden="true" />
              <span>{readAdrLabel}</span>
            </button>
          ) : null}
        </div>
      </div>
    );
  };

  const renderTrackRowActions = (track: DisplayTrack) => {
    if (track.playable && track.audioTrack) {
      const audioTrack = track.audioTrack;
      return (
        <div className="track-row-actions">
          <button
            type="button"
            className="icon-btn"
            onClick={() => audioEngine.playNext(audioTrack)}
            aria-label={`${t.player.transport.playNext}: ${track.title}`}
            title={t.player.transport.playNext}
          >
            <SkipForward size={14} aria-hidden="true" />
          </button>
          <button
            type="button"
            className="icon-btn"
            onClick={() => audioEngine.enqueue(audioTrack)}
            aria-label={`${t.player.transport.addToQueue}: ${track.title}`}
            title={t.player.transport.addToQueue}
          >
            <Plus size={14} aria-hidden="true" />
          </button>
        </div>
      );
    }

    if (track.externalUrl) {
      return (
        <a
          href={track.externalUrl}
          target="_blank"
          rel="noopener noreferrer"
          className="btn-ghost"
          aria-label={`${t.player.transport.openExternal}: ${track.title}`}
        >
          <ExternalLink size={13} aria-hidden="true" />
          <span>{t.player.transport.openExternal}</span>
        </a>
      );
    }

    return onInspectAdr ? (
      <button
        type="button"
        className="btn-ghost"
        onClick={() => onInspectAdr(activeProvider.id)}
      >
        <FileText size={13} aria-hidden="true" />
        <span>{readAdrLabel}</span>
      </button>
    ) : null;
  };

  const renderEmptySearch = () => (
    <div
      style={{
        padding: '28px 18px',
        textAlign: 'center',
        borderRadius: 12,
        border: '1px solid var(--border)',
        backgroundColor: 'var(--surface-2)',
        display: 'flex',
        flexDirection: 'column',
        alignItems: 'center',
        gap: 10,
      }}
    >
      <p style={{ margin: 0, color: 'var(--ink-2)', fontSize: 13.5 }}>
        {t.player.sources.noTracksMatch}
      </p>
      <button
        type="button"
        className="btn-secondary"
        onClick={() => setSearchQuery('')}
      >
        {t.player.sources.resetFilters}
      </button>
    </div>
  );

  const renderLibraryView = () => {
    const shelfTracks = isLocalPlayable
      ? BUILTIN_SYNTH_TRACKS.slice(0, 6)
      : [];

    return (
      <div className="player-main" data-testid="layout-library">
        {renderPolicyOrProviderBanner()}

        {isLocalPlayable ? (
          <>
            <section aria-label={editorialShelfHeading}>
              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  marginBottom: 10,
                }}
              >
                <h3
                  style={{
                    margin: 0,
                    fontSize: 13,
                    fontWeight: 600,
                    letterSpacing: '0.03em',
                    textTransform: 'uppercase',
                    color: 'var(--ink-2)',
                  }}
                >
                  {editorialShelfHeading}
                </h3>
                <span
                  style={{
                    fontSize: 12,
                    color: 'var(--ink-2)',
                  }}
                >
                  {t.player.sources.builtInMitTracksHeading}
                </span>
              </div>

              <div className="album-grid">
                {shelfTracks.map((track, idx) => {
                  const photo = getTrackPhoto(track, idx);
                  const isCurrent = snapshot.currentTrack?.id === track.id;
                  const isTrackPlaying = isCurrent && isEnginePlaying;

                  return (
                    <article
                      key={track.id}
                      className={`album-card${isCurrent ? ' is-active' : ''}`}
                    >
                      <div className="album-art-wrap">
                        <img
                          src={photo.src}
                          alt={photo.alt}
                          loading="lazy"
                          className="album-art"
                        />
                        <div
                          aria-hidden="true"
                          style={{
                            position: 'absolute',
                            inset: 0,
                            background:
                              'linear-gradient(to top, rgba(9,9,11,0.58) 0%, rgba(9,9,11,0.04) 55%, transparent 100%)',
                            pointerEvents: 'none',
                          }}
                        />
                        <button
                          type="button"
                          className="album-play-fab"
                          onClick={() => handlePlayLocalTrack(track)}
                          aria-label={
                            isTrackPlaying
                              ? `${t.player.transport.pause} ${track.title}`
                              : `${t.player.transport.play} ${track.title}`
                          }
                        >
                          {isTrackPlaying ? (
                            <Pause size={16} aria-hidden="true" />
                          ) : (
                            <Play size={16} aria-hidden="true" />
                          )}
                        </button>
                      </div>

                      <div
                        style={{
                          display: 'flex',
                          flexDirection: 'column',
                          gap: 2,
                          minWidth: 0,
                        }}
                      >
                        <span
                          className="album-title"
                          style={{
                            fontSize: 13.5,
                            color: isCurrent ? 'var(--accent-text)' : 'var(--ink)',
                          }}
                        >
                          {track.title}
                        </span>
                        <span
                          className="album-sub tabular-nums"
                          style={{ fontSize: 12 }}
                        >
                          {track.artist} · {formatDuration(track.durationSec)}
                        </span>
                      </div>
                    </article>
                  );
                })}
              </div>
            </section>

            {/* Local Audio Drop Strip */}
            <div
              className={`audio-dropzone${isDraggingFiles ? ' is-dragging' : ''}`}
              role="region"
              aria-label={t.player.sources.localFiles}
            >
              <div className="audio-dropzone-info">
                <span className="audio-dropzone-icon" aria-hidden="true">
                  <Upload size={17} />
                </span>
                <div style={{ minWidth: 0 }}>
                  <p className="audio-dropzone-title">
                    {t.player.sources.dropTitle}
                  </p>
                  <p className="audio-dropzone-sub">
                    {t.player.sources.dropSubtitle}
                  </p>
                </div>
              </div>
              <div className="audio-dropzone-actions">
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={() => fileInputRef.current?.click()}
                >
                  <Upload size={14} aria-hidden="true" />
                  <span>{t.player.sources.chooseAudioFiles}</span>
                </button>
                {snapshot.localFilesCount > 0 || uploadedLocalCatalog.length > 0 ? (
                  <button
                    type="button"
                    className="btn-ghost"
                    onClick={handleClearLocalFiles}
                  >
                    <Trash2 size={14} aria-hidden="true" />
                    <span>{t.player.sources.clearLocalFiles}</span>
                  </button>
                ) : null}
              </div>
            </div>
          </>
        ) : null}

        {/* Tracklist Rows */}
        {filteredTracks.length === 0 ? (
          renderEmptySearch()
        ) : (
          <div className="track-table-wrap">
            <table className="track-table">
              <thead>
                <tr>
                  <th scope="col" style={{ width: 52 }}>
                    {t.player.table.colIndex}
                  </th>
                  <th scope="col">{t.player.table.colTitle}</th>
                  <th scope="col">{t.player.table.colAlbum}</th>
                  <th scope="col">{t.player.table.colFormat}</th>
                  <th scope="col" style={{ textAlign: 'right' }}>
                    {t.player.table.colDuration}
                  </th>
                  <th scope="col" style={{ textAlign: 'right' }}>
                    {t.player.table.colActions}
                  </th>
                </tr>
              </thead>
              <tbody>
                {filteredTracks.map((track) => {
                  const isCurrent =
                    isLocalPlayable && snapshot.currentTrack?.id === track.id;
                  const isTrackPlaying = isCurrent && isEnginePlaying;

                  return (
                    <tr
                      key={track.id}
                      className={`track-row${isCurrent ? ' is-active' : ''}`}
                    >
                      <td>
                        <button
                          type="button"
                          className={`icon-btn${isCurrent ? ' is-active' : ''}`}
                          disabled={!track.playable}
                          onClick={() => {
                            if (track.audioTrack) {
                              handlePlayLocalTrack(track.audioTrack);
                            }
                          }}
                          aria-label={
                            track.playable
                              ? isTrackPlaying
                                ? `${t.player.transport.pause} ${track.title}`
                                : `${t.player.transport.play} ${track.title}`
                              : `${track.title}: ${getGateStatusHeadline(
                                  activeProvider,
                                  lang,
                                )}`
                          }
                          title={
                            track.playable
                              ? isTrackPlaying
                                ? t.player.transport.pause
                                : t.player.transport.play
                              : track.statusNote ??
                                getGateStatusHeadline(activeProvider, lang)
                          }
                        >
                          {isTrackPlaying ? (
                            <Pause size={14} aria-hidden="true" />
                          ) : (
                            <Play size={14} aria-hidden="true" />
                          )}
                        </button>
                      </td>

                      <td>
                        <div className="track-title-cell">
                          <span
                            className="track-art-thumb"
                            style={{ overflow: 'hidden', padding: 0 }}
                          >
                            <img
                              src={track.photoSrc}
                              alt=""
                              aria-hidden="true"
                              loading="lazy"
                              style={{
                                width: '100%',
                                height: '100%',
                                objectFit: 'cover',
                                display: 'block',
                              }}
                            />
                          </span>
                          <div className="track-title-stack">
                            <span className="track-title-text">
                              {track.title}
                            </span>
                            <span className="track-artist-sub">
                              {track.artist}
                              {track.statusNote ? ` · ${track.statusNote}` : ''}
                            </span>
                          </div>
                        </div>
                      </td>

                      <td style={{ color: 'var(--ink-2)' }}>{track.album}</td>

                      <td>
                        <span className="track-codec-pill">{track.codec}</span>
                      </td>

                      <td style={{ textAlign: 'right' }}>
                        <span className="track-duration tabular-nums">
                          {track.durationSec > 0
                            ? formatDuration(track.durationSec)
                            : '--:--'}
                        </span>
                      </td>

                      <td style={{ textAlign: 'right' }}>
                        {renderTrackRowActions(track)}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      </div>
    );
  };

  const renderDiscoveryView = () => {
    return (
      <div className="player-layout-discovery" data-testid="layout-discovery">
        {renderPolicyOrProviderBanner()}

        <section aria-label={moodShelfHeading}>
          <div
            style={{
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              marginBottom: 10,
            }}
          >
            <h3
              style={{
                margin: 0,
                fontSize: 13,
                fontWeight: 600,
                letterSpacing: '0.03em',
                textTransform: 'uppercase',
                color: 'var(--ink-2)',
              }}
            >
              {moodShelfHeading}
            </h3>
            <span style={{ fontSize: 12, color: 'var(--ink-2)' }}>
              {isLocalPlayable
                ? lang === 'de'
                  ? 'Lokale Web-Audio-Wiedergabe'
                  : 'Local Web Audio playback'
                : `${activeProvider.name} · ${activeProvider.playbackBackend}`}
            </span>
          </div>

          <div
            className="discovery-grid"
            style={{
              gridTemplateColumns: 'repeat(auto-fill, minmax(230px, 1fr))',
            }}
          >
            {DISCOVERY_MOOD_SHELF.map((card) => {
              const isCardPlaying =
                isLocalPlayable &&
                isEnginePlaying &&
                snapshot.currentTrack?.id === card.targetTrackId;

              return (
                <article
                  key={card.id}
                  className={`discovery-card${isCardPlaying ? ' is-active' : ''}`}
                >
                  <div
                    className="discovery-card-art"
                    style={{
                      padding: 0,
                      overflow: 'hidden',
                    }}
                  >
                    <img
                      src={card.photoSrc}
                      alt={card.photoAlt}
                      loading="lazy"
                      style={{
                        position: 'absolute',
                        inset: 0,
                        width: '100%',
                        height: '100%',
                        objectFit: 'cover',
                        display: 'block',
                      }}
                    />
                    <div
                      aria-hidden="true"
                      style={{
                        position: 'absolute',
                        inset: 0,
                        background:
                          'linear-gradient(to top, rgba(9,9,11,0.72) 0%, rgba(9,9,11,0.18) 60%, rgba(9,9,11,0.35) 100%)',
                      }}
                    />
                    <div
                      className="discovery-card-art-top"
                      style={{ position: 'relative', zIndex: 1, padding: 12 }}
                    >
                      <span
                        className="status-badge"
                        style={{
                          backgroundColor: 'rgba(13, 13, 16, 0.78)',
                          borderColor: 'rgba(255, 255, 255, 0.2)',
                          color: '#FAFAFA',
                        }}
                      >
                        {card.tag[lang]}
                      </span>
                    </div>
                    <button
                      type="button"
                      className="discovery-play-fab"
                      disabled={!isLocalPlayable}
                      onClick={() => handlePlayMoodCard(card.targetTrackId)}
                      aria-label={
                        isLocalPlayable
                          ? isCardPlaying
                            ? `${t.player.transport.pause} ${card.title[lang]}`
                            : `${t.player.transport.play} ${card.title[lang]}`
                          : `${card.title[lang]}: ${getGateStatusHeadline(
                              activeProvider,
                              lang,
                            )}`
                      }
                      style={{
                        zIndex: 1,
                        opacity: isLocalPlayable ? 1 : 0.45,
                        cursor: isLocalPlayable ? 'pointer' : 'not-allowed',
                      }}
                    >
                      {isCardPlaying ? (
                        <Pause size={16} aria-hidden="true" />
                      ) : (
                        <Play size={16} aria-hidden="true" />
                      )}
                    </button>
                  </div>

                  <div className="discovery-card-body">
                    <h4 className="discovery-card-title">{card.title[lang]}</h4>
                    <p className="discovery-card-meta">{card.subtitle[lang]}</p>
                  </div>
                </article>
              );
            })}
          </div>
        </section>

        {/* Listen again rows */}
        <section aria-label={listenAgainLabel}>
          <h3
            style={{
              margin: '4px 0 10px',
              fontSize: 13,
              fontWeight: 600,
              letterSpacing: '0.03em',
              textTransform: 'uppercase',
              color: 'var(--ink-2)',
            }}
          >
            {listenAgainLabel}
          </h3>

          {filteredTracks.length === 0 ? (
            renderEmptySearch()
          ) : (
            <div
              style={{
                display: 'grid',
                gridTemplateColumns: 'repeat(auto-fill, minmax(280px, 1fr))',
                gap: 8,
              }}
            >
              {filteredTracks.map((track) => {
                const isCurrent =
                  isLocalPlayable && snapshot.currentTrack?.id === track.id;
                const isTrackPlaying = isCurrent && isEnginePlaying;

                return (
                  <div
                    key={track.id}
                    className={`queue-item${isCurrent ? ' is-current' : ''}`}
                    style={{ padding: '8px 10px' }}
                  >
                    <button
                      type="button"
                      className={`icon-btn${isCurrent ? ' is-active' : ''}`}
                      disabled={!track.playable}
                      onClick={() => {
                        if (track.audioTrack) {
                          handlePlayLocalTrack(track.audioTrack);
                        }
                      }}
                      aria-label={
                        track.playable
                          ? isTrackPlaying
                            ? `${t.player.transport.pause} ${track.title}`
                            : `${t.player.transport.play} ${track.title}`
                          : `${track.title}: ${getGateStatusHeadline(
                              activeProvider,
                              lang,
                            )}`
                      }
                    >
                      {isTrackPlaying ? (
                        <Pause size={14} aria-hidden="true" />
                      ) : (
                        <Play size={14} aria-hidden="true" />
                      )}
                    </button>

                    <span
                      className="track-art-thumb"
                      style={{
                        width: 36,
                        height: 36,
                        overflow: 'hidden',
                        padding: 0,
                      }}
                    >
                      <img
                        src={track.photoSrc}
                        alt=""
                        aria-hidden="true"
                        loading="lazy"
                        style={{
                          width: '100%',
                          height: '100%',
                          objectFit: 'cover',
                          display: 'block',
                        }}
                      />
                    </span>

                    <div className="queue-item-info">
                      <div className="queue-item-title">{track.title}</div>
                      <div className="queue-item-meta">
                        {track.artist} · {track.codec}
                      </div>
                    </div>

                    <span className="track-duration tabular-nums">
                      {track.durationSec > 0
                        ? formatDuration(track.durationSec)
                        : '--:--'}
                    </span>

                    {track.externalUrl ? (
                      <a
                        href={track.externalUrl}
                        target="_blank"
                        rel="noopener noreferrer"
                        className="icon-btn"
                        aria-label={`${t.player.transport.openExternal}: ${track.title}`}
                        title={t.player.transport.openExternal}
                      >
                        <ExternalLink size={14} aria-hidden="true" />
                      </a>
                    ) : null}
                  </div>
                );
              })}
            </div>
          )}
        </section>
      </div>
    );
  };

  const renderSortButton = (
    column: SortColumn,
    label: string,
    alignRight = false,
  ) => {
    const isActiveSort = sortColumn === column;
    return (
      <button
        type="button"
        onClick={() => handleSortClick(column)}
        style={{
          display: 'inline-flex',
          alignItems: 'center',
          justifyContent: alignRight ? 'flex-end' : 'flex-start',
          gap: 4,
          minHeight: 44,
          border: 0,
          padding: 0,
          background: 'transparent',
          color: isActiveSort ? 'var(--ink)' : 'inherit',
          font: 'inherit',
          fontWeight: isActiveSort ? 600 : 500,
          textTransform: 'uppercase',
          letterSpacing: '0.04em',
          cursor: 'pointer',
          width: alignRight ? '100%' : 'auto',
        }}
      >
        <span>{label}</span>
        {isActiveSort ? (
          sortDirection === 'asc' ? (
            <ArrowUp size={12} aria-hidden="true" />
          ) : (
            <ArrowDown size={12} aria-hidden="true" />
          )
        ) : null}
      </button>
    );
  };

  const renderClassicView = () => {
    const getAriaSort = (
      col: SortColumn,
    ): 'ascending' | 'descending' | 'none' => {
      if (sortColumn !== col) {
        return 'none';
      }
      return sortDirection === 'asc' ? 'ascending' : 'descending';
    };

    const timeHeader = lang === 'de' ? 'Zeit' : 'Time';

    return (
      <div className="player-layout-classic" data-testid="layout-classic">
        <div className="classic-main-pane" style={{ flex: 1 }}>
          {renderPolicyOrProviderBanner()}

          {sortedClassicTracks.length === 0 ? (
            renderEmptySearch()
          ) : (
            <div className="track-table-wrap">
              <table
                className="track-table"
                aria-label={
                  lang === 'de'
                    ? 'Klassische sortierbare Titeltabelle'
                    : 'Classic sortable track table'
                }
              >
                <thead>
                  <tr>
                    <th scope="col" aria-sort={getAriaSort('index')} style={{ width: 58 }}>
                      {renderSortButton('index', t.player.table.colIndex)}
                    </th>
                    <th scope="col" aria-sort={getAriaSort('title')}>
                      {renderSortButton('title', t.player.table.colTitle)}
                    </th>
                    <th scope="col" aria-sort={getAriaSort('artist')}>
                      {renderSortButton('artist', t.player.table.colArtist)}
                    </th>
                    <th scope="col" aria-sort={getAriaSort('album')}>
                      {renderSortButton('album', t.player.table.colAlbum)}
                    </th>
                    <th scope="col" aria-sort={getAriaSort('format')}>
                      {renderSortButton('format', t.player.table.colFormat)}
                    </th>
                    <th
                      scope="col"
                      aria-sort={getAriaSort('duration')}
                      style={{ textAlign: 'right' }}
                    >
                      {renderSortButton('duration', timeHeader, true)}
                    </th>
                    <th scope="col" style={{ textAlign: 'right', width: 92 }}>
                      {t.player.table.colActions}
                    </th>
                  </tr>
                </thead>
                <tbody>
                  {sortedClassicTracks.map((track) => {
                    const isCurrent =
                      isLocalPlayable && snapshot.currentTrack?.id === track.id;
                    const isTrackPlaying = isCurrent && isEnginePlaying;

                    return (
                      <tr
                        key={track.id}
                        className={`track-row${isCurrent ? ' is-active' : ''}`}
                      >
                        <td className="tabular-nums">
                          <button
                            type="button"
                            className="btn-ghost"
                            disabled={!track.playable}
                            onClick={() => {
                              if (track.audioTrack) {
                                handlePlayLocalTrack(track.audioTrack);
                              }
                            }}
                            aria-label={
                              track.playable
                                ? isTrackPlaying
                                  ? `${t.player.transport.pause} ${track.title}`
                                  : `${t.player.transport.play} ${track.title}`
                                : `${track.title}: ${getGateStatusHeadline(
                                    activeProvider,
                                    lang,
                                  )}`
                            }
                            style={{
                              minWidth: 44,
                              minHeight: 44,
                              padding: '0 8px',
                            }}
                          >
                            {isTrackPlaying ? (
                              <Pause size={12} aria-hidden="true" />
                            ) : isCurrent ? (
                              <Play size={12} aria-hidden="true" />
                            ) : (
                              <span>{track.index}</span>
                            )}
                          </button>
                        </td>
                        <td>
                          <span className="track-title-text">{track.title}</span>
                        </td>
                        <td style={{ color: 'var(--ink-2)' }}>
                          {track.artist}
                        </td>
                        <td style={{ color: 'var(--ink-2)' }}>
                          {track.album}
                        </td>
                        <td>
                          <span className="track-codec-pill">{track.codec}</span>
                        </td>
                        <td style={{ textAlign: 'right' }}>
                          <span className="track-duration tabular-nums">
                            {track.durationSec > 0
                              ? formatDuration(track.durationSec)
                              : '--:--'}
                          </span>
                        </td>
                        <td style={{ textAlign: 'right' }}>
                          {renderTrackRowActions(track)}
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          )}
        </div>

        <div className="classic-statusbar">
          <span className="tabular-nums">
            {sortedClassicTracks.length} {t.player.queue.countLabel} ·{' '}
            {formatDuration(totalFilteredDurationSec)}
          </span>
          <span>
            {activeProvider.name} · {activeProvider.playbackBackend} ·{' '}
            {snapshot.mode === 'webaudio' ? 'Web Audio API' : 'Fallback'}
          </span>
        </div>
      </div>
    );
  };

  return (
    <div
      className="player-shell"
      data-density={density}
      data-layout={activeLayout}
      data-testid="player-workspace"
      onDragEnter={handleDragEnter}
      onDragOver={handleDragOver}
      onDragLeave={handleDragLeave}
      onDrop={handleDrop}
      onKeyDown={handleWorkspaceKeyDown}
      style={{ position: 'relative' }}
    >
      {/* Local audio file input */}
      <input
        ref={fileInputRef}
        type="file"
        accept="audio/*,.flac,.mp3,.wav,.ogg,.m4a,.opus"
        multiple
        className="sr-only"
        tabIndex={-1}
        aria-hidden="true"
        onChange={handleFileInputChange}
        aria-label={t.player.sources.chooseAudioFiles}
        data-testid="local-audio-file-input"
      />

      {/* Drag & Drop Overlay */}
      {isDraggingFiles ? (
        <div
          style={{
            position: 'absolute',
            inset: 0,
            zIndex: 30,
            backgroundColor: 'rgba(13, 13, 16, 0.78)',
            display: 'flex',
            flexDirection: 'column',
            alignItems: 'center',
            justifyContent: 'center',
            gap: 10,
            padding: 24,
            border: '2px dashed var(--accent)',
            borderRadius: 16,
            color: '#FAFAFA',
            pointerEvents: 'none',
          }}
        >
          <Upload size={28} aria-hidden="true" />
          <strong style={{ fontSize: 16, fontWeight: 600 }}>
            {t.player.sources.dropTitle}
          </strong>
          <span style={{ fontSize: 13, opacity: 0.85 }}>
            {t.player.sources.dropSubtitle}
          </span>
        </div>
      ) : null}

      {/* Top Bar */}
      <div className="player-toolbar">
        <div className="player-toolbar-group">
          {/* Layout Switcher */}
          <div
            className="segmented-tabs"
            role="tablist"
            aria-label={t.player.layouts.label}
          >
            <button
              ref={(node) => {
                layoutTabRefs.current.library = node;
              }}
              id="layout-tab-library"
              type="button"
              role="tab"
              aria-selected={activeLayout === 'library'}
              aria-controls="player-stage-panel"
              tabIndex={activeLayout === 'library' ? 0 : -1}
              className={`segmented-tab${
                activeLayout === 'library' ? ' is-active' : ''
              }`}
              onClick={() => handleLayoutChange('library')}
              onKeyDown={(event) => handleLayoutTabKeyDown(event, 'library')}
            >
              <LayoutGrid size={14} aria-hidden="true" />
              <span>{t.player.layouts.library}</span>
            </button>
            <button
              ref={(node) => {
                layoutTabRefs.current.discovery = node;
              }}
              id="layout-tab-discovery"
              type="button"
              role="tab"
              aria-selected={activeLayout === 'discovery'}
              aria-controls="player-stage-panel"
              tabIndex={activeLayout === 'discovery' ? 0 : -1}
              className={`segmented-tab${
                activeLayout === 'discovery' ? ' is-active' : ''
              }`}
              onClick={() => handleLayoutChange('discovery')}
              onKeyDown={(event) => handleLayoutTabKeyDown(event, 'discovery')}
            >
              <Compass size={14} aria-hidden="true" />
              <span>{t.player.layouts.discovery}</span>
            </button>
            <button
              ref={(node) => {
                layoutTabRefs.current.classic = node;
              }}
              id="layout-tab-classic"
              type="button"
              role="tab"
              aria-selected={activeLayout === 'classic'}
              aria-controls="player-stage-panel"
              tabIndex={activeLayout === 'classic' ? 0 : -1}
              className={`segmented-tab${
                activeLayout === 'classic' ? ' is-active' : ''
              }`}
              onClick={() => handleLayoutChange('classic')}
              onKeyDown={(event) => handleLayoutTabKeyDown(event, 'classic')}
            >
              <Table2 size={14} aria-hidden="true" />
              <span>{t.player.layouts.classic}</span>
            </button>
          </div>

          {/* Density Toggle */}
          <div
            className="segmented-tabs density-tabs"
            role="group"
            aria-label={t.player.appearance.densityLabel}
          >
            <button
              type="button"
              className={`segmented-tab${
                density === 'comfortable' ? ' is-active' : ''
              }`}
              aria-pressed={density === 'comfortable'}
              onClick={() => setDensity('comfortable')}
            >
              {t.player.appearance.densityComfortable}
            </button>
            <button
              type="button"
              className={`segmented-tab${
                density === 'compact' ? ' is-active' : ''
              }`}
              aria-pressed={density === 'compact'}
              onClick={() => setDensity('compact')}
            >
              {t.player.appearance.densityCompact}
            </button>
          </div>
        </div>

        {/* Search Input */}
        <div className="player-search-wrap">
          <Search
            size={15}
            className="player-search-icon"
            aria-hidden="true"
          />
          <input
            type="search"
            className="player-search-input"
            value={searchQuery}
            onChange={(event) => setSearchQuery(event.target.value)}
            placeholder={t.player.sources.searchPlaceholder}
            aria-label={t.player.sources.searchPlaceholder}
            data-testid="player-search-input"
            style={searchQuery ? { paddingRight: 44 } : undefined}
          />
          {searchQuery ? (
            <button
              type="button"
              onClick={() => setSearchQuery('')}
              aria-label={t.player.sources.resetFilters}
              style={{
                position: 'absolute',
                right: 0,
                border: 0,
                background: 'transparent',
                color: 'var(--ink-2)',
                cursor: 'pointer',
                display: 'inline-flex',
                alignItems: 'center',
                justifyContent: 'center',
                minWidth: 44,
                minHeight: 44,
                borderRadius: 9999,
              }}
            >
              <X size={14} aria-hidden="true" />
            </button>
          ) : null}
        </div>

        {/* Right Controls */}
        <div className="player-toolbar-group">
          <button
            type="button"
            className="btn-ghost"
            onClick={() => fileInputRef.current?.click()}
            aria-label={t.player.sources.chooseAudioFiles}
          >
            <Upload size={14} aria-hidden="true" />
            <span>
              {lang === 'de' ? 'Lokale Dateien' : 'Local audio'}
            </span>
          </button>

          <button
            type="button"
            className={`btn-ghost${queueOpen ? ' is-active' : ''}`}
            onClick={() => setQueueOpen((prev) => !prev)}
            aria-expanded={queueOpen}
            aria-label={t.player.appearance.queueToggle}
          >
            <ListMusic size={14} aria-hidden="true" />
            <span>{t.player.appearance.queueToggle}</span>
            <span className="sidebar-count tabular-nums">
              {snapshot.queue.length}
            </span>
          </button>

          <button
            type="button"
            className={`btn-ghost${eqOpen ? ' is-active' : ''}`}
            onClick={() => setEqOpen((prev) => !prev)}
            aria-expanded={eqOpen}
            aria-label={t.player.appearance.eqToggle}
          >
            <Sliders size={14} aria-hidden="true" />
            <span>{t.player.appearance.eqToggle}</span>
          </button>
        </div>
      </div>

      {/* Dismissible Local File Import Feedback */}
      {dropNotice ? (
        <div
          role="status"
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            gap: 10,
            padding: '8px 16px',
            backgroundColor: 'var(--status-ok-bg)',
            borderBottom: '1px solid var(--status-ok-border)',
            color: 'var(--ink)',
            fontSize: 12.5,
          }}
        >
          <span>{dropNotice}</span>
          <button
            type="button"
            className="icon-btn"
            onClick={() => setDropNotice(null)}
            aria-label={lang === 'de' ? 'Hinweis schliessen' : 'Dismiss notice'}
            style={{ minWidth: 44, minHeight: 44 }}
          >
            <X size={13} aria-hidden="true" />
          </button>
        </div>
      ) : null}

      {/* Main Stage */}
      <div className="player-stage">
        {/* Provider Rail */}
        <aside
          className="player-sidebar"
          aria-label={t.player.sources.heading}
          data-testid="provider-sidebar"
        >
          {PROVIDER_GROUPS.map((group) => {
            const providersInGroup = PROVIDERS.filter(
              (provider) => provider.category === group.category,
            );
            return (
              <div key={group.category} className="sidebar-section">
                <h2 className="sidebar-section-title">
                  {group.label[lang]}
                </h2>
                {providersInGroup.map((provider) => {
                  const isSelected = provider.id === activeProviderId;
                  const status = getProviderRailStatus(provider, lang);
                  return (
                    <button
                      key={provider.id}
                      type="button"
                      className={`sidebar-nav-btn${
                        isSelected ? ' is-active' : ''
                      }`}
                      onClick={() => handleSelectProvider(provider.id)}
                      aria-current={isSelected ? 'true' : undefined}
                      title={`${provider.name}: ${status.label}`}
                      data-testid={`provider-btn-${provider.id}`}
                    >
                      <span className="sidebar-nav-label">
                        {renderProviderIcon(provider)}
                        <span
                          style={{
                            overflow: 'hidden',
                            textOverflow: 'ellipsis',
                          }}
                        >
                          {provider.name}
                        </span>
                      </span>
                      <span
                        aria-hidden="true"
                        style={{
                          width: 6,
                          height: 6,
                          borderRadius: '50%',
                          backgroundColor: status.dotColor,
                          flexShrink: 0,
                        }}
                      />
                      <span className="sr-only"> ({status.label})</span>
                    </button>
                  );
                })}
              </div>
            );
          })}
        </aside>

        {/* Center Stage */}
        <div
          id="player-stage-panel"
          role="tabpanel"
          aria-labelledby={`layout-tab-${activeLayout}`}
          style={{
            flex: 1,
            minWidth: 0,
            display: 'flex',
            flexDirection: 'column',
          }}
        >
          {activeLayout === 'library'
            ? renderLibraryView()
            : activeLayout === 'discovery'
              ? renderDiscoveryView()
              : renderClassicView()}
        </div>

        {/* Queue Drawer */}
        {queueOpen ? (
          <aside
            className="player-side-panel player-queue"
            aria-label={t.player.queue.title}
            data-testid="queue-drawer"
          >
            <div className="side-panel-header">
              <div>
                <h3 className="side-panel-title">
                  {t.player.queue.title}{' '}
                  <span
                    className="tabular-nums"
                    style={{
                      fontWeight: 500,
                      fontSize: 12,
                      color: 'var(--ink-2)',
                    }}
                  >
                    ({snapshot.queue.length})
                  </span>
                </h3>
              </div>

              <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                {snapshot.queue.length > 0 ? (
                  <button
                    type="button"
                    className="btn-ghost"
                    onClick={() => audioEngine.clearQueue()}
                    aria-label={t.player.queue.clear}
                  >
                    <Trash2 size={13} aria-hidden="true" />
                    <span>{lang === 'de' ? 'Leeren' : 'Clear'}</span>
                  </button>
                ) : (
                  <button
                    type="button"
                    className="btn-ghost"
                    onClick={() => audioEngine.resetToBuiltinTracks()}
                    aria-label={
                      lang === 'de'
                        ? 'MIT-Testtitel wiederherstellen'
                        : 'Restore built-in MIT tracks'
                    }
                  >
                    <RotateCcw size={13} aria-hidden="true" />
                    <span>{lang === 'de' ? 'Standard' : 'Restore'}</span>
                  </button>
                )}

                <button
                  type="button"
                  className="icon-btn"
                  onClick={() => setQueueOpen(false)}
                  aria-label={
                    lang === 'de'
                      ? 'Warteschlange schliessen'
                      : 'Close queue'
                  }
                >
                  <X size={15} aria-hidden="true" />
                </button>
              </div>
            </div>

            {snapshot.queue.length === 0 ? (
              <p
                style={{
                  margin: 0,
                  fontSize: 12.5,
                  color: 'var(--ink-2)',
                  lineHeight: 1.5,
                }}
              >
                {t.player.queue.empty}
              </p>
            ) : (
              <ul className="queue-list">
                {snapshot.queue.map((track, idx) => {
                  const isCurrent = idx === snapshot.currentIndex;
                  return (
                    <li
                      key={`${track.id}-${idx}`}
                      className={`queue-item${isCurrent ? ' is-current' : ''}`}
                    >
                      <button
                        type="button"
                        onClick={() => {
                          if (isLocalPlayable) {
                            audioEngine.play(idx);
                          }
                        }}
                        disabled={!isLocalPlayable}
                        style={{
                          flex: 1,
                          minWidth: 0,
                          border: 0,
                          background: 'transparent',
                          padding: 0,
                          textAlign: 'left',
                          cursor: isLocalPlayable ? 'pointer' : 'not-allowed',
                        }}
                        aria-label={`${t.player.transport.play}: ${track.title}`}
                      >
                        <div className="queue-item-info">
                          <div className="queue-item-title">{track.title}</div>
                          <div className="queue-item-meta tabular-nums">
                            {track.artist} · {formatDuration(track.durationSec)}
                          </div>
                        </div>
                      </button>

                      <div className="queue-item-actions">
                        <button
                          type="button"
                          className="icon-btn"
                          style={{ minWidth: 44, minHeight: 44 }}
                          disabled={idx === 0}
                          onClick={() => audioEngine.reorderQueue(idx, idx - 1)}
                          aria-label={`${t.player.queue.moveUp}: ${track.title}`}
                          title={t.player.queue.moveUp}
                        >
                          <ChevronUp size={14} aria-hidden="true" />
                        </button>
                        <button
                          type="button"
                          className="icon-btn"
                          style={{ minWidth: 44, minHeight: 44 }}
                          disabled={idx === snapshot.queue.length - 1}
                          onClick={() => audioEngine.reorderQueue(idx, idx + 1)}
                          aria-label={`${t.player.queue.moveDown}: ${track.title}`}
                          title={t.player.queue.moveDown}
                        >
                          <ChevronDown size={14} aria-hidden="true" />
                        </button>
                        <button
                          type="button"
                          className="icon-btn"
                          style={{ minWidth: 44, minHeight: 44 }}
                          onClick={() => audioEngine.removeFromQueue(idx)}
                          aria-label={`${t.player.queue.remove}: ${track.title}`}
                          title={t.player.queue.remove}
                        >
                          <X size={13} aria-hidden="true" />
                        </button>
                      </div>
                    </li>
                  );
                })}
              </ul>
            )}

            <div
              style={{
                marginTop: 'auto',
                paddingTop: 10,
                borderTop: '1px solid var(--border)',
                fontSize: 11.5,
                color: 'var(--ink-2)',
                lineHeight: 1.45,
              }}
            >
              <strong
                style={{
                  color: 'var(--ink)',
                  fontWeight: 600,
                  display: 'block',
                  marginBottom: 2,
                }}
              >
                {t.player.queue.singleProviderPolicyTitle}
              </strong>
              {t.player.queue.singleProviderPolicyBody}
            </div>
          </aside>
        ) : null}
      </div>

      {/* Collapsible 10-Band Equalizer Panel */}
      <EqDrawer
        engine={audioEngine}
        snapshot={snapshot}
        activeProvider={activeProvider}
        isOpen={eqOpen}
        onClose={() => setEqOpen(false)}
        onInspectAdr={onInspectAdr}
      />

      {/* Transport Bar */}
      <div
        role="region"
        className="transport-bar player-transport"
        aria-label={t.player.transport.nowPlaying}
        data-testid="player-transport"
      >
        {/* Active Cover Thumbnail + Title / Artist */}
        <div className="transport-now-playing">
          <div
            className="transport-art"
            style={{ overflow: 'hidden', padding: 0 }}
          >
            {activeTrackPhoto && (isLocalPlayable || isLocalPlayingWhileViewingOther) ? (
              <img
                src={activeTrackPhoto.src}
                alt={activeTrackPhoto.alt}
                style={{
                  width: '100%',
                  height: '100%',
                  objectFit: 'cover',
                  display: 'block',
                }}
              />
            ) : (
              <Music size={18} aria-hidden="true" />
            )}
          </div>

          <div className="transport-track-meta">
            <span className="transport-track-title">
              {isLocalPlayable || isLocalPlayingWhileViewingOther
                ? activeTrack?.title ?? t.player.transport.noTrackSelected
                : activeProvider.name}
            </span>
            <span className="transport-track-artist">
              {isLocalPlayable
                ? activeTrack
                  ? `${activeTrack.artist} · ${activeTrack.codec}`
                  : t.player.transport.stateIdle
                : isLocalPlayingWhileViewingOther && activeTrack
                  ? lang === 'de'
                    ? `Lokal aktiv: ${activeTrack.artist} · Ansicht: ${activeProvider.name}`
                    : `Playing local: ${activeTrack.artist} · Viewing: ${activeProvider.name}`
                  : getGateStatusHeadline(activeProvider, lang)}
            </span>
          </div>
        </div>

        {/* Center Transport Controls + Seek Slider */}
        <div className="transport-center">
          <div className="transport-buttons">
            <button
              type="button"
              className={`icon-btn${snapshot.shuffle ? ' is-active' : ''}`}
              style={TRANSPORT_BTN_STYLE}
              disabled={transportNavDisabled}
              onClick={() => audioEngine.toggleShuffle()}
              aria-pressed={snapshot.shuffle}
              aria-label={
                snapshot.shuffle
                  ? t.player.transport.shuffleOn
                  : t.player.transport.shuffleOff
              }
              title={t.player.transport.shuffle}
            >
              <Shuffle size={17} aria-hidden="true" />
            </button>

            <button
              type="button"
              className="icon-btn"
              style={TRANSPORT_BTN_STYLE}
              disabled={transportNavDisabled}
              onClick={() => audioEngine.previous()}
              aria-label={t.player.transport.previous}
              title={t.player.transport.previous}
            >
              <SkipBack size={18} aria-hidden="true" />
            </button>

            <button
              type="button"
              className="transport-play-btn"
              style={PLAY_BTN_STYLE}
              disabled={transportPlayDisabled}
              onClick={handleToggleTransportPlayPause}
              aria-label={
                isEnginePlaying
                  ? t.player.transport.pause
                  : t.player.transport.play
              }
              title={
                transportPlayDisabled
                  ? getGateStatusHeadline(activeProvider, lang)
                  : isEnginePlaying
                    ? t.player.transport.pause
                    : t.player.transport.play
              }
              data-testid="transport-play-pause"
            >
              {isEnginePlaying ? (
                <Pause size={19} aria-hidden="true" />
              ) : (
                <Play size={19} aria-hidden="true" />
              )}
            </button>

            <button
              type="button"
              className="icon-btn"
              style={TRANSPORT_BTN_STYLE}
              disabled={transportNavDisabled}
              onClick={() => audioEngine.next(true)}
              aria-label={t.player.transport.next}
              title={t.player.transport.next}
            >
              <SkipForward size={18} aria-hidden="true" />
            </button>

            <button
              type="button"
              className={`icon-btn${
                snapshot.repeatMode !== 'off' ? ' is-active' : ''
              }`}
              style={TRANSPORT_BTN_STYLE}
              disabled={transportNavDisabled}
              onClick={() => audioEngine.cycleRepeatMode()}
              aria-pressed={snapshot.repeatMode !== 'off'}
              aria-label={repeatAriaLabel}
              title={repeatAriaLabel}
            >
              {snapshot.repeatMode === 'one' ? (
                <Repeat1 size={17} aria-hidden="true" />
              ) : (
                <Repeat size={17} aria-hidden="true" />
              )}
            </button>
          </div>

          <div className="transport-seek-row">
            <span className="transport-time tabular-nums">
              {formatDuration(
                isLocalPlayable || isLocalPlayingWhileViewingOther
                  ? snapshot.positionSec
                  : 0,
              )}
            </span>
            <input
              type="range"
              className="range-slider"
              min={0}
              max={
                isLocalPlayable || isLocalPlayingWhileViewingOther
                  ? Math.max(0, snapshot.durationSec)
                  : 0
              }
              step={0.1}
              value={
                isLocalPlayable || isLocalPlayingWhileViewingOther
                  ? Math.min(snapshot.positionSec, snapshot.durationSec)
                  : 0
              }
              disabled={transportSeekDisabled}
              onChange={(event) => {
                const nextPos = Number.parseFloat(event.target.value);
                if (Number.isFinite(nextPos)) {
                  audioEngine.seek(nextPos);
                }
              }}
              aria-label={t.player.transport.seek}
              aria-valuetext={
                isLocalPlayable || isLocalPlayingWhileViewingOther
                  ? `${formatDuration(snapshot.positionSec)} / ${formatDuration(snapshot.durationSec)}`
                  : `${formatDuration(0)} / ${formatDuration(0)}`
              }
              data-testid="transport-seek-slider"
            />
            <span className="transport-time is-end tabular-nums">
              {formatDuration(
                isLocalPlayable || isLocalPlayingWhileViewingOther
                  ? snapshot.durationSec
                  : 0,
              )}
            </span>
          </div>
        </div>

        {/* Volume & Backend Status */}
        <div
          className="transport-right"
          style={{ flexWrap: 'wrap', gap: 10 }}
        >
          <div
            style={{
              display: 'inline-flex',
              alignItems: 'center',
              gap: 6,
            }}
          >
            <button
              type="button"
              className={`icon-btn${snapshot.muted ? ' is-active' : ''}`}
              style={TRANSPORT_BTN_STYLE}
              onClick={() => audioEngine.toggleMute()}
              aria-label={
                snapshot.muted
                  ? t.player.transport.unmute
                  : t.player.transport.mute
              }
              title={
                snapshot.muted
                  ? t.player.transport.unmute
                  : t.player.transport.mute
              }
            >
              {snapshot.muted || snapshot.volume === 0 ? (
                <VolumeX size={17} aria-hidden="true" />
              ) : (
                <Volume2 size={17} aria-hidden="true" />
              )}
            </button>

            <div className="volume-slider-wrap">
              <input
                type="range"
                className="range-slider"
                min={0}
                max={1}
                step={0.01}
                value={snapshot.muted ? 0 : snapshot.volume}
                onChange={(event) => {
                  const nextVol = Number.parseFloat(event.target.value);
                  if (Number.isFinite(nextVol)) {
                    audioEngine.setVolume(nextVol);
                  }
                }}
                aria-label={t.player.transport.volume}
                aria-valuetext={`${Math.round(
                  (snapshot.muted ? 0 : snapshot.volume) * 100,
                )}%`}
                data-testid="transport-volume-slider"
              />
            </div>
          </div>

          <span
            className={transportBackendBadge.className}
            data-testid="transport-backend-badge"
          >
            {transportBackendBadge.text}
          </span>
        </div>
      </div>
    </div>
  );
}

export default PlayerWorkspace;
