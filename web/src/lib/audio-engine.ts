/**
 * 100% browser-local Web Audio API engine for the ZeroLog Native Music Player
 * public-good website (MIT licensed).
 *
 * Guarantees:
 * - Zero network requests, zero uploads, zero external audio files.
 * - Supports user-dropped local audio files (.flac, .mp3, .wav, .ogg, .m4a, .opus)
 *   decoded in browser RAM with clean URL.revokeObjectURL cleanup.
 * - Includes 6 built-in MIT-licensed procedural ambient/electronic tracks
 *   synthesized in real time via Web Audio oscillators and envelopes.
 * - Real audible 10-band peaking EQ (31 Hz to 16 kHz) via BiquadFilterNode.
 * - Graceful deterministic timer fallback in jsdom / headless unit tests where
 *   AudioContext is unavailable.
 */

export const EQ_FREQUENCIES_HZ = [
  31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000,
] as const;

export const EQ_MIN_DB = -12;
export const EQ_MAX_DB = 12;

export const SUPPORTED_AUDIO_EXTENSIONS = [
  '.flac',
  '.mp3',
  '.wav',
  '.ogg',
  '.m4a',
  '.opus',
] as const;

export type EqPresetId =
  | 'flat'
  | 'bass-boost'
  | 'vocal'
  | 'warm'
  | 'electronic'
  | 'acoustic';

export interface EqPreset {
  readonly id: EqPresetId;
  readonly label: {
    readonly en: string;
    readonly de: string;
  };
  readonly gainsDb: readonly [
    number,
    number,
    number,
    number,
    number,
    number,
    number,
    number,
    number,
    number,
  ];
}

export const EQ_PRESETS: readonly EqPreset[] = [
  {
    id: 'flat',
    label: { en: 'Flat', de: 'Neutral' },
    gainsDb: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
  },
  {
    id: 'bass-boost',
    label: { en: 'Bass Boost', de: 'Bass-Anhebung' },
    gainsDb: [6, 5, 4, 2, 0, 0, 0, 1, 2, 2],
  },
  {
    id: 'vocal',
    label: { en: 'Vocal Clarity', de: 'Stimmenklarheit' },
    gainsDb: [-2, -1, 0, 2, 4, 4, 3, 1, 0, -1],
  },
  {
    id: 'warm',
    label: { en: 'Warm Studio', de: 'Warmes Studio' },
    gainsDb: [3, 2, 2, 1, 0, -1, -1, -2, -2, -3],
  },
  {
    id: 'electronic',
    label: { en: 'Electronic', de: 'Elektronisch' },
    gainsDb: [5, 4, 2, 0, -1, 1, 2, 3, 4, 4],
  },
  {
    id: 'acoustic',
    label: { en: 'Acoustic', de: 'Akustisch' },
    gainsDb: [2, 1, 1, 1, 2, 2, 2, 3, 2, 1],
  },
];

export type PlaybackState =
  | 'idle'
  | 'loading'
  | 'playing'
  | 'paused'
  | 'ended'
  | 'error';

export type RepeatMode = 'off' | 'all' | 'one';

export type AudioEngineMode = 'webaudio' | 'fallback';

export type AudioTrackSource = 'synth' | 'local-file';

export interface AudioTrack {
  readonly id: string;
  readonly title: string;
  readonly artist: string;
  readonly album: string;
  readonly durationSec: number;
  readonly source: AudioTrackSource;
  readonly codec: string;
  readonly sampleRateHz?: number;
  readonly fileSizeBytes?: number;
  readonly synthId?: string;
  readonly objectUrl?: string;
}

export interface AudioEngineSnapshot {
  readonly mode: AudioEngineMode;
  readonly state: PlaybackState;
  readonly queue: readonly AudioTrack[];
  readonly currentIndex: number;
  readonly currentTrack: AudioTrack | null;
  readonly positionSec: number;
  readonly durationSec: number;
  readonly volume: number;
  readonly muted: boolean;
  readonly shuffle: boolean;
  readonly repeatMode: RepeatMode;
  readonly eqEnabled: boolean;
  readonly eqGainsDb: readonly number[];
  readonly activeEqPreset: EqPresetId | 'custom';
  readonly errorMessage: string | null;
  readonly localFilesCount: number;
}

export type AudioEngineListener = (snapshot: AudioEngineSnapshot) => void;

interface SynthComposition {
  readonly id: string;
  readonly bpm: number;
  readonly padWave: OscillatorType;
  readonly leadWave: OscillatorType;
  readonly bassWave: OscillatorType;
  readonly chordsMidi: readonly (readonly number[])[];
  readonly bassMidi: readonly number[];
  readonly arpOffsets: readonly number[];
  readonly brightnessHz: number;
  readonly shimmerGain: number;
}

const SYNTH_COMPOSITIONS: Readonly<Record<string, SynthComposition>> = {
  'synth-01': {
    id: 'synth-01',
    bpm: 76,
    padWave: 'sine',
    leadWave: 'triangle',
    bassWave: 'sine',
    chordsMidi: [
      [60, 64, 67, 71], // Cmaj7
      [57, 60, 64, 71], // Am9
      [53, 57, 60, 64], // Fmaj7
      [55, 59, 62, 64], // G6
    ],
    bassMidi: [36, 33, 29, 31],
    arpOffsets: [0, 1, 2, 3, 2, 1, 3, 2],
    brightnessHz: 3200,
    shimmerGain: 0.018,
  },
  'synth-02': {
    id: 'synth-02',
    bpm: 84,
    padWave: 'triangle',
    leadWave: 'sine',
    bassWave: 'sine',
    chordsMidi: [
      [62, 65, 69, 72], // Dm7
      [58, 62, 65, 69], // Bbmaj7
      [55, 58, 62, 65], // Gm7
      [57, 62, 64, 67], // A7sus4
    ],
    bassMidi: [38, 34, 31, 33],
    arpOffsets: [0, 2, 1, 3, 2, 0, 3, 1],
    brightnessHz: 3800,
    shimmerGain: 0.022,
  },
  'synth-03': {
    id: 'synth-03',
    bpm: 96,
    padWave: 'sawtooth',
    leadWave: 'triangle',
    bassWave: 'triangle',
    chordsMidi: [
      [53, 57, 60, 64], // Fmaj7
      [55, 59, 62, 67], // G6
      [52, 55, 59, 62], // Em7
      [57, 60, 64, 67], // Am7
    ],
    bassMidi: [29, 31, 28, 33],
    arpOffsets: [0, 1, 2, 1, 3, 2, 1, 0],
    brightnessHz: 4600,
    shimmerGain: 0.026,
  },
  'synth-04': {
    id: 'synth-04',
    bpm: 68,
    padWave: 'sine',
    leadWave: 'sine',
    bassWave: 'sine',
    chordsMidi: [
      [55, 59, 62, 66], // Gmaj7
      [52, 55, 59, 66], // Em9
      [60, 64, 67, 71], // Cmaj7
      [62, 66, 69, 71], // D6
    ],
    bassMidi: [31, 28, 36, 38],
    arpOffsets: [0, 3, 2, 1, 0, 2, 3, 1],
    brightnessHz: 3000,
    shimmerGain: 0.016,
  },
  'synth-05': {
    id: 'synth-05',
    bpm: 104,
    padWave: 'triangle',
    leadWave: 'sawtooth',
    bassWave: 'triangle',
    chordsMidi: [
      [52, 55, 59, 66], // Em9
      [48, 52, 55, 59], // Cmaj7
      [50, 54, 57, 64], // Dadd9
      [59, 62, 66, 69], // Bm7
    ],
    bassMidi: [28, 36, 38, 35],
    arpOffsets: [0, 1, 3, 2, 1, 3, 2, 0],
    brightnessHz: 5400,
    shimmerGain: 0.03,
  },
  'synth-06': {
    id: 'synth-06',
    bpm: 64,
    padWave: 'sine',
    leadWave: 'triangle',
    bassWave: 'triangle',
    chordsMidi: [
      [57, 60, 64, 71], // Am9
      [53, 57, 60, 64], // Fmaj7
      [50, 53, 57, 64], // Dm9
      [52, 57, 59, 62], // E7sus4
    ],
    bassMidi: [33, 29, 38, 28],
    arpOffsets: [0, 2, 3, 1, 2, 0, 1, 3],
    brightnessHz: 3600,
    shimmerGain: 0.02,
  },
};

export const BUILTIN_SYNTH_TRACKS: readonly AudioTrack[] = [
  {
    id: 'synth-01',
    title: 'Alpine Drift',
    artist: 'ZeroLog Synth Lab',
    album: 'Procedural Suite Vol. 1',
    durationSec: 120,
    source: 'synth',
    codec: 'WebAudio PCM',
    sampleRateHz: 48000,
    synthId: 'synth-01',
  },
  {
    id: 'synth-02',
    title: 'Lucerne Rain',
    artist: 'ZeroLog Synth Lab',
    album: 'Procedural Suite Vol. 1',
    durationSec: 135,
    source: 'synth',
    codec: 'WebAudio PCM',
    sampleRateHz: 48000,
    synthId: 'synth-02',
  },
  {
    id: 'synth-03',
    title: 'Low-Power Pulse',
    artist: 'ZeroLog Synth Lab',
    album: 'Procedural Suite Vol. 1',
    durationSec: 112,
    source: 'synth',
    codec: 'WebAudio PCM',
    sampleRateHz: 48000,
    synthId: 'synth-03',
  },
  {
    id: 'synth-04',
    title: 'Aare Horizon',
    artist: 'ZeroLog Synth Lab',
    album: 'Procedural Suite Vol. 1',
    durationSec: 144,
    source: 'synth',
    codec: 'WebAudio PCM',
    sampleRateHz: 48000,
    synthId: 'synth-04',
  },
  {
    id: 'synth-05',
    title: 'Glass Vector',
    artist: 'ZeroLog Synth Lab',
    album: 'Procedural Suite Vol. 1',
    durationSec: 108,
    source: 'synth',
    codec: 'WebAudio PCM',
    sampleRateHz: 48000,
    synthId: 'synth-05',
  },
  {
    id: 'synth-06',
    title: 'Nocturne in 440',
    artist: 'ZeroLog Synth Lab',
    album: 'Procedural Suite Vol. 1',
    durationSec: 128,
    source: 'synth',
    codec: 'WebAudio PCM',
    sampleRateHz: 48000,
    synthId: 'synth-06',
  },
];

type AudioContextConstructor = new () => AudioContext;

function getAudioContextConstructor(): AudioContextConstructor | null {
  const scope = globalThis as unknown as {
    AudioContext?: AudioContextConstructor;
    webkitAudioContext?: AudioContextConstructor;
  };
  return scope.AudioContext ?? scope.webkitAudioContext ?? null;
}

function clamp(value: number, min: number, max: number): number {
  if (!Number.isFinite(value)) {
    return min;
  }
  return Math.min(max, Math.max(min, value));
}

function midiToHz(midi: number): number {
  return 440 * Math.pow(2, (midi - 69) / 12);
}

export function formatDuration(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) {
    return '0:00';
  }
  const rounded = Math.floor(seconds);
  const mins = Math.floor(rounded / 60);
  const secs = rounded % 60;
  return `${mins}:${secs.toString().padStart(2, '0')}`;
}

export function isSupportedLocalAudioFile(file: Pick<File, 'name' | 'type'>): boolean {
  const lowerName = file.name.toLowerCase();
  if (SUPPORTED_AUDIO_EXTENSIONS.some((ext) => lowerName.endsWith(ext))) {
    return true;
  }
  return typeof file.type === 'string' && file.type.toLowerCase().startsWith('audio/');
}

function parseFilenameMetadata(fileName: string): {
  title: string;
  artist: string;
  codec: string;
} {
  const lastDot = fileName.lastIndexOf('.');
  const ext = lastDot > 0 ? fileName.slice(lastDot + 1).toUpperCase() : 'AUDIO';
  const baseName = (lastDot > 0 ? fileName.slice(0, lastDot) : fileName)
    .replace(/_/g, ' ')
    .trim();

  // Strip leading track numbers such as "01 - " or "01. "
  const withoutTrackNum = baseName.replace(/^\d{1,3}[\s.-]+/, '').trim();
  const dashSplit = withoutTrackNum.split(/\s+-\s+/);
  if (dashSplit.length >= 2) {
    return {
      artist: dashSplit[0].trim() || 'Local File',
      title: dashSplit.slice(1).join(' - ').trim() || baseName || 'Untitled',
      codec: ext,
    };
  }

  return {
    artist: 'Local File',
    title: withoutTrackNum || baseName || 'Untitled',
    codec: ext,
  };
}

function detectEqPreset(gainsDb: readonly number[]): EqPresetId | 'custom' {
  for (const preset of EQ_PRESETS) {
    let matches = true;
    for (let i = 0; i < EQ_FREQUENCIES_HZ.length; i += 1) {
      if (Math.abs((gainsDb[i] ?? 0) - preset.gainsDb[i]) > 0.05) {
        matches = false;
        break;
      }
    }
    if (matches) {
      return preset.id;
    }
  }
  return 'custom';
}

export interface BrowserAudioEngineOptions {
  readonly initialTracks?: readonly AudioTrack[];
  readonly initialVolume?: number;
  readonly forceFallback?: boolean;
}

export class BrowserAudioEngine {
  private readonly forceFallback: boolean;
  private mode: AudioEngineMode;
  private state: PlaybackState = 'idle';
  private queue: AudioTrack[] = [];
  private currentIndex = -1;
  private positionSec = 0;
  private durationSec = 0;
  private volume = 0.8;
  private muted = false;
  private shuffle = false;
  private shuffleOrder: number[] = [];
  private repeatMode: RepeatMode = 'off';
  private eqEnabled = true;
  private eqGainsDb: number[] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
  private errorMessage: string | null = null;
  private disposed = false;

  // Web Audio graph nodes (lazy initialized in browser environments)
  private audioCtx: AudioContext | null = null;
  private inputBusGain: GainNode | null = null;
  private synthVoiceBus: GainNode | null = null;
  private eqFilters: BiquadFilterNode[] = [];
  private masterGain: GainNode | null = null;
  private analyser: AnalyserNode | null = null;
  private activeBufferSource: AudioBufferSourceNode | null = null;
  private activeSynthNodes: Set<AudioScheduledSourceNode> = new Set();
  private noiseBuffer: AudioBuffer | null = null;

  // Decoded local file buffers and object URLs for clean RAM/URL lifecycle
  private readonly decodedBuffers = new Map<string, AudioBuffer>();
  private readonly objectUrls = new Set<string>();
  private localTrackCounter = 0;

  // Playback timing & synth scheduler state
  private tickTimerId: ReturnType<typeof setInterval> | null = null;
  private playStartedCtxTime = 0;
  private playStartedOffsetSec = 0;
  private lastFallbackTickMs = 0;
  private lastScheduledStep = -1;

  // Subscription & immutable snapshot cache (React useSyncExternalStore compatible)
  private readonly listeners = new Set<AudioEngineListener>();
  private cachedSnapshot: AudioEngineSnapshot | null = null;

  constructor(options: BrowserAudioEngineOptions = {}) {
    this.forceFallback = options.forceFallback ?? false;
    this.mode =
      !this.forceFallback && getAudioContextConstructor() !== null
        ? 'webaudio'
        : 'fallback';
    this.volume = clamp(options.initialVolume ?? 0.8, 0, 1);

    const initialTracks = options.initialTracks ?? BUILTIN_SYNTH_TRACKS;
    this.queue = initialTracks.map((track) => ({ ...track }));
    if (this.queue.length > 0) {
      this.currentIndex = 0;
      this.durationSec = this.queue[0].durationSec;
    }
    this.rebuildShuffleOrder();
  }

  public getSnapshot(): AudioEngineSnapshot {
    if (this.cachedSnapshot === null) {
      const currentTrack =
        this.currentIndex >= 0 && this.currentIndex < this.queue.length
          ? this.queue[this.currentIndex]
          : null;
      const localFilesCount = this.queue.reduce(
        (count, track) => (track.source === 'local-file' ? count + 1 : count),
        0,
      );

      this.cachedSnapshot = {
        mode: this.mode,
        state: this.state,
        queue: [...this.queue],
        currentIndex: this.currentIndex,
        currentTrack,
        positionSec: this.positionSec,
        durationSec: this.durationSec,
        volume: this.volume,
        muted: this.muted,
        shuffle: this.shuffle,
        repeatMode: this.repeatMode,
        eqEnabled: this.eqEnabled,
        eqGainsDb: [...this.eqGainsDb],
        activeEqPreset: detectEqPreset(this.eqGainsDb),
        errorMessage: this.errorMessage,
        localFilesCount,
      };
    }
    return this.cachedSnapshot;
  }

  public subscribe(listener: AudioEngineListener): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }

  private emit(): void {
    this.cachedSnapshot = null;
    const snapshot = this.getSnapshot();
    for (const listener of this.listeners) {
      listener(snapshot);
    }
  }

  private ensureAudioGraph(): AudioContext | null {
    if (this.disposed || this.mode !== 'webaudio') {
      return null;
    }
    if (this.audioCtx !== null) {
      return this.audioCtx;
    }

    const Ctor = getAudioContextConstructor();
    if (Ctor === null) {
      this.mode = 'fallback';
      return null;
    }

    try {
      const ctx = new Ctor();
      const inputBus = ctx.createGain();
      inputBus.gain.value = 1.0;

      const synthBus = ctx.createGain();
      synthBus.gain.value = 1.0;
      synthBus.connect(inputBus);

      const filters: BiquadFilterNode[] = EQ_FREQUENCIES_HZ.map((freq, idx) => {
        const filter = ctx.createBiquadFilter();
        filter.type = 'peaking';
        filter.frequency.value = freq;
        filter.Q.value = Math.SQRT2;
        filter.gain.value = this.eqEnabled ? (this.eqGainsDb[idx] ?? 0) : 0;
        return filter;
      });

      const master = ctx.createGain();
      master.gain.value = this.muted ? 0 : this.volume;

      const analyser = ctx.createAnalyser();
      analyser.fftSize = 256;
      analyser.smoothingTimeConstant = 0.8;

      // Wire chain: inputBus -> 10x EQ filters -> master -> analyser -> destination
      let prevNode: AudioNode = inputBus;
      for (const filter of filters) {
        prevNode.connect(filter);
        prevNode = filter;
      }
      prevNode.connect(master);
      master.connect(analyser);
      analyser.connect(ctx.destination);

      this.audioCtx = ctx;
      this.inputBusGain = inputBus;
      this.synthVoiceBus = synthBus;
      this.eqFilters = filters;
      this.masterGain = master;
      this.analyser = analyser;
      this.noiseBuffer = this.createSoftNoiseBuffer(ctx);

      return ctx;
    } catch {
      this.mode = 'fallback';
      return null;
    }
  }

  private createSoftNoiseBuffer(ctx: AudioContext): AudioBuffer {
    const length = Math.max(1, Math.floor(ctx.sampleRate * 0.12));
    const buffer = ctx.createBuffer(1, length, ctx.sampleRate);
    const data = buffer.getChannelData(0);
    // Deterministic PRNG for soft high-frequency air texture (zero external audio)
    let seed = 0x51a7c3d1;
    for (let i = 0; i < length; i += 1) {
      seed = (seed * 1664525 + 1013904223) >>> 0;
      const white = (seed / 0xffffffff) * 2 - 1;
      const env = Math.exp((-i / length) * 6);
      data[i] = white * env;
    }
    return buffer;
  }

  public async loadLocalFiles(
    files: FileList | readonly File[],
  ): Promise<AudioTrack[]> {
    if (this.disposed) {
      return [];
    }

    const fileArray = Array.from(files);
    const added: AudioTrack[] = [];

    for (const file of fileArray) {
      if (!isSupportedLocalAudioFile(file)) {
        continue;
      }

      this.localTrackCounter += 1;
      const trackId = `local-file-${this.localTrackCounter}`;
      const meta = parseFilenameMetadata(file.name);

      let objectUrl: string | undefined;
      if (
        typeof URL !== 'undefined' &&
        typeof URL.createObjectURL === 'function'
      ) {
        try {
          objectUrl = URL.createObjectURL(file);
          this.objectUrls.add(objectUrl);
        } catch {
          objectUrl = undefined;
        }
      }

      let durationSec = 180;
      let sampleRateHz: number | undefined;

      const ctx = this.ensureAudioGraph();
      if (ctx !== null && typeof file.arrayBuffer === 'function') {
        try {
          const raw = await file.arrayBuffer();
          if (raw.byteLength > 0 && typeof ctx.decodeAudioData === 'function') {
            const decoded = await ctx.decodeAudioData(raw.slice(0));
            this.decodedBuffers.set(trackId, decoded);
            durationSec = Math.max(0.1, decoded.duration);
            sampleRateHz = decoded.sampleRate;
          }
        } catch {
          // Graceful fallback if codec unsupported or synthetic unit-test File
          durationSec = Math.max(30, Math.min(600, Math.round(file.size / 16000) || 180));
        }
      }

      const track: AudioTrack = {
        id: trackId,
        title: meta.title,
        artist: meta.artist,
        album: 'Local Files (Browser RAM)',
        durationSec,
        source: 'local-file',
        codec: meta.codec,
        sampleRateHz,
        fileSizeBytes: file.size,
        objectUrl,
      };

      this.queue.push(track);
      added.push(track);
    }

    if (added.length > 0) {
      if (this.currentIndex === -1) {
        this.currentIndex = 0;
        this.durationSec = this.queue[0].durationSec;
        this.positionSec = 0;
      }
      this.rebuildShuffleOrder();
      this.errorMessage = null;
      this.emit();
    }

    return added;
  }

  public setQueue(
    tracks: readonly AudioTrack[],
    startIndex = 0,
    autoPlay = false,
  ): void {
    if (this.disposed) {
      return;
    }

    this.stopActiveAudioNodes();
    this.stopTimer();

    // Revoke any object URLs belonging to removed local tracks
    const nextIds = new Set(tracks.map((t) => t.id));
    for (const existing of this.queue) {
      if (!nextIds.has(existing.id)) {
        this.cleanupTrackResources(existing);
      }
    }

    this.queue = tracks.map((track) => ({ ...track }));
    if (this.queue.length === 0) {
      this.currentIndex = -1;
      this.durationSec = 0;
      this.positionSec = 0;
      this.state = 'idle';
      this.shuffleOrder = [];
      this.emit();
      return;
    }

    this.currentIndex = clamp(Math.floor(startIndex), 0, this.queue.length - 1);
    this.durationSec = this.queue[this.currentIndex].durationSec;
    this.positionSec = 0;
    this.errorMessage = null;
    this.rebuildShuffleOrder();

    if (autoPlay) {
      this.play(this.currentIndex);
    } else {
      this.state = 'idle';
      this.emit();
    }
  }

  public enqueue(track: AudioTrack): void {
    if (this.disposed) {
      return;
    }
    this.queue.push({ ...track });
    if (this.currentIndex === -1) {
      this.currentIndex = 0;
      this.durationSec = track.durationSec;
      this.positionSec = 0;
    }
    this.rebuildShuffleOrder();
    this.emit();
  }

  public playNext(track: AudioTrack): void {
    if (this.disposed) {
      return;
    }
    if (this.currentIndex === -1 || this.queue.length === 0) {
      this.enqueue(track);
      return;
    }
    const insertAt = this.currentIndex + 1;
    this.queue.splice(insertAt, 0, { ...track });
    this.rebuildShuffleOrder();
    this.emit();
  }

  public removeFromQueue(index: number): void {
    if (this.disposed || index < 0 || index >= this.queue.length) {
      return;
    }
    const [removed] = this.queue.splice(index, 1);
    if (removed !== undefined) {
      this.cleanupTrackResources(removed);
    }

    if (this.queue.length === 0) {
      this.stopActiveAudioNodes();
      this.stopTimer();
      this.currentIndex = -1;
      this.positionSec = 0;
      this.durationSec = 0;
      this.state = 'idle';
      this.shuffleOrder = [];
      this.emit();
      return;
    }

    if (index < this.currentIndex) {
      this.currentIndex -= 1;
    } else if (index === this.currentIndex) {
      const wasPlaying = this.state === 'playing';
      this.stopActiveAudioNodes();
      this.stopTimer();
      this.currentIndex = Math.min(this.currentIndex, this.queue.length - 1);
      this.positionSec = 0;
      this.durationSec = this.queue[this.currentIndex].durationSec;
      this.rebuildShuffleOrder();
      if (wasPlaying) {
        this.play(this.currentIndex);
        return;
      }
      this.state = 'idle';
    }

    this.rebuildShuffleOrder();
    this.emit();
  }

  public reorderQueue(fromIndex: number, toIndex: number): void {
    if (
      this.disposed ||
      fromIndex < 0 ||
      fromIndex >= this.queue.length ||
      toIndex < 0 ||
      toIndex >= this.queue.length ||
      fromIndex === toIndex
    ) {
      return;
    }

    const currentTrackId =
      this.currentIndex >= 0 ? this.queue[this.currentIndex]?.id : null;
    const [moved] = this.queue.splice(fromIndex, 1);
    if (moved !== undefined) {
      this.queue.splice(toIndex, 0, moved);
    }
    if (currentTrackId !== null) {
      this.currentIndex = this.queue.findIndex((t) => t.id === currentTrackId);
    }
    this.rebuildShuffleOrder();
    this.emit();
  }

  public clearQueue(): void {
    if (this.disposed) {
      return;
    }
    this.stopActiveAudioNodes();
    this.stopTimer();
    for (const track of this.queue) {
      this.cleanupTrackResources(track);
    }
    this.queue = [];
    this.currentIndex = -1;
    this.positionSec = 0;
    this.durationSec = 0;
    this.state = 'idle';
    this.shuffleOrder = [];
    this.errorMessage = null;
    this.emit();
  }

  public resetToBuiltinTracks(): void {
    this.setQueue(BUILTIN_SYNTH_TRACKS, 0, false);
  }

  public play(index?: number): void {
    if (this.disposed || this.queue.length === 0) {
      return;
    }

    const switchingTrack =
      index !== undefined &&
      index >= 0 &&
      index < this.queue.length &&
      index !== this.currentIndex;

    if (index !== undefined && index >= 0 && index < this.queue.length) {
      this.currentIndex = index;
    } else if (this.currentIndex < 0 || this.currentIndex >= this.queue.length) {
      this.currentIndex = 0;
    }

    const track = this.queue[this.currentIndex];
    this.durationSec = track.durationSec;

    if (switchingTrack || this.state === 'ended' || this.positionSec >= this.durationSec) {
      this.positionSec = 0;
    }

    this.stopActiveAudioNodes();
    this.stopTimer();
    this.errorMessage = null;
    this.state = 'playing';
    this.lastScheduledStep = -1;

    if (switchingTrack && this.shuffle) {
      this.rebuildShuffleOrder();
    }

    this.startTrackOutput(track, this.positionSec);
    this.startTimer();
    this.emit();
  }

  public playTrackById(trackId: string): boolean {
    const idx = this.queue.findIndex((track) => track.id === trackId);
    if (idx === -1) {
      return false;
    }
    this.play(idx);
    return true;
  }

  public pause(): void {
    if (this.disposed || this.state !== 'playing') {
      return;
    }
    this.syncCurrentPosition();
    this.stopActiveAudioNodes();
    this.stopTimer();
    this.state = 'paused';
    this.emit();
  }

  public togglePlayPause(): void {
    if (this.disposed) {
      return;
    }
    if (this.state === 'playing') {
      this.pause();
    } else {
      this.play();
    }
  }

  public stop(): void {
    if (this.disposed) {
      return;
    }
    this.stopActiveAudioNodes();
    this.stopTimer();
    this.positionSec = 0;
    this.state = 'idle';
    this.errorMessage = null;
    this.emit();
  }

  public seek(seconds: number): void {
    if (this.disposed || this.currentIndex < 0 || this.currentIndex >= this.queue.length) {
      return;
    }
    const track = this.queue[this.currentIndex];
    const target = clamp(seconds, 0, track.durationSec);
    this.positionSec = target;
    this.lastScheduledStep = -1;

    if (this.state === 'playing') {
      this.stopActiveAudioNodes();
      this.startTrackOutput(track, target);
    } else if (this.state === 'ended' && target < track.durationSec) {
      this.state = 'paused';
    }

    this.emit();
  }

  public next(userInitiated = true): void {
    if (this.disposed || this.queue.length === 0) {
      return;
    }

    if (!userInitiated && this.repeatMode === 'one') {
      this.positionSec = 0;
      this.play(this.currentIndex);
      return;
    }

    const nextIdx = this.resolveAdjacentIndex(1, userInitiated);
    if (nextIdx === null) {
      this.stopActiveAudioNodes();
      this.stopTimer();
      this.positionSec = this.durationSec;
      this.state = 'ended';
      this.emit();
      return;
    }

    const shouldPlay = this.state === 'playing' || !userInitiated;
    this.currentIndex = nextIdx;
    this.durationSec = this.queue[nextIdx].durationSec;
    this.positionSec = 0;
    this.lastScheduledStep = -1;

    if (shouldPlay) {
      this.play(nextIdx);
    } else {
      this.stopActiveAudioNodes();
      this.stopTimer();
      this.state = 'paused';
      this.emit();
    }
  }

  public previous(): void {
    if (this.disposed || this.queue.length === 0) {
      return;
    }

    this.syncCurrentPosition();
    if (this.positionSec > 3) {
      this.seek(0);
      return;
    }

    const prevIdx = this.resolveAdjacentIndex(-1, true);
    if (prevIdx === null) {
      this.seek(0);
      return;
    }

    const shouldPlay = this.state === 'playing';
    this.currentIndex = prevIdx;
    this.durationSec = this.queue[prevIdx].durationSec;
    this.positionSec = 0;
    this.lastScheduledStep = -1;

    if (shouldPlay) {
      this.play(prevIdx);
    } else {
      this.stopActiveAudioNodes();
      this.stopTimer();
      this.state = 'paused';
      this.emit();
    }
  }

  public setVolume(value: number): void {
    const nextVolume = clamp(value, 0, 1);
    this.volume = nextVolume;
    if (nextVolume > 0 && this.muted) {
      this.muted = false;
    }
    this.applyMasterGain();
    this.emit();
  }

  public setMuted(muted: boolean): void {
    this.muted = muted;
    this.applyMasterGain();
    this.emit();
  }

  public toggleMute(): void {
    this.setMuted(!this.muted);
  }

  public setShuffle(enabled: boolean): void {
    if (this.shuffle === enabled) {
      return;
    }
    this.shuffle = enabled;
    this.rebuildShuffleOrder();
    this.emit();
  }

  public toggleShuffle(): void {
    this.setShuffle(!this.shuffle);
  }

  public setRepeatMode(mode: RepeatMode): void {
    this.repeatMode = mode;
    this.emit();
  }

  public cycleRepeatMode(): void {
    switch (this.repeatMode) {
      case 'off':
        this.setRepeatMode('all');
        break;
      case 'all':
        this.setRepeatMode('one');
        break;
      case 'one':
        this.setRepeatMode('off');
        break;
    }
  }

  public setEqEnabled(enabled: boolean): void {
    this.eqEnabled = enabled;
    this.applyEqFilters();
    this.emit();
  }

  public setEqBand(bandIndex: number, gainDb: number): void {
    if (bandIndex < 0 || bandIndex >= EQ_FREQUENCIES_HZ.length) {
      return;
    }
    this.eqGainsDb[bandIndex] = clamp(gainDb, EQ_MIN_DB, EQ_MAX_DB);
    this.applyEqFilters();
    this.emit();
  }

  public setEqGains(gainsDb: readonly number[]): void {
    for (let i = 0; i < EQ_FREQUENCIES_HZ.length; i += 1) {
      this.eqGainsDb[i] = clamp(gainsDb[i] ?? 0, EQ_MIN_DB, EQ_MAX_DB);
    }
    this.applyEqFilters();
    this.emit();
  }

  public applyEqPreset(presetId: EqPresetId): void {
    const preset = EQ_PRESETS.find((item) => item.id === presetId);
    if (preset === undefined) {
      return;
    }
    this.setEqGains(preset.gainsDb);
  }

  public resetEq(): void {
    this.applyEqPreset('flat');
  }

  public getFrequencyData(): Uint8Array {
    const binCount = this.analyser?.frequencyBinCount ?? 128;
    const output = new Uint8Array(new ArrayBuffer(binCount));
    if (this.analyser !== null && this.state === 'playing') {
      this.analyser.getByteFrequencyData(output);
    }
    return output;
  }

  /**
   * Deterministic manual time advancement useful in unit tests and fallback mode.
   */
  public tick(deltaSec: number): void {
    if (this.disposed || this.state !== 'playing' || deltaSec <= 0) {
      return;
    }
    if (this.currentIndex < 0 || this.currentIndex >= this.queue.length) {
      return;
    }

    const track = this.queue[this.currentIndex];
    this.positionSec = Math.min(track.durationSec, this.positionSec + deltaSec);
    this.lastFallbackTickMs = Date.now();

    if (this.positionSec >= track.durationSec) {
      this.next(false);
      return;
    }

    this.emit();
  }

  public dispose(): void {
    if (this.disposed) {
      return;
    }
    this.disposed = true;
    this.stopActiveAudioNodes();
    this.stopTimer();

    for (const url of this.objectUrls) {
      if (
        typeof URL !== 'undefined' &&
        typeof URL.revokeObjectURL === 'function'
      ) {
        try {
          URL.revokeObjectURL(url);
        } catch {
          // Ignore revoke failures in synthetic environments
        }
      }
    }
    this.objectUrls.clear();
    this.decodedBuffers.clear();

    if (this.audioCtx !== null) {
      try {
        void this.audioCtx.close();
      } catch {
        // Ignore close errors
      }
      this.audioCtx = null;
    }

    this.inputBusGain = null;
    this.synthVoiceBus = null;
    this.eqFilters = [];
    this.masterGain = null;
    this.analyser = null;
    this.noiseBuffer = null;
    this.listeners.clear();
    this.cachedSnapshot = null;
  }

  private cleanupTrackResources(track: AudioTrack): void {
    this.decodedBuffers.delete(track.id);
    if (track.objectUrl !== undefined) {
      this.objectUrls.delete(track.objectUrl);
      if (
        typeof URL !== 'undefined' &&
        typeof URL.revokeObjectURL === 'function'
      ) {
        try {
          URL.revokeObjectURL(track.objectUrl);
        } catch {
          // Ignore revoke errors
        }
      }
    }
  }

  private resolveAdjacentIndex(
    delta: 1 | -1,
    userInitiated: boolean,
  ): number | null {
    if (this.queue.length === 0) {
      return null;
    }

    if (this.shuffle) {
      if (this.shuffleOrder.length !== this.queue.length) {
        this.rebuildShuffleOrder();
      }
      const orderPos = this.shuffleOrder.indexOf(this.currentIndex);
      const safePos = orderPos === -1 ? 0 : orderPos;
      const targetPos = safePos + delta;

      if (targetPos >= 0 && targetPos < this.shuffleOrder.length) {
        return this.shuffleOrder[targetPos];
      }
      if (this.repeatMode === 'all' || (userInitiated && this.repeatMode === 'one')) {
        const wrapped =
          (targetPos + this.shuffleOrder.length) % this.shuffleOrder.length;
        return this.shuffleOrder[wrapped];
      }
      return null;
    }

    const nextIdx = this.currentIndex + delta;
    if (nextIdx >= 0 && nextIdx < this.queue.length) {
      return nextIdx;
    }
    if (this.repeatMode === 'all' || (userInitiated && this.repeatMode === 'one')) {
      return (nextIdx + this.queue.length) % this.queue.length;
    }
    return null;
  }

  private rebuildShuffleOrder(): void {
    const indices = this.queue.map((_, idx) => idx);
    if (!this.shuffle || indices.length <= 1) {
      this.shuffleOrder = indices;
      return;
    }

    // Keep currently playing track at index 0 so toggling shuffle never interrupts audio
    const current = this.currentIndex >= 0 && this.currentIndex < indices.length
      ? this.currentIndex
      : 0;
    const rest = indices.filter((idx) => idx !== current);

    // Deterministic-friendly Fisher-Yates shuffle
    for (let i = rest.length - 1; i > 0; i -= 1) {
      const j = Math.floor(Math.random() * (i + 1));
      const tmp = rest[i];
      rest[i] = rest[j];
      rest[j] = tmp;
    }

    this.shuffleOrder = [current, ...rest];
  }

  private applyMasterGain(): void {
    if (this.audioCtx === null || this.masterGain === null) {
      return;
    }
    const target = this.muted ? 0 : this.volume;
    const now = this.audioCtx.currentTime;
    try {
      this.masterGain.gain.cancelScheduledValues(now);
      this.masterGain.gain.setTargetAtTime(target, now, 0.015);
    } catch {
      this.masterGain.gain.value = target;
    }
  }

  private applyEqFilters(): void {
    if (this.audioCtx === null || this.eqFilters.length === 0) {
      return;
    }
    const now = this.audioCtx.currentTime;
    for (let i = 0; i < this.eqFilters.length; i += 1) {
      const filter = this.eqFilters[i];
      const targetDb = this.eqEnabled ? (this.eqGainsDb[i] ?? 0) : 0;
      try {
        filter.gain.cancelScheduledValues(now);
        filter.gain.setTargetAtTime(targetDb, now, 0.015);
      } catch {
        filter.gain.value = targetDb;
      }
    }
  }

  private startTrackOutput(track: AudioTrack, offsetSec: number): void {
    this.playStartedOffsetSec = offsetSec;
    this.lastFallbackTickMs = Date.now();

    const ctx = this.ensureAudioGraph();
    if (ctx === null || this.inputBusGain === null) {
      return;
    }

    if (ctx.state === 'suspended') {
      void ctx.resume().catch(() => {
        // Browsers may defer resume until direct user gesture
      });
    }

    this.playStartedCtxTime = ctx.currentTime;

    if (track.source === 'local-file') {
      const buffer = this.decodedBuffers.get(track.id);
      if (buffer !== undefined) {
        const source = ctx.createBufferSource();
        source.buffer = buffer;
        source.connect(this.inputBusGain);
        const safeOffset = clamp(offsetSec, 0, Math.max(0, buffer.duration - 0.01));
        source.start(0, safeOffset);
        this.activeBufferSource = source;
      }
      return;
    }

    // Procedural Web Audio synthesis for built-in MIT test tracks
    if (this.synthVoiceBus !== null) {
      const now = ctx.currentTime;
      this.synthVoiceBus.gain.cancelScheduledValues(now);
      this.synthVoiceBus.gain.setValueAtTime(0.001, now);
      this.synthVoiceBus.gain.linearRampToValueAtTime(1.0, now + 0.03);
    }
    this.scheduleSynthSlice(track, offsetSec);
  }

  private stopActiveAudioNodes(): void {
    if (this.activeBufferSource !== null) {
      try {
        this.activeBufferSource.stop();
        this.activeBufferSource.disconnect();
      } catch {
        // Node may already be stopped
      }
      this.activeBufferSource = null;
    }

    if (this.audioCtx !== null && this.synthVoiceBus !== null) {
      const now = this.audioCtx.currentTime;
      try {
        this.synthVoiceBus.gain.cancelScheduledValues(now);
        this.synthVoiceBus.gain.setTargetAtTime(0.0001, now, 0.01);
      } catch {
        this.synthVoiceBus.gain.value = 0;
      }
    }

    for (const node of this.activeSynthNodes) {
      try {
        node.stop();
        node.disconnect();
      } catch {
        // Already ended
      }
    }
    this.activeSynthNodes.clear();
  }

  private scheduleSynthSlice(track: AudioTrack, currentPosSec: number): void {
    if (
      this.audioCtx === null ||
      this.synthVoiceBus === null ||
      track.source !== 'synth'
    ) {
      return;
    }

    const comp =
      SYNTH_COMPOSITIONS[track.synthId ?? track.id] ??
      SYNTH_COMPOSITIONS['synth-01'];

    const eighthSec = 60 / comp.bpm / 2;
    const lookaheadSec = 0.22;
    const startStep = Math.floor(currentPosSec / eighthSec);
    const endStep = Math.floor((currentPosSec + lookaheadSec) / eighthSec);

    const ctxNow = this.audioCtx.currentTime;

    for (let step = startStep; step <= endStep; step += 1) {
      if (step <= this.lastScheduledStep) {
        continue;
      }
      const stepTrackTime = step * eighthSec;
      if (stepTrackTime >= track.durationSec) {
        break;
      }
      const deltaFromNow = Math.max(0, stepTrackTime - currentPosSec);
      const when = ctxNow + deltaFromNow;
      this.scheduleSynthStep(comp, step, when, eighthSec);
      this.lastScheduledStep = step;
    }
  }

  private scheduleSynthStep(
    comp: SynthComposition,
    step: number,
    when: number,
    eighthSec: number,
  ): void {
    if (this.audioCtx === null || this.synthVoiceBus === null) {
      return;
    }
    const ctx = this.audioCtx;
    const barIndex = Math.floor(step / 8) % comp.chordsMidi.length;
    const stepInBar = step % 8;
    const chord = comp.chordsMidi[barIndex];
    const bassMidi = comp.bassMidi[barIndex];

    // 1. Warm chord pad at the beginning of every bar (covers 125 Hz - 1 kHz)
    if (stepInBar === 0) {
      const padDuration = eighthSec * 7.8;
      for (let i = 0; i < chord.length; i += 1) {
        this.triggerTone(
          ctx,
          this.synthVoiceBus,
          midiToHz(chord[i]),
          comp.padWave,
          when,
          padDuration,
          0.045,
          0.18,
          0.35,
          comp.brightnessHz,
        );
      }
    }

    // 2. Deep warm bass note on beats 1 and 3 (covers 31 Hz, 62 Hz, 125 Hz EQ bands)
    if (stepInBar === 0 || stepInBar === 4) {
      const bassGain = stepInBar === 0 ? 0.14 : 0.095;
      this.triggerTone(
        ctx,
        this.synthVoiceBus,
        midiToHz(bassMidi),
        comp.bassWave,
        when,
        eighthSec * 3.4,
        bassGain,
        0.02,
        0.22,
        420,
      );
    }

    // 3. Gentle arpeggio melody voice (covers 500 Hz - 4 kHz EQ bands)
    const arpIdx = comp.arpOffsets[stepInBar % comp.arpOffsets.length];
    const arpMidi = chord[arpIdx % chord.length] + 12;
    this.triggerTone(
      ctx,
      this.synthVoiceBus,
      midiToHz(arpMidi),
      comp.leadWave,
      when,
      eighthSec * 1.6,
      0.042,
      0.012,
      0.16,
      comp.brightnessHz,
    );

    // 4. Soft high-frequency air pulse on off-beats (makes 8 kHz & 16 kHz EQ bands audible)
    if (this.noiseBuffer !== null && stepInBar % 2 === 1) {
      const noise = ctx.createBufferSource();
      noise.buffer = this.noiseBuffer;

      const hp = ctx.createBiquadFilter();
      hp.type = 'highpass';
      hp.frequency.setValueAtTime(5200, when);

      const env = ctx.createGain();
      env.gain.setValueAtTime(comp.shimmerGain, when);
      env.gain.exponentialRampToValueAtTime(0.0001, when + 0.09);

      noise.connect(hp);
      hp.connect(env);
      env.connect(this.synthVoiceBus);

      this.activeSynthNodes.add(noise);
      noise.onended = () => {
        this.activeSynthNodes.delete(noise);
        try {
          noise.disconnect();
          hp.disconnect();
          env.disconnect();
        } catch {
          // Ignore cleanup errors
        }
      };

      noise.start(when);
      noise.stop(when + 0.1);
    }
  }

  private triggerTone(
    ctx: AudioContext,
    destination: AudioNode,
    freqHz: number,
    wave: OscillatorType,
    when: number,
    durationSec: number,
    peakGain: number,
    attackSec: number,
    releaseSec: number,
    lowpassHz: number,
  ): void {
    const osc = ctx.createOscillator();
    osc.type = wave;
    osc.frequency.setValueAtTime(freqHz, when);

    const toneFilter = ctx.createBiquadFilter();
    toneFilter.type = 'lowpass';
    toneFilter.frequency.setValueAtTime(lowpassHz, when);

    const env = ctx.createGain();
    const safeAttack = Math.min(attackSec, durationSec * 0.4);
    const safeRelease = Math.min(releaseSec, durationSec * 0.5);
    const endTime = when + durationSec;

    env.gain.setValueAtTime(0.0001, when);
    env.gain.linearRampToValueAtTime(peakGain, when + safeAttack);
    env.gain.setValueAtTime(peakGain, Math.max(when + safeAttack, endTime - safeRelease));
    env.gain.exponentialRampToValueAtTime(0.0001, endTime);

    osc.connect(toneFilter);
    toneFilter.connect(env);
    env.connect(destination);

    this.activeSynthNodes.add(osc);
    osc.onended = () => {
      this.activeSynthNodes.delete(osc);
      try {
        osc.disconnect();
        toneFilter.disconnect();
        env.disconnect();
      } catch {
        // Ignore disconnect errors
      }
    };

    osc.start(when);
    osc.stop(endTime + 0.02);
  }

  private syncCurrentPosition(): void {
    if (this.state !== 'playing') {
      return;
    }
    if (this.audioCtx !== null && this.mode === 'webaudio') {
      const elapsed = Math.max(0, this.audioCtx.currentTime - this.playStartedCtxTime);
      this.positionSec = clamp(
        this.playStartedOffsetSec + elapsed,
        0,
        this.durationSec,
      );
      return;
    }

    const nowMs = Date.now();
    const deltaSec = Math.max(0, (nowMs - this.lastFallbackTickMs) / 1000);
    this.lastFallbackTickMs = nowMs;
    this.positionSec = clamp(this.positionSec + deltaSec, 0, this.durationSec);
  }

  private startTimer(): void {
    this.stopTimer();
    this.lastFallbackTickMs = Date.now();
    this.tickTimerId = setInterval(() => {
      if (this.disposed || this.state !== 'playing') {
        return;
      }
      if (this.currentIndex < 0 || this.currentIndex >= this.queue.length) {
        this.stop();
        return;
      }

      const track = this.queue[this.currentIndex];
      this.syncCurrentPosition();

      if (this.positionSec >= track.durationSec) {
        this.next(false);
        return;
      }

      if (this.mode === 'webaudio' && track.source === 'synth') {
        this.scheduleSynthSlice(track, this.positionSec);
      }

      this.emit();
    }, 100);
  }

  private stopTimer(): void {
    if (this.tickTimerId !== null) {
      clearInterval(this.tickTimerId);
      this.tickTimerId = null;
    }
  }
}

let sharedEngineInstance: BrowserAudioEngine | null = null;

/**
 * Returns a persistent BrowserAudioEngine instance that survives React layout
 * switches (Library / Discovery / Classic) without interrupting playback.
 */
export function getSharedAudioEngine(): BrowserAudioEngine {
  if (sharedEngineInstance === null) {
    sharedEngineInstance = new BrowserAudioEngine();
  }
  return sharedEngineInstance;
}

export function disposeSharedAudioEngine(): void {
  if (sharedEngineInstance !== null) {
    sharedEngineInstance.dispose();
    sharedEngineInstance = null;
  }
}
