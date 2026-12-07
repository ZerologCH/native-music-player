import { useCallback, useEffect, useState } from 'react';
import { ArchitectureSection } from './components/ArchitectureSection';
import { DownloadsSection } from './components/DownloadsSection';
import { Footer } from './components/Footer';
import { Header } from './components/Header';
import { HeroSection } from './components/HeroSection';
import {
  PlayerWorkspace,
  type PlaybackSyncState,
  type PlayerLayout,
} from './components/PlayerWorkspace';
import { ProvidersMatrix } from './components/ProvidersMatrix';
import type { ProviderId } from './data/providers';
import { I18nProvider, useI18n } from './lib/i18n';
import { ThemeProvider } from './lib/theme';

type SectionId = 'player' | 'providers' | 'architecture' | 'downloads';

const SECTION_IDS: readonly SectionId[] = [
  'player',
  'providers',
  'architecture',
  'downloads',
];

function getInitialSection(): SectionId {
  if (typeof window === 'undefined') {
    return 'player';
  }
  const hash = window.location.hash.replace(/^#/, '').toLowerCase();
  if ((SECTION_IDS as readonly string[]).includes(hash)) {
    return hash as SectionId;
  }
  const path = window.location.pathname.toLowerCase();
  if (path.includes('/providers')) {
    return 'providers';
  }
  if (path.includes('/architecture')) {
    return 'architecture';
  }
  if (path.includes('/downloads')) {
    return 'downloads';
  }
  return 'player';
}

function getLayoutAccent(layout: PlayerLayout): string {
  switch (layout) {
    case 'discovery':
      return '#FF3B30';
    case 'classic':
      return '#FF9F0A';
    case 'library':
      return '#1ED760';
  }
}

function AppShell() {
  const { t } = useI18n();
  const [layout, setLayout] = useState<PlayerLayout>('library');
  const [activeSection, setActiveSection] = useState<SectionId>(() =>
    getInitialSection(),
  );
  const [selectedAdrId, setSelectedAdrId] = useState<string | null>(null);
  const [playbackSync, setPlaybackSync] = useState<PlaybackSyncState>({
    isPlaying: false,
    trackTitle: 'Alpine Drift',
    trackArtist: 'ZeroLog Synth Lab',
    energy: 0.25,
  });

  useEffect(() => {
    if (typeof document !== 'undefined') {
      document.documentElement.setAttribute('data-layout', layout);
    }
  }, [layout]);

  useEffect(() => {
    if (
      typeof document === 'undefined' ||
      typeof IntersectionObserver === 'undefined'
    ) {
      return undefined;
    }

    const sections = SECTION_IDS.map((id) => document.getElementById(id)).filter(
      (el): el is HTMLElement => el !== null,
    );
    if (sections.length === 0) {
      return undefined;
    }

    const observer = new IntersectionObserver(
      (entries) => {
        const intersecting = entries.filter((entry) => entry.isIntersecting);
        if (intersecting.length === 0) {
          return;
        }
        const topEntry = intersecting.reduce((best, curr) =>
          curr.boundingClientRect.top < best.boundingClientRect.top ? curr : best,
        );
        const nextId = topEntry.target.id;
        if ((SECTION_IDS as readonly string[]).includes(nextId)) {
          setActiveSection(nextId as SectionId);
        }
      },
      { rootMargin: '-25% 0px -65% 0px' },
    );

    for (const section of sections) {
      observer.observe(section);
    }

    return () => {
      observer.disconnect();
    };
  }, []);

  const handleNavigate = useCallback((id: string) => {
    if ((SECTION_IDS as readonly string[]).includes(id)) {
      setActiveSection(id as SectionId);
    }
    if (typeof document !== 'undefined') {
      const target = document.getElementById(id);
      if (target && typeof target.scrollIntoView === 'function') {
        const prefersReducedMotion =
          typeof window !== 'undefined' &&
          typeof window.matchMedia === 'function' &&
          window.matchMedia('(prefers-reduced-motion: reduce)').matches;
        target.scrollIntoView({
          behavior: prefersReducedMotion ? 'auto' : 'smooth',
          block: 'start',
        });
      }
    }
  }, []);

  const handlePlaybackChange = useCallback((next: PlaybackSyncState) => {
    setPlaybackSync((prev) => {
      if (
        prev.isPlaying === next.isPlaying &&
        prev.trackTitle === next.trackTitle &&
        prev.trackArtist === next.trackArtist &&
        Math.abs(prev.energy - next.energy) < 0.01
      ) {
        return prev;
      }
      return next;
    });
  }, []);

  const handleInspectAdr = useCallback((providerId: string) => {
    setSelectedAdrId(providerId);
    setActiveSection('providers');
  }, []);

  const handleSelectAdr = useCallback((providerId: ProviderId | null) => {
    setSelectedAdrId(providerId);
  }, []);

  return (
    <div className="app-shell" data-layout={layout} data-testid="app-shell">
      <Header activeSection={activeSection} onNavigate={handleNavigate} />

      <main id="main-content" className="main-content">
        <div className="page-stack">
          <HeroSection
            isPlaying={playbackSync.isPlaying}
            accentColor={getLayoutAccent(layout)}
            energyLevel={playbackSync.energy}
            currentTitle={playbackSync.trackTitle || undefined}
            currentArtist={playbackSync.trackArtist || undefined}
            layout={layout}
            onLaunchPlayer={() => handleNavigate('player')}
            onInspectProviders={() => handleNavigate('providers')}
          />

          <section
            id="player"
            aria-labelledby="player-section-heading"
            className="player-section"
          >
            <div className="section-head">
              <div>
                <h2 id="player-section-heading" className="section-title">
                  {t.player.heading}
                </h2>
                <p className="section-lead" style={{ marginTop: 'var(--s2)' }}>
                  {t.player.subtitle}
                </p>
              </div>
            </div>

            <PlayerWorkspace
              layout={layout}
              onLayoutChange={setLayout}
              onPlaybackChange={handlePlaybackChange}
              onInspectAdr={handleInspectAdr}
            />
          </section>

          <ProvidersMatrix
            selectedAdrId={selectedAdrId}
            onSelectAdr={handleSelectAdr}
          />

          <ArchitectureSection />

          <DownloadsSection />
        </div>
      </main>

      <Footer />
    </div>
  );
}

export function App() {
  return (
    <ThemeProvider>
      <I18nProvider>
        <AppShell />
      </I18nProvider>
    </ThemeProvider>
  );
}

export default App;
