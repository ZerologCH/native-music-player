import { useMemo } from 'react';
import {
  FileText,
  Lock,
  RotateCcw,
  ShieldCheck,
  Sliders,
  X,
} from 'lucide-react';
import type { ProviderRecord } from '../data/providers';
import {
  EQ_FREQUENCIES_HZ,
  EQ_MAX_DB,
  EQ_MIN_DB,
  type AudioEngineSnapshot,
  type BrowserAudioEngine,
} from '../lib/audio-engine';
import { useI18n } from '../lib/i18n';

export interface EqDrawerPreset {
  readonly id: 'flat' | 'warm-acoustic' | 'studio-monitor' | 'late-night';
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

export const EQ_DRAWER_PRESETS: readonly EqDrawerPreset[] = [
  {
    id: 'flat',
    label: { en: 'Flat', de: 'Neutral' },
    gainsDb: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
  },
  {
    id: 'warm-acoustic',
    label: { en: 'Warm Acoustic', de: 'Warmes Akustik' },
    gainsDb: [3, 2.5, 2, 1, 0.5, 0, 1, 2, 1.5, 0.5],
  },
  {
    id: 'studio-monitor',
    label: { en: 'Studio Monitor', de: 'Studio-Monitor' },
    gainsDb: [1, 0.5, 0, -0.5, 0, 0.5, 1, 1.5, 1, 0.5],
  },
  {
    id: 'late-night',
    label: { en: 'Late Night', de: 'Nachtmodus' },
    gainsDb: [-2, -1, 0.5, 1.5, 2, 1.5, 0.5, -1, -2.5, -4],
  },
];

function formatFrequencyLabel(freqHz: number): string {
  if (freqHz >= 1000) {
    return `${freqHz / 1000}k`;
  }
  return String(freqHz);
}

function formatGainDb(gainDb: number): string {
  const rounded = Math.round(gainDb * 10) / 10;
  if (Math.abs(rounded) < 0.05) {
    return '0.0';
  }
  const formatted = Number.isInteger(rounded)
    ? `${rounded}.0`
    : rounded.toFixed(1);
  return rounded > 0 ? `+${formatted}` : formatted;
}

function detectDrawerPreset(
  gainsDb: readonly number[],
): EqDrawerPreset['id'] | 'custom' {
  for (const preset of EQ_DRAWER_PRESETS) {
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

export interface EqDrawerProps {
  engine: BrowserAudioEngine;
  snapshot: AudioEngineSnapshot;
  activeProvider: ProviderRecord;
  isOpen: boolean;
  onClose: () => void;
  onInspectAdr?: (providerId: string) => void;
}

export function EqDrawer({
  engine,
  snapshot,
  activeProvider,
  isOpen,
  onClose,
  onInspectAdr,
}: EqDrawerProps) {
  const { lang, t } = useI18n();

  const dspAllowed = activeProvider.dspAllowed;
  const isBypassed = !dspAllowed || !snapshot.eqEnabled;

  const activePresetId = useMemo(
    () => detectDrawerPreset(snapshot.eqGainsDb),
    [snapshot.eqGainsDb],
  );

  if (!isOpen) {
    return null;
  }

  const handleToggleEq = () => {
    if (!dspAllowed) {
      return;
    }
    engine.setEqEnabled(!snapshot.eqEnabled);
  };

  const handleApplyPreset = (preset: EqDrawerPreset) => {
    if (!dspAllowed) {
      return;
    }
    if (!snapshot.eqEnabled) {
      engine.setEqEnabled(true);
    }
    engine.setEqGains(preset.gainsDb);
  };

  const handleReset = () => {
    if (!dspAllowed) {
      return;
    }
    engine.resetEq();
  };

  const handleBandChange = (bandIndex: number, rawValue: string) => {
    if (!dspAllowed) {
      return;
    }
    const parsed = Number.parseFloat(rawValue);
    if (!Number.isFinite(parsed)) {
      return;
    }
    if (!snapshot.eqEnabled) {
      engine.setEqEnabled(true);
    }
    engine.setEqBand(bandIndex, parsed);
  };

  const handleBandReset = (bandIndex: number) => {
    if (!dspAllowed) {
      return;
    }
    engine.setEqBand(bandIndex, 0);
  };

  const statusBadgeClass = dspAllowed
    ? snapshot.eqEnabled
      ? 'status-badge status-ok'
      : 'status-badge'
    : activeProvider.gateStatus === 'blocked'
      ? 'status-badge status-blocked'
      : 'status-badge status-warn';

  const statusBadgeText = dspAllowed
    ? snapshot.eqEnabled
      ? lang === 'de'
        ? 'DSP aktiv · Biquad'
        : 'DSP Active · Biquad'
      : lang === 'de'
        ? 'EQ umgangen'
        : 'EQ Bypassed'
    : lang === 'de'
      ? 'DSP gesperrt · Policy-Gate'
      : 'DSP Disabled · Policy Gate';

  const closeLabel =
    lang === 'de' ? 'Equalizer schliessen' : 'Close equalizer';

  const resetLabel = lang === 'de' ? 'Zurücksetzen' : 'Reset';

  const customLabel = lang === 'de' ? 'Benutzerdefiniert' : 'Custom';

  const readAdrLabel = lang === 'de' ? 'ADR lesen' : 'Read ADR';

  return (
    <section
      className="eq-panel"
      aria-label={t.player.eq.title}
      data-testid="eq-drawer"
    >
      <div className="eq-header">
        <div
          style={{
            display: 'flex',
            flexWrap: 'wrap',
            alignItems: 'center',
            gap: 10,
          }}
        >
          <Sliders size={16} aria-hidden="true" />
          <h3 className="side-panel-title">{t.player.eq.title}</h3>
          <span className={statusBadgeClass}>{statusBadgeText}</span>
          {activePresetId === 'custom' && dspAllowed ? (
            <span className="track-codec-pill">{customLabel}</span>
          ) : null}
        </div>

        <div className="eq-controls-row">
          <button
            type="button"
            className={`btn-ghost${dspAllowed && snapshot.eqEnabled ? ' is-active' : ''}`}
            onClick={handleToggleEq}
            disabled={!dspAllowed}
            aria-pressed={dspAllowed && snapshot.eqEnabled}
          >
            {dspAllowed && snapshot.eqEnabled
              ? t.player.eq.disable
              : t.player.eq.enable}
          </button>

          <button
            type="button"
            className="btn-ghost"
            onClick={handleReset}
            disabled={!dspAllowed}
            aria-label={t.player.eq.resetFlat}
          >
            <RotateCcw size={14} aria-hidden="true" />
            <span>{resetLabel}</span>
          </button>

          <button
            type="button"
            className="icon-btn"
            onClick={onClose}
            aria-label={closeLabel}
            title={closeLabel}
          >
            <X size={16} aria-hidden="true" />
          </button>
        </div>
      </div>

      {!dspAllowed ? (
        <div
          className={`policy-banner ${
            activeProvider.gateStatus === 'blocked' ? 'is-error' : 'is-warn'
          }`}
          role="status"
          data-testid="eq-policy-banner"
        >
          <Lock
            size={16}
            className="policy-banner-icon"
            aria-hidden="true"
          />
          <div className="policy-banner-content">
            <p className="policy-banner-title">
              {activeProvider.name}: {t.player.eq.bypassedBanner}
            </p>
            <p className="policy-banner-text">
              {activeProvider.cacheAndBranding[lang]}{' '}
              {activeProvider.gateSummary[lang]}
            </p>
          </div>
          {onInspectAdr ? (
            <button
              type="button"
              className="btn-secondary"
              onClick={() => onInspectAdr(activeProvider.id)}
              style={{ flexShrink: 0 }}
            >
              <FileText size={14} aria-hidden="true" />
              <span>
                {readAdrLabel} ({activeProvider.adrId})
              </span>
            </button>
          ) : null}
        </div>
      ) : (
        <div
          style={{
            display: 'flex',
            flexWrap: 'wrap',
            alignItems: 'center',
            justifyContent: 'space-between',
            gap: 10,
          }}
        >
          <div
            className="eq-controls-row"
            role="group"
            aria-label={t.player.eq.presetsLabel}
          >
            <span
              style={{
                fontSize: 12,
                fontWeight: 600,
                color: 'var(--ink-2)',
                textTransform: 'uppercase',
                letterSpacing: '0.04em',
              }}
            >
              {t.player.eq.presetsLabel}
            </span>
            {EQ_DRAWER_PRESETS.map((preset) => {
              const isSelected = activePresetId === preset.id;
              return (
                <button
                  key={preset.id}
                  type="button"
                  className={`filter-chip${isSelected ? ' is-active' : ''}`}
                  onClick={() => handleApplyPreset(preset)}
                  aria-pressed={isSelected}
                  disabled={!dspAllowed}
                >
                  {preset.label[lang]}
                </button>
              );
            })}
          </div>

          <span
            style={{
              display: 'inline-flex',
              alignItems: 'center',
              gap: 6,
              fontSize: 12,
              color: 'var(--ink-2)',
            }}
          >
            <ShieldCheck size={14} aria-hidden="true" />
            <span>
              {snapshot.eqEnabled
                ? t.player.eq.activeBanner
                : lang === 'de'
                  ? 'Filterbank vorübergehend auf 0 dB umgangen.'
                  : 'Filter bank temporarily bypassed at 0 dB.'}
            </span>
          </span>
        </div>
      )}

      <div
        className={`eq-bands-grid${isBypassed ? ' is-bypassed' : ''}`}
        role="group"
        aria-label={
          lang === 'de'
            ? '10-Band-Frequenzregler (31 Hz bis 16 kHz)'
            : '10-band frequency sliders (31 Hz to 16 kHz)'
        }
      >
        {EQ_FREQUENCIES_HZ.map((freqHz, idx) => {
          const gainDb = snapshot.eqGainsDb[idx] ?? 0;
          const freqShort = formatFrequencyLabel(freqHz);
          const freqAria = freqHz >= 1000 ? `${freqHz / 1000} kHz` : `${freqHz} Hz`;

          return (
            <div key={freqHz} className="eq-band-col">
              <span className="eq-db-readout tabular-nums">
                {formatGainDb(gainDb)} dB
              </span>
              <div className="eq-slider-slot">
                <input
                  type="range"
                  className="eq-slider"
                  min={EQ_MIN_DB}
                  max={EQ_MAX_DB}
                  step={0.5}
                  value={gainDb}
                  disabled={!dspAllowed}
                  onChange={(event) => handleBandChange(idx, event.target.value)}
                  onDoubleClick={() => handleBandReset(idx)}
                  aria-label={`${freqAria} ${t.player.eq.bandAriaSuffix}`}
                  aria-valuetext={`${formatGainDb(gainDb)} dB`}
                  title={
                    dspAllowed
                      ? `${freqAria}: ${formatGainDb(gainDb)} dB`
                      : t.player.eq.bypassedBanner
                  }
                />
              </div>
              <span className="eq-freq-label">{freqShort}</span>
            </div>
          );
        })}
      </div>
    </section>
  );
}

export default EqDrawer;
