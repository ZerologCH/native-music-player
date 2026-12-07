import { type MouseEvent } from 'react';
import { ArrowRight, Play } from 'lucide-react';
import { useI18n } from '../lib/i18n';
import {
  StudioMotionCanvas,
  type StudioMotionLayout,
} from './StudioMotionCanvas';

export interface HeroSectionProps {
  isPlaying?: boolean;
  accentColor?: string;
  energyLevel?: number;
  currentTitle?: string;
  currentArtist?: string;
  layout?: StudioMotionLayout;
  onLaunchPlayer?: () => void;
  onInspectProviders?: () => void;
}

function getDefaultAccent(layout: StudioMotionLayout): string {
  switch (layout) {
    case 'discovery':
      return '#D9261C';
    case 'classic':
      return '#FF9F0A';
    case 'library':
      return '#1ED760';
  }
}

export function HeroSection({
  isPlaying = false,
  accentColor,
  energyLevel = 0.45,
  currentTitle,
  currentArtist,
  layout = 'library',
  onLaunchPlayer,
  onInspectProviders,
}: HeroSectionProps = {}) {
  const { lang } = useI18n();
  const isDe = lang === 'de';
  const resolvedAccent = accentColor ?? getDefaultAccent(layout);

  const title =
    currentTitle ??
    (isDe ? 'Akustik-Referenz (48 kHz)' : 'Acoustic Reference (48 kHz)');
  const artist =
    currentArtist ?? (isDe ? 'Symphonia · Lokal' : 'Symphonia · Local');

  const handleLaunchClick = (): void => {
    if (onLaunchPlayer) {
      onLaunchPlayer();
      return;
    }
    if (typeof document !== 'undefined') {
      const target = document.getElementById('player');
      const prefersReducedMotion =
        typeof window !== 'undefined' &&
        typeof window.matchMedia === 'function' &&
        window.matchMedia('(prefers-reduced-motion: reduce)').matches;
      target?.scrollIntoView({
        behavior: prefersReducedMotion ? 'auto' : 'smooth',
        block: 'start',
      });
    }
  };

  const handleInspectClick = (event: MouseEvent<HTMLAnchorElement>): void => {
    if (onInspectProviders) {
      event.preventDefault();
      onInspectProviders();
    }
  };

  return (
    <section aria-labelledby="hero-heading" className="hero-section">
      <div className="hero-split">
        <div className="hero-copy">
          <h1 id="hero-heading" className="hero-title">
            {isDe
              ? 'Nativer Musikplayer, gebaut in Rust'
              : 'Native music playback, built in Rust'}
          </h1>

          <p className="hero-lead">
            {isDe
              ? 'Drei umschaltbare Desktop-Ansichten, native Symphonia-Dekodierung und transparente Policy-Gates für 14 Musikquellen.'
              : 'Three switchable desktop layouts, native Symphonia decoding, and honest policy gates across 14 music sources.'}
          </p>

          <div className="hero-cta-row">
            <button
              type="button"
              className="btn-primary"
              onClick={handleLaunchClick}
            >
              <Play size={15} fill="currentColor" aria-hidden="true" />
              <span>{isDe ? 'Player starten' : 'Launch player'}</span>
            </button>

            <a
              href="#providers"
              className="hero-matrix-link"
              onClick={handleInspectClick}
            >
              <span>{isDe ? '14-Provider-Matrix' : '14-provider matrix'}</span>
              <ArrowRight size={15} aria-hidden="true" />
            </a>
          </div>

          <p className="hero-meta">
            {isDe
              ? 'MIT-Lizenz · Rust + wgpu · Keine Telemetrie'
              : 'MIT License · Rust + wgpu · Zero telemetry'}
          </p>
        </div>

        <div className="hero-media">
          <div className="hero-photo-frame">
            <img
              src="./assets/photos/guitar-light.jpg"
              alt={
                isDe
                  ? 'Akustische Gitarre im abgedunkelten Studio'
                  : 'Acoustic guitar lit in a dark recording studio'
              }
              loading="eager"
              decoding="async"
              className="hero-photo"
            />
            <div aria-hidden="true" className="hero-photo-scrim" />
          </div>

          <div className="hero-studio-plate">
            <StudioMotionCanvas
              isPlaying={isPlaying}
              accentColor={resolvedAccent}
              energyLevel={energyLevel}
              currentTitle={title}
              currentArtist={artist}
              layout={layout}
            />
          </div>
        </div>
      </div>
    </section>
  );
}

export default HeroSection;
