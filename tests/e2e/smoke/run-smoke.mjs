#!/usr/bin/env node
/**
 * Smoke E2E Suite (< 2 minutes) — ZeroLog Native Music Player (MIT)
 *
 * Verifies:
 * - GET /healthz
 * - GET /api/v1/status (or /status.json)
 * - Page load & primary heading
 * - Light / Dark theme toggle
 * - EN / DE-CH language toggle
 * - All 3 layouts (Library, Discovery, Classic)
 * - Provider selector interaction
 * - Zero external network requests (zero-telemetry / privacy proof)
 * - Zero browser console errors and uncaught page errors
 */
import {
  attachPageMonitors,
  createReporter,
  findLanguageToggle,
  findLayoutControl,
  findProviderSelector,
  findThemeToggle,
  getThemeState,
  launchBrowser,
  loadPlaywright,
  probeStatusEndpoint,
  resolveTargetBaseUrl,
  resolveUrl,
  selectProvider,
} from '../_shared.mjs';

const reporter = createReporter('smoke');
const { chromium } = loadPlaywright();

const { baseUrl, server } = await resolveTargetBaseUrl();
const originHost = new URL(baseUrl).host;

console.log(`Running smoke E2E suite against: ${baseUrl}\n`);

let browser;
try {
  // 1. /healthz probe
  const healthUrl = resolveUrl(baseUrl, 'healthz');
  const healthRes = await fetch(healthUrl);
  const healthText = (await healthRes.text()).trim();
  reporter.check(
    'GET /healthz returns 200 ok',
    healthRes.status === 200 && healthText === 'ok',
    `url=${healthUrl} status=${healthRes.status} body=${JSON.stringify(healthText)}`,
  );

  // 2. /api/v1/status (or /status.json) probe
  const statusProbe = await probeStatusEndpoint(baseUrl);
  const s = statusProbe.json;
  reporter.check(
    'GET /api/v1/status (or /status.json) returns valid ZeroLog Native Music Player status payload',
    statusProbe.status === 200 &&
      s?.service === 'zerolog-native-music-player' &&
      s?.status === 'ok' &&
      s?.license === 'MIT' &&
      s?.telemetry === false &&
      s?.providersTotal === 14 &&
      s?.providersNativeReady === 2 &&
      s?.providersSelfHostedReady === 3 &&
      s?.providersExternalOnly === 1 &&
      s?.providersPolicyBlocked === 8,
    `url=${statusProbe.url} status=${statusProbe.status} payload=${JSON.stringify(s || statusProbe.body)}`,
  );

  // 3. Browser launch & page load
  browser = await launchBrowser(chromium);
  const context = await browser.newContext({
    viewport: { width: 1440, height: 900 },
    colorScheme: 'light',
  });
  const page = await context.newPage();
  const monitors = attachPageMonitors(page, originHost);

  const navRes = await page.goto(baseUrl, { waitUntil: 'networkidle' });
  reporter.check(
    'Main page loads with HTTP 200',
    Boolean(navRes && navRes.status() === 200),
    `status=${navRes?.status()}`,
  );

  const pageMeta = await page.evaluate(() => {
    const h1 = document.querySelector('h1');
    const root = document.getElementById('root') || document.body;
    return {
      title: document.title.trim(),
      h1Text: (h1?.textContent || '').trim(),
      bodyLen: (root?.textContent || '').trim().length,
    };
  });
  reporter.check(
    'Home page renders non-empty title, H1 heading, and application content',
    pageMeta.title.length > 0 &&
      pageMeta.h1Text.length > 3 &&
      pageMeta.bodyLen > 100,
    JSON.stringify(pageMeta),
  );

  // 4. Light / Dark theme toggle (supports both 2-state toggle and 3-state system/dark/light cycle)
  const initialTheme = await getThemeState(page);
  const themeToggle = await findThemeToggle(page);
  reporter.check(
    'Light/Dark theme toggle button is visible',
    Boolean(themeToggle),
  );

  if (themeToggle) {
    const seenThemes = new Set([initialTheme.dataTheme]);
    for (let step = 0; step < 3; step++) {
      await themeToggle.click();
      const next = await getThemeState(page);
      seenThemes.add(next.dataTheme);
      if (seenThemes.has('dark') && seenThemes.has('light')) break;
    }
    reporter.check(
      'Theme toggle switches between Dark and Light mode',
      seenThemes.has('dark') && seenThemes.has('light'),
      `initial=${initialTheme.dataTheme} observed=${Array.from(seenThemes).join(',')}`,
    );

    // Click until returning to initial resolved theme (max 3 clicks for 3-state cycle).
    let restoredTheme = await getThemeState(page);
    for (let step = 0; step < 3 && restoredTheme.isDark !== initialTheme.isDark; step++) {
      await themeToggle.click();
      restoredTheme = await getThemeState(page);
    }
    reporter.check(
      'Theme toggle restores original theme cleanly',
      restoredTheme.isDark === initialTheme.isDark,
      `initial=${initialTheme.dataTheme} restored=${restoredTheme.dataTheme}`,
    );
  }

  // 5. EN / DE-CH language toggle
  const langBefore = await page.evaluate(() => ({
    lang: (document.documentElement.lang || '').toLowerCase(),
    sampleText: (document.body.textContent || '').slice(0, 500),
  }));
  const langToggle = await findLanguageToggle(page);
  reporter.check(
    'EN / DE-CH language toggle button is visible',
    Boolean(langToggle),
  );

  if (langToggle) {
    await langToggle.click();
    const langAfter = await page.evaluate(() => ({
      lang: (document.documentElement.lang || '').toLowerCase(),
      sampleText: (document.body.textContent || '').slice(0, 500),
      fullText: document.body.textContent || '',
    }));
    const langChanged =
      langAfter.lang !== langBefore.lang ||
      langAfter.sampleText !== langBefore.sampleText;
    const switchedToDe =
      langAfter.lang.startsWith('de') ||
      /\b(Bibliothek|Entdecken|Klassisch|Anbieter|Wiedergabe|Datenschutz|Einstellungen)\b/i.test(
        langAfter.fullText,
      );
    reporter.check(
      'Language toggle switches between EN and DE-CH',
      langChanged && (switchedToDe || langBefore.lang.startsWith('de')),
      `before=${langBefore.lang} after=${langAfter.lang}`,
    );

    if (langAfter.lang.startsWith('de') || switchedToDe) {
      reporter.check(
        'DE-CH copy uses Swiss German spelling (zero sharp-s ß)',
        !langAfter.fullText.includes('ß'),
      );
    }

    // Restore original language so subsequent layout/provider checks start cleanly.
    await langToggle.click();
    const langRestored = await page.evaluate(
      () => (document.documentElement.lang || '').toLowerCase(),
    );
    reporter.check(
      'Language toggle restores initial locale',
      langRestored === langBefore.lang || langBefore.lang === '',
      `before=${langBefore.lang} restored=${langRestored}`,
    );
  }

  // 6. All 3 layouts (Library, Discovery, Classic)
  const layouts = ['Library', 'Discovery', 'Classic'];
  for (const layoutName of layouts) {
    const control = await findLayoutControl(page, layoutName);
    let activated = false;
    let detail = 'control not found';

    if (control) {
      await control.click();
      activated = await page.evaluate(
        ({ name }) => {
          const lower = name.toLowerCase();
          const activeByAttr = Boolean(
            document.querySelector(
              `[data-active-layout="${lower}"], [data-layout-mode="${lower}"], [data-layout="${lower}"][data-active="true"], [data-layout="${lower}"][aria-pressed="true"], [data-layout="${lower}"][aria-selected="true"]`,
            ),
          );
          if (activeByAttr) return true;
          const activeBtn = Array.from(
            document.querySelectorAll('button, [role="tab"], [role="radio"]'),
          ).find((el) => {
            const text = (el.textContent || '').trim().toLowerCase();
            if (!text.includes(lower)) return false;
            return (
              el.getAttribute('aria-pressed') === 'true' ||
              el.getAttribute('aria-selected') === 'true' ||
              el.getAttribute('aria-checked') === 'true' ||
              el.getAttribute('data-active') === 'true' ||
              el.getAttribute('data-state') === 'active' ||
              el.className.toLowerCase().includes('active')
            );
          });
          return Boolean(activeBtn);
        },
        { name: layoutName },
      );
      detail = activated ? `layout=${layoutName}` : `clicked ${layoutName} but no active state detected`;
    }

    reporter.check(
      `Layout "${layoutName}" is selectable and activates cleanly`,
      Boolean(control) && activated,
      detail,
    );
  }

  // Return to Library layout for provider selector smoke check.
  const libraryBtn = await findLayoutControl(page, 'Library');
  if (libraryBtn) await libraryBtn.click();

  // 7. Provider selector
  const providerSelector = await findProviderSelector(page);
  reporter.check(
    'Provider selector control is present and visible',
    Boolean(providerSelector),
    providerSelector ? `kind=${providerSelector.kind}` : 'missing',
  );

  const selectSubsonic = await selectProvider(page, {
    id: 'subsonic',
    label: 'Subsonic',
    pattern: /Subsonic/i,
  });
  const selectRadio = selectSubsonic.ok
    ? selectSubsonic
    : await selectProvider(page, {
        id: 'radio',
        label: 'Internet Radio',
        pattern: /Radio/i,
      });
  const selectLocal = await selectProvider(page, {
    id: 'local',
    label: 'Local',
    pattern: /\b(Local|Lokal)\b/i,
  });
  reporter.check(
    'Provider selector switches between providers cleanly',
    selectRadio.ok && selectLocal.ok,
    `nonLocal=${JSON.stringify(selectRadio)} local=${JSON.stringify(selectLocal)}`,
  );

  // 8. Zero external network requests (zero-telemetry / privacy assertion)
  reporter.check(
    'Zero external network requests (zero-telemetry / privacy guarantee)',
    monitors.externalRequests.length === 0,
    monitors.externalRequests.join(' | '),
  );

  // 9. Zero console & uncaught page errors
  reporter.check(
    'Zero browser console errors',
    monitors.consoleErrors.length === 0,
    monitors.consoleErrors.join(' | '),
  );
  reporter.check(
    'Zero uncaught page errors',
    monitors.pageErrors.length === 0,
    monitors.pageErrors.join(' | '),
  );

  await context.close();
} finally {
  if (browser) await browser.close();
  if (server) server.close();
}

const { failed } = reporter.summary();
process.exit(failed > 0 ? 1 : 0);
