import '@testing-library/jest-dom/vitest';
import {
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from 'vitest';
import App from '../App';
import { PROVIDERS } from '../data/providers';

const EMOJI_REGEX = /[\p{Extended_Pictographic}\u{1F300}-\u{1FAFF}]/u;

beforeAll(() => {
  Object.defineProperty(window, 'matchMedia', {
    writable: true,
    value: vi.fn().mockImplementation((query: string) => ({
      matches: query.includes('prefers-color-scheme: dark'),
      media: query,
      onchange: null,
      addListener: vi.fn(),
      removeListener: vi.fn(),
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      dispatchEvent: vi.fn(),
    })),
  });

  if (typeof HTMLCanvasElement !== 'undefined') {
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
  }

  if (typeof Element !== 'undefined' && !Element.prototype.scrollIntoView) {
    Element.prototype.scrollIntoView = vi.fn();
  }
});

beforeEach(() => {
  window.localStorage.clear();
  document.documentElement.className = '';
  document.documentElement.removeAttribute('data-theme');
  document.documentElement.removeAttribute('data-theme-preference');
  document.documentElement.removeAttribute('data-layout');
  document.documentElement.lang = 'en';
});

afterEach(() => {
  cleanup();
});

describe('ZeroLog Native Music Player web app', () => {
  it('renders clean semantic landmarks with zero console errors', () => {
    const consoleErrorSpy = vi
      .spyOn(console, 'error')
      .mockImplementation(() => undefined);

    try {
      render(<App />);

      expect(screen.getByRole('banner')).toBeInTheDocument();
      expect(screen.getByRole('main')).toBeInTheDocument();
      expect(screen.getByRole('contentinfo')).toBeInTheDocument();
      expect(screen.getByTestId('app-shell')).toHaveAttribute(
        'data-layout',
        'library',
      );
      expect(consoleErrorSpy).not.toHaveBeenCalled();
    } finally {
      consoleErrorSpy.mockRestore();
    }
  });

  it('renders all 14 providers honestly with accurate gate statuses and working filters', async () => {
    const user = userEvent.setup();
    render(<App />);

    const providersSection = document.getElementById('providers');
    expect(providersSection).not.toBeNull();
    const scoped = within(providersSection as HTMLElement);

    const rows = (providersSection as HTMLElement).querySelectorAll(
      'tbody tr[data-provider-id]',
    );
    expect(rows).toHaveLength(14);
    expect(PROVIDERS).toHaveLength(14);

    const localRow = (providersSection as HTMLElement).querySelector(
      'tr[data-provider-id="local"]',
    );
    expect(localRow).not.toBeNull();
    expect(localRow).toHaveAttribute('data-gate-status', 'ready');
    expect(within(localRow as HTMLElement).getByText(/Ready/i)).toBeInTheDocument();

    const youtubeRow = (providersSection as HTMLElement).querySelector(
      'tr[data-provider-id="youtube"]',
    );
    expect(youtubeRow).not.toBeNull();
    expect(youtubeRow).toHaveAttribute('data-gate-status', 'blocked');
    expect(within(youtubeRow as HTMLElement).getByText(/Blocked/i)).toBeInTheDocument();

    const spotifyRow = (providersSection as HTMLElement).querySelector(
      'tr[data-provider-id="spotify"]',
    );
    expect(spotifyRow).not.toBeNull();
    expect(spotifyRow).toHaveAttribute('data-gate-status', 'requires-approval');
    expect(
      within(spotifyRow as HTMLElement).getByText(/Requires Approval/i),
    ).toBeInTheDocument();

    const filterGroup = scoped.getByRole('group', {
      name: /filter providers by gate status/i,
    });
    await user.click(
      within(filterGroup).getByRole('button', { name: /^Blocked/i }),
    );
    const blockedRows = (providersSection as HTMLElement).querySelectorAll(
      'tbody tr[data-provider-id]',
    );
    expect(blockedRows).toHaveLength(8);

    await user.click(
      within(filterGroup).getByRole('button', { name: /^Ready/i }),
    );
    const readyRows = (providersSection as HTMLElement).querySelectorAll(
      'tbody tr[data-provider-id]',
    );
    expect(readyRows).toHaveLength(2);
  });

  it('preserves playback state, active track, and search query across Library, Discovery, and Classic layouts', async () => {
    const user = userEvent.setup();
    render(<App />);

    const appShell = screen.getByTestId('app-shell');
    const workspace = screen.getByTestId('player-workspace');

    expect(appShell).toHaveAttribute('data-layout', 'library');
    expect(workspace).toHaveAttribute('data-layout', 'library');

    const playPauseBtn = screen.getByTestId('transport-play-pause');
    expect(playPauseBtn).toHaveAttribute('aria-label', 'Play');
    await user.click(playPauseBtn);
    expect(screen.getByTestId('transport-play-pause')).toHaveAttribute(
      'aria-label',
      'Pause',
    );

    const searchInput = screen.getByTestId('player-search-input');
    await user.type(searchInput, 'Alpine');
    expect(searchInput).toHaveValue('Alpine');

    const nowPlaying = within(workspace).getByLabelText('Now Playing');
    expect(within(nowPlaying).getByText('Alpine Drift')).toBeInTheDocument();

    // Switch to Discovery
    await user.click(screen.getByRole('tab', { name: 'Discovery' }));
    expect(appShell).toHaveAttribute('data-layout', 'discovery');
    expect(workspace).toHaveAttribute('data-layout', 'discovery');
    expect(document.documentElement).toHaveAttribute('data-layout', 'discovery');
    expect(screen.getByTestId('transport-play-pause')).toHaveAttribute(
      'aria-label',
      'Pause',
    );
    expect(screen.getByTestId('player-search-input')).toHaveValue('Alpine');
    expect(
      within(within(workspace).getByLabelText('Now Playing')).getByText(
        'Alpine Drift',
      ),
    ).toBeInTheDocument();

    // Switch to Classic
    await user.click(screen.getByRole('tab', { name: 'Classic' }));
    expect(appShell).toHaveAttribute('data-layout', 'classic');
    expect(workspace).toHaveAttribute('data-layout', 'classic');
    expect(document.documentElement).toHaveAttribute('data-layout', 'classic');
    expect(screen.getByTestId('transport-play-pause')).toHaveAttribute(
      'aria-label',
      'Pause',
    );
    expect(screen.getByTestId('player-search-input')).toHaveValue('Alpine');
    expect(
      within(within(workspace).getByLabelText('Now Playing')).getByText(
        'Alpine Drift',
      ),
    ).toBeInTheDocument();

    // Switch back to Library
    await user.click(screen.getByRole('tab', { name: 'Library' }));
    expect(appShell).toHaveAttribute('data-layout', 'library');
    expect(screen.getByTestId('transport-play-pause')).toHaveAttribute(
      'aria-label',
      'Pause',
    );
    expect(screen.getByTestId('player-search-input')).toHaveValue('Alpine');
  });

  it('toggles Dark/Light theme and EN/DE-CH language with Swiss ss spelling', async () => {
    const user = userEvent.setup();
    render(<App />);

    // Initial matchMedia mock returns dark
    expect(document.documentElement).toHaveAttribute('data-theme', 'dark');

    const themeBtn = screen.getByRole('button', {
      name: /switch to light theme/i,
    });
    await user.click(themeBtn);
    expect(document.documentElement).toHaveAttribute('data-theme', 'light');

    const backToDarkBtn = screen.getByRole('button', {
      name: /switch to dark theme/i,
    });
    await user.click(backToDarkBtn);
    expect(document.documentElement).toHaveAttribute('data-theme', 'dark');

    // Switch language EN -> DE-CH
    const langBtn = screen.getByRole('button', { name: /switch language/i });
    await user.click(langBtn);

    expect(document.documentElement.lang).toBe('de-CH');
    expect(
      screen.getByRole('heading', {
        name: /Nativer Musikplayer, gebaut in Rust/i,
      }),
    ).toBeInTheDocument();

    // Swiss German spelling: zero German Eszett anywhere in rendered DOM
    const deBodyText = document.body.textContent ?? '';
    expect(deBodyText).not.toContain('\u00df');
    expect(deBodyText).toMatch(/ausschliesslich|Schliessen|Fusszeilen|gross/i);
  });

  it('opens and closes an ADR detail drawer via click and Escape key with all V3 fields', async () => {
    const user = userEvent.setup();
    render(<App />);

    const inspectYoutubeBtn = screen.getByRole('button', {
      name: /Inspect ADR: YouTube Music \(ADR-0007\)/i,
    });
    await user.click(inspectYoutubeBtn);

    const dialog = screen.getByRole('dialog');
    expect(dialog).toBeInTheDocument();
    expect(
      within(dialog).getByText(/YouTube Music — Architecture Decision Record/i),
    ).toBeInTheDocument();
    expect(
      within(dialog).getAllByText(/docs\/adr\/ADR-0007-youtube-music\.md/i).length,
    ).toBeGreaterThan(0);
    expect(
      within(dialog).getByText(/Switzerland \(CH\) Region Note/i),
    ).toBeInTheDocument();
    expect(
      within(dialog).getByText(/Multi-Service Rule/i),
    ).toBeInTheDocument();

    const officialLinks = within(dialog).getAllByRole('link');
    expect(officialLinks.length).toBeGreaterThan(0);
    for (const link of officialLinks) {
      expect(link).toHaveAttribute('rel', 'noopener noreferrer');
    }

    // Close via Escape key
    fireEvent.keyDown(document, { key: 'Escape' });
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('disables 10-band EQ with policy notice when switching to Spotify and links to Spotify ADR', async () => {
    const user = userEvent.setup();
    render(<App />);

    // Open EQ drawer on Local Library first — sliders should be enabled
    const eqToggleBtn = screen.getByRole('button', { name: '10-Band EQ' });
    await user.click(eqToggleBtn);

    const eqDrawer = screen.getByTestId('eq-drawer');
    const localSliders = within(eqDrawer).getAllByRole('slider');
    expect(localSliders).toHaveLength(10);
    expect(localSliders[0]).not.toBeDisabled();

    // Switch active provider to Spotify
    await user.click(screen.getByTestId('provider-btn-spotify'));

    const policyBanner = screen.getByTestId('eq-policy-banner');
    expect(policyBanner).toBeInTheDocument();
    expect(policyBanner).toHaveTextContent(/Spotify/i);
    expect(policyBanner).toHaveTextContent(/DSP bypassed/i);

    const spotifySliders = within(screen.getByTestId('eq-drawer')).getAllByRole(
      'slider',
    );
    expect(spotifySliders).toHaveLength(10);
    for (const slider of spotifySliders) {
      expect(slider).toBeDisabled();
    }

    // Clicking "Read ADR (ADR-0008)" inside the player opens Spotify's ADR drawer
    await user.click(
      within(policyBanner).getByRole('button', { name: /Read ADR \(ADR-0008\)/i }),
    );
    const dialog = screen.getByRole('dialog');
    expect(
      within(dialog).getByText(/Spotify — Architecture Decision Record/i),
    ).toBeInTheDocument();
    expect(
      within(dialog).getAllByText(/docs\/adr\/ADR-0008-spotify\.md/i).length,
    ).toBeGreaterThan(0);
  });

  it('contains zero emojis and zero banned "Get Started" CTAs across EN and DE views', async () => {
    const user = userEvent.setup();
    render(<App />);

    const enText = document.body.textContent ?? '';
    expect(EMOJI_REGEX.test(enText)).toBe(false);
    expect(enText).not.toMatch(/get started/i);

    await user.click(screen.getByRole('button', { name: /switch language/i }));
    const deText = document.body.textContent ?? '';
    expect(EMOJI_REGEX.test(deText)).toBe(false);
    expect(deText).not.toMatch(/get started/i);
  });
});
