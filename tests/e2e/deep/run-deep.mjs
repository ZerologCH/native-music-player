#!/usr/bin/env node
/**
 * Deep E2E Suite — ZeroLog Native Music Player (MIT)
 *
 * Verifies:
 * 1. Static SEO & monitoring endpoints (/healthz, /api/v1/status or /status.json,
 *    /version.json, /robots.txt, /sitemap.xml, /404.html, and clean static routes
 *    /providers/, /architecture/, /downloads/ with route-specific SEO metadata)
 * 2. Layout switching during active playback preserves playback state, position, and queue
 * 3. Honest provider policy badges (BLOCKED markers on all 8 policy-blocked platforms:
 *    YouTube Music, Spotify, Apple Music, TIDAL, Deezer, Qobuz, Amazon Music, SoundCloud)
 * 4. ADR drawer opening & content verification + clean dismissal
 * 5. EQ disabled / DSP bypass notice on non-local providers
 * 6. Responsive viewports (1440x900, 768x1024, 390x844, 320x568) in Dark & Light modes
 *    with zero horizontal overflow, exact ZeroLog tokens, and zero external requests
 * 7. Keyboard focus navigation, semantic accessibility landmarks, Swiss German spelling,
 *    and zero console/page errors across the full session
 */
import {
  attachPageMonitors,
  BLOCKED_PROVIDERS,
  createReporter,
  findFirstVisible,
  findLanguageToggle,
  findLayoutControl,
  launchBrowser,
  loadPlaywright,
  NON_LOCAL_SELECTABLE_PROVIDERS,
  parseTimeToSeconds,
  probeStatusEndpoint,
  resolveTargetBaseUrl,
  resolveUrl,
  selectProvider,
} from '../_shared.mjs';

const reporter = createReporter('deep');
const { chromium } = loadPlaywright();

const { baseUrl, server } = await resolveTargetBaseUrl();
const originHost = new URL(baseUrl).host;

console.log(`Running deep E2E suite against: ${baseUrl}\n`);

async function capturePlaybackSnapshot(page) {
  return page.evaluate(() => {
    const pickText = (selectors) => {
      for (const sel of selectors) {
        const el = document.querySelector(sel);
        if (el && (el.textContent || '').trim()) {
          return (el.textContent || '').trim();
        }
      }
      return '';
    };

    const transportRoot =
      document.querySelector('[data-testid="transport-bar"]') ||
      document.querySelector('[data-testid="player-bar"]') ||
      document.querySelector('[data-testid="playback-bar"]') ||
      document.querySelector('[role="region"][aria-label*="playback" i]') ||
      document.querySelector('[role="region"][aria-label*="player" i]') ||
      document.body;

    const pauseBtn =
      document.querySelector('[data-testid="play-pause-btn"][data-playing="true"]') ||
      document.querySelector('[data-testid="play-pause-btn"][aria-pressed="true"]') ||
      document.querySelector('[data-playback-state="playing"]') ||
      document.querySelector('button[aria-label*="pause" i]') ||
      document.querySelector('button[title*="pause" i]');

    const playStateAttr =
      document
        .querySelector('[data-playback-state]')
        ?.getAttribute('data-playback-state') || '';

    const trackTitle = pickText([
      '[data-testid="now-playing-title"]',
      '[data-testid="current-track-title"]',
      '[data-testid="transport-track-title"]',
      '[data-testid="active-track-title"]',
      '[data-testid="now-playing"] strong',
      '[data-testid="now-playing"] h3',
      '[data-testid="now-playing"]',
    ]);

    const positionText = pickText([
      '[data-testid="playback-position"]',
      '[data-testid="elapsed-time"]',
      '[data-testid="current-time"]',
      '[data-testid="transport-elapsed"]',
    ]);

    let sliderValue = null;
    const seekSlider =
      document.querySelector('input[type="range"][data-testid*="seek" i]') ||
      document.querySelector('input[type="range"][data-testid*="progress" i]') ||
      document.querySelector('input[type="range"][aria-label*="seek" i]') ||
      document.querySelector('input[type="range"][aria-label*="progress" i]') ||
      document.querySelector('input[type="range"][aria-label*="position" i]');
    if (seekSlider) {
      const val = Number(seekSlider.value);
      if (Number.isFinite(val)) sliderValue = val;
    }

    // Fallback: look for first m:ss timestamp inside the transport region
    let fallbackTimeText = '';
    if (!positionText && transportRoot) {
      const m = (transportRoot.textContent || '').match(/\b\d+:\d{2}\b/);
      if (m) fallbackTimeText = m[0];
    }

    const queueItems = Array.from(
      document.querySelectorAll(
        '[data-testid="queue-item"], [data-testid^="queue-track-"], [data-testid="queue-list"] li',
      ),
    ).map((el) => (el.textContent || '').trim().slice(0, 60));

    const queueCountText = pickText([
      '[data-testid="queue-count"]',
      '[data-testid="queue-badge"]',
    ]);

    return {
      isPlaying:
        Boolean(pauseBtn) || playStateAttr.toLowerCase() === 'playing',
      playStateAttr,
      trackTitle,
      positionText: positionText || fallbackTimeText,
      sliderValue,
      queueCount: queueItems.length,
      queueSignature: queueItems.join('|') || queueCountText,
    };
  });
}

async function ensureActivePlayback(page) {
  // Prefer Local provider so deterministic in-browser playback works cleanly.
  await selectProvider(page, {
    id: 'local',
    label: 'Local',
    pattern: /\b(Local|Lokal)\b/i,
  });

  const before = await capturePlaybackSnapshot(page);
  if (!before.isPlaying) {
    const playTrigger = await findFirstVisible(page, [
      '[data-testid="play-pause-btn"]',
      '[data-testid="transport-play-pause"]',
      '[data-testid="play-btn"]',
      '[data-testid^="track-play-"]',
      '[data-testid^="play-track-"]',
      'button[aria-label*="play" i]',
      'button[title*="play" i]',
      (p) => p.getByRole('button', { name: /\b(play|abspielen|wiedergeben)\b/i }),
    ]);

    if (playTrigger) {
      await playTrigger.click();
    }
  }

  // Wait briefly for timer tick so playback position advances past 0:00.
  await page.waitForTimeout(1400);

  let snap = await capturePlaybackSnapshot(page);
  const posSec = parseTimeToSeconds(snap.positionText);

  // If elapsed time is still 0 (or slider at 0), seek forward deterministically to test preservation.
  if ((posSec === null || posSec === 0) && (snap.sliderValue === null || snap.sliderValue === 0)) {
    const seekLoc = await findFirstVisible(page, [
      'input[type="range"][data-testid*="seek" i]',
      'input[type="range"][data-testid*="progress" i]',
      'input[type="range"][aria-label*="seek" i]',
      'input[type="range"][aria-label*="progress" i]',
      'input[type="range"][aria-label*="position" i]',
    ]);
    if (seekLoc) {
      await seekLoc.evaluate((el) => {
        const min = Number(el.min || 0);
        const max = Number(el.max || 100);
        const target = Math.max(min + 1, Math.round(min + (max - min) * 0.25));
        const setter = Object.getOwnPropertyDescriptor(
          window.HTMLInputElement.prototype,
          'value',
        )?.set;
        if (setter) setter.call(el, String(target));
        else el.value = String(target);
        el.dispatchEvent(new Event('input', { bubbles: true }));
        el.dispatchEvent(new Event('change', { bubbles: true }));
      });
      await page.waitForTimeout(300);
      snap = await capturePlaybackSnapshot(page);
    }
  }

  return snap;
}

let browser;
try {
  // -------------------------------------------------------------------------
  // 1. Static SEO & monitoring endpoints
  // -------------------------------------------------------------------------
  const healthRes = await fetch(resolveUrl(baseUrl, 'healthz'));
  const healthBody = (await healthRes.text()).trim();
  reporter.check(
    'GET /healthz returns 200 ok',
    healthRes.status === 200 && healthBody === 'ok',
    `status=${healthRes.status} body=${JSON.stringify(healthBody)}`,
  );

  const statusProbe = await probeStatusEndpoint(baseUrl);
  const statusJson = statusProbe.json;
  reporter.check(
    'GET /api/v1/status (or /status.json) exposes exact provider counts, MIT license, and telemetry=false',
    statusProbe.status === 200 &&
      statusJson?.service === 'zerolog-native-music-player' &&
      statusJson?.status === 'ok' &&
      statusJson?.license === 'MIT' &&
      typeof statusJson?.builtAt === 'string' &&
      statusJson?.providersTotal === 14 &&
      statusJson?.providersNativeReady === 2 &&
      statusJson?.providersSelfHostedReady === 3 &&
      statusJson?.providersExternalOnly === 1 &&
      statusJson?.providersPolicyBlocked === 8 &&
      statusJson?.telemetry === false,
    JSON.stringify(statusJson || statusProbe.body),
  );

  const versionRes = await fetch(resolveUrl(baseUrl, 'version.json'));
  const versionJson = versionRes.ok ? await versionRes.json().catch(() => null) : null;
  reporter.check(
    'GET /version.json returns valid MIT build metadata',
    versionRes.status === 200 &&
      versionJson?.name === 'zerolog-native-music-player' &&
      Boolean(versionJson?.version) &&
      versionJson?.license === 'MIT' &&
      Boolean(versionJson?.builtAt),
    JSON.stringify(versionJson),
  );

  const robotsRes = await fetch(resolveUrl(baseUrl, 'robots.txt'));
  const robotsTxt = await robotsRes.text();
  reporter.check(
    'GET /robots.txt allows crawling and references https://zerolog.ch/music-player/sitemap.xml',
    robotsRes.status === 200 &&
      /Allow:\s*\//i.test(robotsTxt) &&
      robotsTxt.includes('https://zerolog.ch/music-player/sitemap.xml'),
    robotsTxt.trim(),
  );

  const sitemapRes = await fetch(resolveUrl(baseUrl, 'sitemap.xml'));
  const sitemapXml = await sitemapRes.text();
  const expectedSitemapUrls = [
    'https://zerolog.ch/music-player/',
    'https://zerolog.ch/music-player/providers/',
    'https://zerolog.ch/music-player/architecture/',
    'https://zerolog.ch/music-player/downloads/',
  ];
  reporter.check(
    'GET /sitemap.xml lists canonical URLs for /, /providers/, /architecture/, and /downloads/',
    sitemapRes.status === 200 &&
      expectedSitemapUrls.every((u) => sitemapXml.includes(`<loc>${u}</loc>`)),
    sitemapXml.slice(0, 320),
  );

  const notFoundRes = await fetch(resolveUrl(baseUrl, '404.html'));
  const notFoundHtml = await notFoundRes.text();
  const notFoundExternalAsset =
    /<(?:script|link|img)[^>]+(?:src|href)=["']https?:\/\//i.test(
      notFoundHtml.replace(/<link[^>]+rel=["'](?:canonical|alternate)["'][^>]*>/gi, ''),
    );
  reporter.check(
    'GET /404.html is styled with ZeroLog tokens, links back to /music-player/ & /public-good, and has zero external assets',
    notFoundRes.status === 200 &&
      notFoundHtml.includes('noindex') &&
      notFoundHtml.includes('/music-player/') &&
      notFoundHtml.includes('/public-good') &&
      !notFoundExternalAsset,
    `status=${notFoundRes.status} externalAsset=${notFoundExternalAsset}`,
  );

  const staticRouteChecks = [
    { rel: '', expectedCanonical: 'https://zerolog.ch/music-player/' },
    { rel: 'providers/', expectedCanonical: 'https://zerolog.ch/music-player/providers/' },
    { rel: 'architecture/', expectedCanonical: 'https://zerolog.ch/music-player/architecture/' },
    { rel: 'downloads/', expectedCanonical: 'https://zerolog.ch/music-player/downloads/' },
  ];
  const seenTitles = new Set();
  for (const route of staticRouteChecks) {
    const res = await fetch(resolveUrl(baseUrl, route.rel));
    const html = await res.text();
    const titleMatch = html.match(/<title>([\s\S]*?)<\/title>/i);
    const title = titleMatch ? titleMatch[1].trim() : '';
    const hasDesc = /<meta\b[^>]*\bname=["']description["'][^>]*\bcontent=["'][^"']{20,}["']/i.test(html);
    const canonicalMatch = html.match(/<link\b[^>]*\brel=["']canonical["'][^>]*\bhref=["']([^"']+)["']/i);
    const canonical = canonicalMatch ? canonicalMatch[1] : '';
    const hasExternalAssets =
      /<(?:script|link)[^>]+(?:src|href)=["']https?:\/\/(?!zerolog\.ch\/)/i.test(
        html.replace(/<link[^>]+rel=["'](?:canonical|alternate)["'][^>]*>/gi, ''),
      );
    if (title) seenTitles.add(title);
    reporter.check(
      `Static route /${route.rel} returns 200 with route-specific title, description, canonical, and zero third-party assets`,
      res.status === 200 &&
        title.length > 5 &&
        hasDesc &&
        canonical === route.expectedCanonical &&
        !hasExternalAssets,
      `status=${res.status} title=${JSON.stringify(title)} canonical=${canonical} external=${hasExternalAssets}`,
    );
  }
  reporter.check(
    'Clean static routes have distinct SEO <title> values',
    seenTitles.size >= 3,
    `distinctTitles=${seenTitles.size}`,
  );

  // -------------------------------------------------------------------------
  // 2. Functional Deep Suite (Playback + Layouts, Policy Badges, ADR, EQ, A11y)
  // -------------------------------------------------------------------------
  browser = await launchBrowser(chromium);
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const page = await ctx.newPage();
  const monitors = attachPageMonitors(page, originHost);

  await page.goto(baseUrl, { waitUntil: 'networkidle' });

  // 2a. Layout switching during active playback preserves playback state/position/queue
  const libBtn = await findLayoutControl(page, 'Library');
  if (libBtn) await libBtn.click();

  const baseline = await ensureActivePlayback(page);
  const baselineSec = parseTimeToSeconds(baseline.positionText);
  const baselineNumericPos =
    baselineSec !== null ? baselineSec : baseline.sliderValue;

  reporter.check(
    'Active playback starts cleanly on Local provider before layout switching',
    baseline.isPlaying,
    JSON.stringify(baseline),
  );

  for (const targetLayout of ['Discovery', 'Classic', 'Library']) {
    const layoutBtn = await findLayoutControl(page, targetLayout);
    if (!layoutBtn) {
      reporter.check(
        `Layout switch to "${targetLayout}" during active playback preserves state, position, and queue`,
        false,
        `Could not locate layout control for ${targetLayout}`,
      );
      continue;
    }

    await layoutBtn.click();
    await page.waitForTimeout(250);
    const after = await capturePlaybackSnapshot(page);
    const afterSec = parseTimeToSeconds(after.positionText);
    const afterNumericPos = afterSec !== null ? afterSec : after.sliderValue;

    const statePreserved = after.isPlaying === true;
    const trackPreserved =
      !baseline.trackTitle ||
      !after.trackTitle ||
      after.trackTitle === baseline.trackTitle;
    const positionPreserved =
      baselineNumericPos === null ||
      afterNumericPos === null ||
      afterNumericPos >= Math.max(0, baselineNumericPos - 1);
    const notResetToZero =
      baselineNumericPos === null ||
      baselineNumericPos === 0 ||
      (afterNumericPos !== null && afterNumericPos > 0);
    const queuePreserved =
      !baseline.queueSignature ||
      !after.queueSignature ||
      after.queueSignature === baseline.queueSignature;

    reporter.check(
      `Layout switch to "${targetLayout}" during active playback preserves state, position, and queue`,
      statePreserved &&
        trackPreserved &&
        positionPreserved &&
        notResetToZero &&
        queuePreserved,
      `baseline=${JSON.stringify(baseline)} after=${JSON.stringify(after)}`,
    );
  }

  // 2b. EQ disabled notice on non-local providers
  const eqToggle = await findFirstVisible(page, [
    '[data-testid="eq-toggle"]',
    '[data-testid="open-eq"]',
    '[data-testid="tab-eq"]',
    'button[aria-label*="equalizer" i]',
    'button[aria-label*="eq" i]',
    (p) => p.getByRole('button', { name: /\b(eq|equalizer)\b/i }),
    (p) => p.getByRole('tab', { name: /\b(eq|equalizer)\b/i }),
  ]);
  if (eqToggle) {
    await eqToggle.click();
    await page.waitForTimeout(150);
  }

  let nonLocalSwitched = null;
  let eqDisabledResult = { foundNotice: false, slidersDisabled: false, detail: '' };

  for (const provider of NON_LOCAL_SELECTABLE_PROVIDERS) {
    const sel = await selectProvider(page, provider);
    if (!sel.ok) continue;
    nonLocalSwitched = provider.label;
    await page.waitForTimeout(200);

    // Re-open EQ panel if provider switch collapsed or hid it
    const eqTriggerAfter = await findFirstVisible(page, [
      '[data-testid="eq-toggle"]',
      '[data-testid="open-eq"]',
      '[data-testid="tab-eq"]',
      (p) => p.getByRole('button', { name: /\b(eq|equalizer)\b/i }),
    ]);
    const eqPanelVisible = await page.evaluate(() =>
      Boolean(
        document.querySelector(
          '[data-testid="eq-panel"], [data-testid="equalizer-panel"], [data-testid="eq-disabled-notice"]',
        ),
      ),
    );
    if (!eqPanelVisible && eqTriggerAfter) {
      await eqTriggerAfter.click();
      await page.waitForTimeout(150);
    }

    eqDisabledResult = await page.evaluate(() => {
      const noticeEl = document.querySelector(
        '[data-testid="eq-disabled-notice"], [data-testid="dsp-disabled-notice"], [data-testid="eq-policy-notice"]',
      );
      const eqRoot =
        document.querySelector('[data-testid="eq-panel"]') ||
        document.querySelector('[data-testid="equalizer-panel"]') ||
        document.body;
      const bodyText = eqRoot.textContent || '';
      const regexNotice =
        /(?:EQ|Equalizer|DSP)[^.\n]{0,80}(?:disabled|bypassed|unavailable|local[\s-]*only|not\s+available|deaktiviert|umgangen|nur\s+lokal|nicht\s+verfügbar)/i.test(
          bodyText,
        ) ||
        /(?:Bypassed\s+by\s+PolicyGate|Durch\s+PolicyGate\s+umgangen)/i.test(
          bodyText,
        ) ||
        /(?:local[\s-]*only|non-local|policy|streaming)[^.\n]{0,80}(?:EQ|Equalizer|DSP)/i.test(
          bodyText,
        );
      const sliders = Array.from(
        eqRoot.querySelectorAll('input[type="range"]'),
      );
      const slidersDisabled =
        sliders.length > 0 && sliders.every((s) => s.disabled);

      return {
        foundNotice: Boolean(noticeEl) || regexNotice,
        slidersDisabled,
        detail: noticeEl
          ? (noticeEl.textContent || '').trim().slice(0, 140)
          : `regexNotice=${regexNotice} sliders=${sliders.length} disabled=${slidersDisabled}`,
      };
    });

    if (eqDisabledResult.foundNotice) {
      break;
    }
  }

  reporter.check(
    `EQ disabled / DSP bypass notice is shown on non-local provider (${nonLocalSwitched || 'none selected'})`,
    Boolean(nonLocalSwitched) && eqDisabledResult.foundNotice,
    JSON.stringify(eqDisabledResult),
  );

  // 2c. Provider Policy Badges (honest BLOCKED / Requires Approval markers on all 8 policy-gated platforms)
  const providersNav = await findFirstVisible(page, [
    '[data-testid="nav-providers"]',
    '[data-testid="tab-providers"]',
    'nav a[href*="providers"]',
    (p) => p.getByRole('tab', { name: /\b(providers|anbieter)\b/i }),
    (p) => p.getByRole('link', { name: /\b(providers|anbieter)\b/i }),
    (p) => p.getByRole('button', { name: /\b(providers|anbieter|provider matrix)\b/i }),
  ]);
  if (providersNav) {
    await providersNav.click();
    await page.waitForTimeout(300);
  }

  // If the 8 blocked providers aren't visible in the current SPA view, navigate directly to /providers/.
  const hasProviderMatrixHere = await page.evaluate(() => {
    const txt = document.body.textContent || '';
    return /YouTube\s*Music/i.test(txt) && /Qobuz/i.test(txt) && /SoundCloud/i.test(txt);
  });
  if (!hasProviderMatrixHere) {
    await page.goto(resolveUrl(baseUrl, 'providers/'), { waitUntil: 'networkidle' });
  }

  for (const bp of BLOCKED_PROVIDERS) {
    const badgeCheck = await page.evaluate(
      ({ id, regexSource, regexFlags }) => {
        const nameRe = new RegExp(regexSource, regexFlags);
        const blockedRe =
          /\b(BLOCKED|POLICY[\s_-]*BLOCKED|BLOCKED\s*\/\s*ROADMAP|REQUIRES[\s_-]*APPROVAL|BLOCKIERT|FREIGABE\s+ERFORDERLICH)\b/i;

        // 1. Direct testid/data-provider lookup
        const directEl =
          document.querySelector(`[data-testid="provider-card-${id}"]`) ||
          document.querySelector(`[data-testid="provider-row-${id}"]`) ||
          document.querySelector(`[data-testid="provider-${id}"]`) ||
          document.querySelector(`[data-provider-id="${id}"]`) ||
          document.querySelector(`[data-provider="${id}"]`);

        if (directEl) {
          const text = (directEl.textContent || '').trim();
          const statusAttr =
            directEl.getAttribute('data-policy-status') ||
            directEl.getAttribute('data-gate-status') ||
            directEl.getAttribute('data-status') ||
            '';
          if (blockedRe.test(text) || blockedRe.test(statusAttr)) {
            return { ok: true, snippet: text.slice(0, 140) };
          }
        }

        // 2. Semantic container scan (tr, article, li, section, card divs)
        const containers = Array.from(
          document.querySelectorAll('tr, article, li, [class*="card" i], [class*="row" i], div'),
        );
        // Sort smallest text first so we inspect the tightest card/row around the provider name.
        const matching = containers
          .filter((el) => {
            const t = (el.textContent || '').trim();
            return t.length > 0 && t.length < 900 && nameRe.test(t);
          })
          .sort((a, b) => (a.textContent || '').length - (b.textContent || '').length);

        for (const el of matching.slice(0, 10)) {
          const t = (el.textContent || '').trim();
          if (blockedRe.test(t)) {
            return { ok: true, snippet: t.slice(0, 140) };
          }
        }

        return {
          ok: false,
          snippet: matching[0] ? (matching[0].textContent || '').trim().slice(0, 140) : 'provider not found on page',
        };
      },
      { id: bp.id, regexSource: bp.pattern.source, regexFlags: bp.pattern.flags },
    );

    reporter.check(
      `Provider policy badge shows honest BLOCKED marker for ${bp.label}`,
      badgeCheck.ok,
      badgeCheck.snippet,
    );
  }

  // 2d. ADR drawer opening
  let adrTrigger = await findFirstVisible(page, [
    '[data-testid^="adr-trigger"]',
    '[data-testid^="open-adr"]',
    '[data-testid^="adr-btn"]',
    '[data-testid*="adr-button"]',
    'button:has-text("ADR-")',
    (p) => p.getByRole('button', { name: /ADR-\d+|Read ADR|View ADR|ADR öffnen/i }),
  ]);

  if (!adrTrigger) {
    // Try Architecture view / route if ADR buttons live there.
    const archNav = await findFirstVisible(page, [
      '[data-testid="nav-architecture"]',
      '[data-testid="tab-architecture"]',
      'nav a[href*="architecture"]',
      (p) => p.getByRole('link', { name: /\b(architecture|architektur|adr)\b/i }),
      (p) => p.getByRole('button', { name: /\b(architecture|architektur|adr)\b/i }),
    ]);
    if (archNav) {
      await archNav.click();
      await page.waitForTimeout(300);
    } else {
      await page.goto(resolveUrl(baseUrl, 'architecture/'), { waitUntil: 'networkidle' });
    }

    adrTrigger = await findFirstVisible(page, [
      '[data-testid^="adr-trigger"]',
      '[data-testid^="open-adr"]',
      '[data-testid^="adr-btn"]',
      '[data-testid*="adr-button"]',
      'button:has-text("ADR-")',
      (p) => p.getByRole('button', { name: /ADR-\d+|Read ADR|View ADR|ADR öffnen/i }),
    ]);
  }

  reporter.check('ADR drawer trigger control is available', Boolean(adrTrigger));

  if (adrTrigger) {
    await adrTrigger.click();
    await page.waitForTimeout(250);

    const drawerState = await page.evaluate(() => {
      const drawer =
        document.querySelector('[data-testid="adr-drawer"]') ||
        document.querySelector('[data-testid="adr-modal"]') ||
        document.querySelector('[data-testid="adr-panel"]') ||
        document.querySelector('[role="dialog"]') ||
        document.querySelector('[aria-modal="true"]');
      if (!drawer) return { open: false, textLen: 0, hasAdrId: false, snippet: '' };
      const style = window.getComputedStyle(drawer);
      const visible =
        style.display !== 'none' &&
        style.visibility !== 'hidden' &&
        drawer.getBoundingClientRect().width > 0 &&
        drawer.getBoundingClientRect().height > 0;
      const text = (drawer.textContent || '').trim();
      return {
        open: visible,
        textLen: text.length,
        hasAdrId: /ADR-\d+/i.test(text),
        snippet: text.slice(0, 140),
      };
    });

    reporter.check(
      'ADR drawer opens visibly with ADR identifier and decision rationale',
      drawerState.open && drawerState.hasAdrId && drawerState.textLen > 60,
      JSON.stringify(drawerState),
    );

    // Dismiss ADR drawer cleanly
    const closeBtn = await findFirstVisible(page, [
      '[data-testid="adr-drawer-close"]',
      '[data-testid="adr-close"]',
      '[role="dialog"] button[aria-label*="close" i]',
      '[role="dialog"] button[aria-label*="schliessen" i]',
      '[data-testid="adr-drawer"] button[aria-label*="close" i]',
      '[role="dialog"] button:has-text("Close")',
      '[role="dialog"] button:has-text("Schliessen")',
    ]);
    if (closeBtn) {
      await closeBtn.click();
    } else {
      await page.keyboard.press('Escape');
    }
    await page.waitForTimeout(200);
  }

  // 2e. Keyboard focus & accessibility landmarks on root route
  await page.goto(baseUrl, { waitUntil: 'networkidle' });

  const a11yLandmarks = await page.evaluate(() => {
    const buttons = Array.from(document.querySelectorAll('button'));
    const unlabeledButtons = buttons
      .filter((btn) => {
        const text = (btn.textContent || '').trim();
        const ariaLabel = (btn.getAttribute('aria-label') || '').trim();
        const ariaLabelledBy = (btn.getAttribute('aria-labelledby') || '').trim();
        const title = (btn.getAttribute('title') || '').trim();
        return !text && !ariaLabel && !ariaLabelledBy && !title;
      })
      .map((btn) => btn.outerHTML.slice(0, 100));

    return {
      hasHeader: Boolean(document.querySelector('header, [role="banner"]')),
      hasNav: Boolean(document.querySelector('nav, [role="navigation"]')),
      hasMain: Boolean(document.querySelector('main, [role="main"]')),
      hasFooter: Boolean(document.querySelector('footer, [role="contentinfo"]')),
      hasH1: Boolean(document.querySelector('h1')),
      buttonCount: buttons.length,
      unlabeledButtons,
    };
  });

  reporter.check(
    'Page exposes semantic accessibility landmarks (header, nav, main, footer, h1)',
    a11yLandmarks.hasHeader &&
      a11yLandmarks.hasNav &&
      a11yLandmarks.hasMain &&
      a11yLandmarks.hasFooter &&
      a11yLandmarks.hasH1,
    JSON.stringify(a11yLandmarks),
  );
  reporter.check(
    'All interactive buttons have accessible names',
    a11yLandmarks.buttonCount > 0 && a11yLandmarks.unlabeledButtons.length === 0,
    a11yLandmarks.unlabeledButtons.join(' | '),
  );

  // Keyboard Tab traversal across multiple interactive elements
  const focusedElements = [];
  for (let i = 0; i < 6; i++) {
    await page.keyboard.press('Tab');
    const info = await page.evaluate(() => {
      const el = document.activeElement;
      if (!el || el === document.body) return null;
      return `${el.tagName}:${(el.getAttribute('aria-label') || el.textContent || '').trim().slice(0, 30)}`;
    });
    if (info) focusedElements.push(info);
  }
  const uniqueFocused = new Set(focusedElements);
  reporter.check(
    'Keyboard Tab navigation moves focus across multiple interactive elements',
    uniqueFocused.size >= 3,
    `focused=${Array.from(uniqueFocused).join(', ')}`,
  );

  // Swiss German localization typography check
  const langToggle = await findLanguageToggle(page);
  if (langToggle) {
    const initialLang = await page.evaluate(
      () => (document.documentElement.lang || '').toLowerCase(),
    );
    if (!initialLang.startsWith('de')) {
      await langToggle.click();
      await page.waitForTimeout(150);
    }
    const deBody = await page.evaluate(() => document.body.textContent || '');
    const badAscii = ['verfuegbar', 'ueber', 'auswaehlen', 'pruefen', 'Kompatibilitaet'];
    const foundBad = badAscii.filter((w) => deBody.includes(w));
    reporter.check(
      'DE-CH localization uses Swiss German spelling (zero ß, zero ASCII umlaut workarounds)',
      !deBody.includes('ß') && foundBad.length === 0,
      `hasSharpS=${deBody.includes('ß')} badAscii=${foundBad.join(',')}`,
    );
  }

  reporter.check(
    'Zero external network requests across full functional deep session',
    monitors.externalRequests.length === 0,
    monitors.externalRequests.join(' | '),
  );
  reporter.check(
    'Zero console errors across full functional deep session',
    monitors.consoleErrors.length === 0,
    monitors.consoleErrors.join(' | '),
  );
  reporter.check(
    'Zero uncaught page errors across full functional deep session',
    monitors.pageErrors.length === 0,
    monitors.pageErrors.join(' | '),
  );

  await ctx.close();

  // -------------------------------------------------------------------------
  // 3. Responsive Viewports (1440x900, 768x1024, 390x844, 320x568) x Dark/Light
  // -------------------------------------------------------------------------
  const viewports = [
    { name: 'desktop-1440x900', width: 1440, height: 900 },
    { name: 'tablet-768x1024', width: 768, height: 1024 },
    { name: 'mobile-390x844', width: 390, height: 844 },
    { name: 'mobile-small-320x568', width: 320, height: 568 },
  ];

  for (const vp of viewports) {
    for (const theme of ['dark', 'light']) {
      const vpCtx = await browser.newContext({
        viewport: { width: vp.width, height: vp.height },
      });
      const vpPage = await vpCtx.newPage();
      const vpMonitors = attachPageMonitors(vpPage, originHost);

      await vpPage.addInitScript((t) => {
        window.localStorage.setItem('zl-theme', t);
        window.localStorage.setItem('zl_nmp_theme', t);
      }, theme);

      await vpPage.goto(baseUrl, { waitUntil: 'networkidle' });

      const metrics = await vpPage.evaluate(() => {
        const cs = getComputedStyle(document.documentElement);
        const brokenImgs = Array.from(document.images)
          .filter((img) => !img.complete || img.naturalWidth === 0)
          .map((img) => img.getAttribute('src'));
        return {
          isDark:
            document.documentElement.classList.contains('dark') ||
            document.documentElement.getAttribute('data-theme') === 'dark',
          bg: cs.getPropertyValue('--bg').trim().toLowerCase(),
          card: cs.getPropertyValue('--card').trim().toLowerCase(),
          border: cs.getPropertyValue('--border').trim().toLowerCase(),
          accent: cs.getPropertyValue('--accent').trim().toLowerCase(),
          scrollWidth: document.documentElement.scrollWidth,
          innerWidth: window.innerWidth,
          overflowX: document.documentElement.scrollWidth > window.innerWidth + 1,
          brokenImgs,
        };
      });

      reporter.check(
        `${vp.name} [${theme}] has zero horizontal overflow`,
        !metrics.overflowX,
        `scrollWidth=${metrics.scrollWidth} innerWidth=${metrics.innerWidth}`,
      );

      if (theme === 'dark') {
        reporter.check(
          `${vp.name} [dark] applies ZeroLog dark design tokens`,
          metrics.isDark &&
            metrics.bg === '#0d0d10' &&
            metrics.card === '#141417' &&
            metrics.border === '#303036' &&
            metrics.accent === '#633bff',
          JSON.stringify(metrics),
        );
      } else {
        reporter.check(
          `${vp.name} [light] applies ZeroLog light design tokens`,
          !metrics.isDark &&
            (metrics.bg === '#ffffff' || metrics.bg === '#fff') &&
            metrics.card === '#fafafa' &&
            metrics.border === '#e4e4e7' &&
            metrics.accent === '#633bff',
          JSON.stringify(metrics),
        );
      }

      reporter.check(
        `${vp.name} [${theme}] renders zero broken images, zero external requests, and zero console/page errors`,
        metrics.brokenImgs.length === 0 &&
          vpMonitors.externalRequests.length === 0 &&
          vpMonitors.consoleErrors.length === 0 &&
          vpMonitors.pageErrors.length === 0,
        JSON.stringify({
          brokenImgs: metrics.brokenImgs,
          external: vpMonitors.externalRequests,
          consoleErrors: vpMonitors.consoleErrors,
          pageErrors: vpMonitors.pageErrors,
        }),
      );

      await vpCtx.close();
    }
  }
} finally {
  if (browser) await browser.close();
  if (server) server.close();
}

const { failed } = reporter.summary();
process.exit(failed > 0 ? 1 : 0);
