import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
export const PROJECT_ROOT = path.resolve(__dirname, '../..');
export const WEB_DIR = path.join(PROJECT_ROOT, 'web');
export const DIST_DIR = path.join(WEB_DIR, 'dist');
export const DEFAULT_BASE_URL = 'http://127.0.0.1:4173/music-player/';

export const STRICT_CSP = [
  "default-src 'none'",
  "script-src 'self'",
  "worker-src 'self'",
  "connect-src 'self'",
  "style-src 'self'",
  "img-src 'self' data: blob:",
  "media-src 'self' data: blob:",
  "font-src 'self'",
  "manifest-src 'self'",
  "base-uri 'none'",
  "form-action 'none'",
  "frame-ancestors 'none'",
].join('; ');

export const BLOCKED_PROVIDERS = [
  { id: 'youtube', label: 'YouTube Music', pattern: /YouTube\s*Music/i },
  { id: 'spotify', label: 'Spotify', pattern: /\bSpotify\b/i },
  { id: 'apple', label: 'Apple Music', pattern: /Apple(?:\s*Music)?/i },
  { id: 'tidal', label: 'TIDAL', pattern: /\bTIDAL\b/i },
  { id: 'deezer', label: 'Deezer', pattern: /\bDeezer\b/i },
  { id: 'qobuz', label: 'Qobuz', pattern: /\bQobuz\b/i },
  { id: 'amazon', label: 'Amazon Music', pattern: /Amazon(?:\s*Music)?/i },
  { id: 'soundcloud', label: 'SoundCloud', pattern: /SoundCloud/i },
];

export const NON_LOCAL_SELECTABLE_PROVIDERS = [
  { id: 'spotify', label: 'Spotify', pattern: /\bSpotify\b/i },
  { id: 'youtube', label: 'YouTube Music', pattern: /YouTube\s*Music/i },
  { id: 'bandcamp', label: 'Bandcamp', pattern: /Bandcamp/i },
  { id: 'apple', label: 'Apple Music', pattern: /Apple(?:\s*Music)?/i },
  { id: 'tidal', label: 'TIDAL', pattern: /\bTIDAL\b/i },
  { id: 'subsonic', label: 'OpenSubsonic / Navidrome', pattern: /Subsonic|Navidrome/i },
  { id: 'jellyfin', label: 'Jellyfin', pattern: /Jellyfin/i },
  { id: 'plex', label: 'Plex', pattern: /\bPlex\b/i },
  { id: 'radio', label: 'Internet Radio', pattern: /Radio/i },
];

const MIME = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'application/javascript; charset=utf-8',
  '.mjs': 'application/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.webmanifest': 'application/manifest+json; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.webp': 'image/webp',
  '.ico': 'image/x-icon',
  '.woff2': 'font/woff2',
  '.woff': 'font/woff',
  '.wasm': 'application/wasm',
  '.xml': 'application/xml; charset=utf-8',
  '.txt': 'text/plain; charset=utf-8',
  '.mp3': 'audio/mpeg',
  '.ogg': 'audio/ogg',
  '.wav': 'audio/wav',
  '.flac': 'audio/flac',
};

export function normalizeBaseUrl(rawUrl) {
  const trimmed = String(rawUrl || '').trim();
  if (!trimmed) return DEFAULT_BASE_URL;
  return `${trimmed.replace(/\/+$/, '')}/`;
}

export function resolveUrl(baseUrl, relPath = '') {
  const normalized = normalizeBaseUrl(baseUrl);
  const cleanRel = String(relPath || '').replace(/^\/+/, '');
  return `${normalized}${cleanRel}`;
}

export function loadPlaywright() {
  const req = createRequire(import.meta.url);
  const candidates = [
    'playwright',
    path.resolve(PROJECT_ROOT, 'tests/e2e/node_modules/playwright'),
    path.resolve(PROJECT_ROOT, 'web/node_modules/playwright'),
    path.resolve(PROJECT_ROOT, '../../node_modules/playwright'),
    '/home/jarvis/arbeit/JOB-2026-00239/repo/zerolog/node_modules/playwright',
  ];
  for (const candidate of candidates) {
    try {
      return req(candidate);
    } catch {
      // Try next candidate.
    }
  }
  throw new Error('Could not locate playwright module.');
}

export async function launchBrowser(chromium) {
  const home = process.env.HOME || '';
  const libDirs = [
    path.join(home, '.local/pw-libs/usr/lib/x86_64-linux-gnu'),
    path.join(home, '.local/pw-libs/root/usr/lib/x86_64-linux-gnu'),
  ].filter((d) => d && fs.existsSync(d));

  const env = { ...process.env };
  if (libDirs.length > 0) {
    env.LD_LIBRARY_PATH = [...libDirs, env.LD_LIBRARY_PATH]
      .filter(Boolean)
      .join(':');
  }
  const fontConf = path.join(home, '.local/pw-libs/fonts.conf');
  if (!env.FONTCONFIG_FILE && fs.existsSync(fontConf)) {
    env.FONTCONFIG_FILE = fontConf;
  }

  let executablePath =
    process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH || undefined;
  if (!executablePath) {
    const defaultExec = chromium.executablePath();
    if (!defaultExec || !fs.existsSync(defaultExec)) {
      const cacheDir = path.join(home, '.cache', 'ms-playwright');
      if (fs.existsSync(cacheDir)) {
        const entries = fs.readdirSync(cacheDir).sort().reverse();
        for (const prefix of ['chromium_headless_shell-', 'chromium-']) {
          for (const entry of entries) {
            if (!entry.startsWith(prefix)) continue;
            const candidates = [
              path.join(
                cacheDir,
                entry,
                'chrome-headless-shell-linux64',
                'chrome-headless-shell',
              ),
              path.join(
                cacheDir,
                entry,
                'chrome-headless-shell-linux',
                'chrome-headless-shell',
              ),
              path.join(cacheDir, entry, 'chrome-linux64', 'chrome'),
              path.join(cacheDir, entry, 'chrome-linux', 'chrome'),
            ];
            const found = candidates.find((p) => fs.existsSync(p));
            if (found) {
              executablePath = found;
              break;
            }
          }
          if (executablePath) break;
        }
      }
    }
  }

  return chromium.launch({
    headless: true,
    executablePath,
    args: [
      '--no-sandbox',
      '--disable-gpu',
      '--disable-dev-shm-usage',
      '--autoplay-policy=no-user-gesture-required',
    ],
    env,
  });
}

export async function startStaticServer(
  distDir = DIST_DIR,
  mountPath = '/music-player',
) {
  if (!fs.existsSync(path.join(distDir, 'index.html'))) {
    throw new Error(
      `Built dist directory not found at ${distDir}. Run web build first.`,
    );
  }

  const normalizedMount = `/${mountPath.replace(/^\/+|\/+$/g, '')}`;
  const resolvedDist = path.resolve(distDir);

  const server = http.createServer((req, res) => {
    const rawUrl = (req.url || '/').split('?')[0];
    let cleanPath = '/';
    try {
      cleanPath = decodeURIComponent(rawUrl);
    } catch {
      res.writeHead(400, { 'Content-Type': 'text/plain; charset=utf-8' });
      res.end('Bad Request');
      return;
    }

    res.setHeader('Content-Security-Policy', STRICT_CSP);
    res.setHeader('X-Content-Type-Options', 'nosniff');
    res.setHeader('X-Frame-Options', 'DENY');
    res.setHeader('Referrer-Policy', 'no-referrer');
    res.setHeader(
      'Permissions-Policy',
      'geolocation=(), microphone=(), camera=(), payment=()',
    );
    res.setHeader('Cross-Origin-Opener-Policy', 'same-origin');
    res.setHeader('Cross-Origin-Resource-Policy', 'same-origin');

    // Strip /music-player prefix when mounted under sub-path.
    let subPath = cleanPath;
    if (cleanPath === normalizedMount) {
      subPath = '/';
    } else if (cleanPath.startsWith(`${normalizedMount}/`)) {
      subPath = cleanPath.slice(normalizedMount.length);
    }

    if (subPath === '/healthz') {
      const healthFile = path.join(resolvedDist, 'healthz');
      const body = fs.existsSync(healthFile)
        ? fs.readFileSync(healthFile, 'utf8')
        : 'ok\n';
      res.writeHead(200, {
        'Content-Type': 'text/plain; charset=utf-8',
        'Cache-Control': 'no-store',
      });
      res.end(body);
      return;
    }

    if (subPath === '/api/v1/status' || subPath === '/status.json') {
      const candidates = [
        path.join(resolvedDist, 'api', 'v1', 'status'),
        path.join(resolvedDist, 'status.json'),
      ];
      const found = candidates.find((p) => fs.existsSync(p));
      if (found) {
        res.writeHead(200, {
          'Content-Type': 'application/json; charset=utf-8',
          'Cache-Control': 'no-store',
        });
        fs.createReadStream(found).pipe(res);
        return;
      }
      res.writeHead(404, { 'Content-Type': 'application/json; charset=utf-8' });
      res.end(JSON.stringify({ error: 'status not found' }));
      return;
    }

    const rel = subPath.replace(/^\/+/, '');
    const resolved = path.resolve(resolvedDist, rel);
    if (
      resolved !== resolvedDist &&
      !resolved.startsWith(`${resolvedDist}${path.sep}`)
    ) {
      res.writeHead(403, { 'Content-Type': 'text/plain; charset=utf-8' });
      res.end('Forbidden');
      return;
    }

    let filePath = resolved;
    if (fs.existsSync(filePath) && fs.statSync(filePath).isDirectory()) {
      filePath = path.join(filePath, 'index.html');
    }

    if (!fs.existsSync(filePath)) {
      if (path.extname(rel)) {
        res.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8' });
        res.end('Not Found');
        return;
      }
      filePath = path.join(resolvedDist, 'index.html');
    }

    const ext = path.extname(filePath).toLowerCase();
    const ct = MIME[ext] || 'application/octet-stream';
    res.writeHead(200, { 'Content-Type': ct });
    fs.createReadStream(filePath).pipe(res);
  });

  await new Promise((resolveListen) =>
    server.listen(0, '127.0.0.1', resolveListen),
  );
  const addr = server.address();
  const baseUrl = `http://127.0.0.1:${addr.port}${normalizedMount}/`;
  return { server, baseUrl };
}

async function isReachable(url, timeoutMs = 1200) {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  try {
    const res = await fetch(url, { method: 'GET', signal: controller.signal });
    return res.status < 500;
  } catch {
    return false;
  } finally {
    clearTimeout(timer);
  }
}

export async function resolveTargetBaseUrl() {
  const explicit = (process.env.BASE_URL || process.env.TARGET_URL || '').trim();
  if (explicit) {
    return { baseUrl: normalizeBaseUrl(explicit), server: null };
  }

  if (await isReachable(DEFAULT_BASE_URL)) {
    return { baseUrl: DEFAULT_BASE_URL, server: null };
  }

  if (fs.existsSync(path.join(DIST_DIR, 'index.html'))) {
    const started = await startStaticServer(DIST_DIR);
    return { baseUrl: started.baseUrl, server: started.server };
  }

  throw new Error(
    `Target ${DEFAULT_BASE_URL} is not reachable and ${DIST_DIR}/index.html does not exist. ` +
      `Start the preview server, set BASE_URL, or run the web build first.`,
  );
}

export async function probeStatusEndpoint(baseUrl) {
  const endpoints = [
    resolveUrl(baseUrl, 'api/v1/status'),
    resolveUrl(baseUrl, 'status.json'),
  ];
  let lastResult = { url: endpoints[0], status: 0, json: null, body: '' };

  for (const url of endpoints) {
    try {
      const res = await fetch(url);
      const body = await res.text();
      if (res.status === 200) {
        try {
          const json = JSON.parse(body);
          if (json && typeof json === 'object' && json.service) {
            return { url, status: res.status, json, body };
          }
        } catch {
          // Non-JSON response (e.g. SPA HTML fallback); try next candidate.
        }
      }
      lastResult = { url, status: res.status, json: null, body: body.slice(0, 200) };
    } catch (err) {
      lastResult = { url, status: 0, json: null, body: String(err) };
    }
  }
  return lastResult;
}

export function createReporter(suiteName) {
  let passed = 0;
  let failed = 0;
  const errors = [];

  return {
    check(label, cond, detail = '') {
      if (cond) {
        passed++;
        console.log(`PASS  [${suiteName}] ${label}`);
      } else {
        failed++;
        const msg = `${label}${detail ? ` — ${detail}` : ''}`;
        errors.push(msg);
        console.error(`FAIL  [${suiteName}] ${msg}`);
      }
    },
    summary() {
      console.log(`\n${suiteName} summary: ${passed} passed, ${failed} failed`);
      return { passed, failed, errors };
    },
  };
}

export function attachPageMonitors(page, allowedHost) {
  const consoleErrors = [];
  const pageErrors = [];
  const externalRequests = [];

  page.on('console', (msg) => {
    if (msg.type() === 'error') {
      consoleErrors.push(msg.text());
    }
  });
  page.on('pageerror', (err) => {
    pageErrors.push(String(err));
  });
  page.on('request', (req) => {
    const url = req.url();
    if (url.startsWith('http://') || url.startsWith('https://')) {
      try {
        const parsed = new URL(url);
        if (parsed.host !== allowedHost) {
          externalRequests.push(`${req.method()} ${url}`);
        }
      } catch {
        externalRequests.push(`${req.method()} ${url}`);
      }
    }
  });

  return { consoleErrors, pageErrors, externalRequests };
}

export async function findFirstVisible(page, locatorFactories) {
  for (const factory of locatorFactories) {
    try {
      const loc = typeof factory === 'string' ? page.locator(factory) : factory(page);
      const count = await loc.count();
      for (let i = 0; i < Math.min(count, 6); i++) {
        const item = loc.nth(i);
        if (await item.isVisible()) {
          return item;
        }
      }
    } catch {
      // Try next locator strategy.
    }
  }
  return null;
}

export async function findThemeToggle(page) {
  return findFirstVisible(page, [
    '[data-testid="theme-toggle"]',
    '[data-testid="toggle-theme"]',
    'button[aria-label*="theme" i]',
    'button[aria-label*="dark mode" i]',
    'button[aria-label*="light mode" i]',
    'button[aria-label*="erscheinungsbild" i]',
    'button[aria-label*="hell" i]',
    'button[aria-label*="dunkel" i]',
    (p) => p.getByRole('button', { name: /^(dark|light|hell|dunkel)$/i }),
  ]);
}

export async function findLanguageToggle(page) {
  return findFirstVisible(page, [
    '[data-testid="lang-toggle"]',
    '[data-testid="language-toggle"]',
    'button[aria-label*="language" i]',
    'button[aria-label*="sprache" i]',
    (p) =>
      p.getByRole('button', {
        name: /^(en|de|de-ch|en\s*\/\s*de|en\s*\/\s*de-ch|deutsch|english)$/i,
      }),
  ]);
}

export async function findLayoutControl(page, layoutName) {
  const lower = layoutName.toLowerCase();
  const localizedRegex =
    lower === 'library'
      ? /\b(library|bibliothek)\b/i
      : lower === 'discovery'
        ? /\b(discovery|entdecken)\b/i
        : /\b(classic|klassisch)\b/i;

  return findFirstVisible(page, [
    `[data-testid="layout-${lower}"]`,
    `[data-testid="layout-btn-${lower}"]`,
    `[data-testid="layout-tab-${lower}"]`,
    `button[data-layout="${lower}"]`,
    `[role="tab"][data-layout="${lower}"]`,
    (p) => p.getByRole('tab', { name: localizedRegex }),
    (p) => p.getByRole('radio', { name: localizedRegex }),
    (p) => p.getByRole('button', { name: localizedRegex }),
  ]);
}

export async function findProviderSelector(page) {
  const selectLoc = await findFirstVisible(page, [
    'select[data-testid="provider-select"]',
    'select[data-testid="provider-selector"]',
    'select[aria-label*="provider" i]',
    'select[aria-label*="anbieter" i]',
    'select[aria-label*="source" i]',
    'select[aria-label*="quelle" i]',
  ]);
  if (selectLoc) {
    return { kind: 'select', locator: selectLoc };
  }

  const groupLoc = await findFirstVisible(page, [
    '[data-testid="provider-selector"]',
    '[data-testid="provider-list"]',
    '[data-testid="provider-switcher"]',
    '[data-testid^="provider-btn-"]',
    '[data-testid^="provider-option-"]',
    '[data-testid^="provider-item-"]',
    '[data-provider]',
  ]);
  if (groupLoc) {
    return { kind: 'buttons', locator: groupLoc };
  }

  return null;
}

export async function selectProvider(page, { id, label, pattern }) {
  const selectLoc = await findFirstVisible(page, [
    'select[data-testid="provider-select"]',
    'select[data-testid="provider-selector"]',
    'select[aria-label*="provider" i]',
    'select[aria-label*="anbieter" i]',
    'select[aria-label*="source" i]',
    'select[aria-label*="quelle" i]',
  ]);

  if (selectLoc) {
    const matchedValue = await selectLoc.evaluate(
      (el, { idArg, regexSource, regexFlags }) => {
        const re = new RegExp(regexSource, regexFlags);
        const options = Array.from(el.options);
        const match = options.find(
          (opt) =>
            opt.value.toLowerCase() === idArg.toLowerCase() ||
            re.test(opt.value) ||
            re.test(opt.textContent || ''),
        );
        return match ? match.value : null;
      },
      { idArg: id, regexSource: pattern.source, regexFlags: pattern.flags },
    );

    if (matchedValue !== null) {
      await selectLoc.selectOption(matchedValue);
      return { ok: true, method: 'select', value: matchedValue };
    }
  }

  const btn = await findFirstVisible(page, [
    `[data-testid="provider-${id}"]`,
    `[data-testid="provider-btn-${id}"]`,
    `[data-testid="provider-option-${id}"]`,
    `[data-testid="provider-item-${id}"]`,
    `button[data-provider="${id}"]`,
    `[role="option"][data-provider="${id}"]`,
    `[role="tab"][data-provider="${id}"]`,
    (p) =>
      p
        .locator('[data-testid="provider-selector"], [data-testid="provider-switcher"], [data-testid="provider-list"], aside, nav, main')
        .getByRole('button', { name: pattern }),
    (p) => p.getByRole('button', { name: pattern }),
  ]);

  if (btn) {
    await btn.click();
    return { ok: true, method: 'button', value: label };
  }

  return { ok: false, method: 'none', value: label };
}

export async function getThemeState(page) {
  return page.evaluate(() => {
    const el = document.documentElement;
    const isDark =
      el.classList.contains('dark') ||
      el.getAttribute('data-theme') === 'dark';
    return {
      isDark,
      dataTheme: el.getAttribute('data-theme') || (isDark ? 'dark' : 'light'),
    };
  });
}

export function parseTimeToSeconds(text) {
  const m = String(text || '').match(/(\d+):(\d{2})(?::(\d{2}))?/);
  if (!m) return null;
  if (m[3] !== undefined) {
    return Number(m[1]) * 3600 + Number(m[2]) * 60 + Number(m[3]);
  }
  return Number(m[1]) * 60 + Number(m[2]);
}
