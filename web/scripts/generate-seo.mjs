#!/usr/bin/env node
/**
 * Post-build SEO & static endpoint generator for ZeroLog Native Music Player (MIT).
 * Runs after `vite build` on `web/dist/` and emits:
 * - dist/healthz
 * - dist/status.json (and dist/api/v1/status mirror)
 * - dist/version.json
 * - dist/robots.txt
 * - dist/sitemap.xml
 * - dist/404.html (strict CSP, ZeroLog tokens, self-hosted assets, zero external requests)
 * - Clean static SPA route copies:
 *   - dist/providers/index.html
 *   - dist/architecture/index.html
 *   - dist/downloads/index.html
 */
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = dirname(__filename);
const webRoot = resolve(__dirname, '..');
const distDir = process.env.OUT_DIR
  ? resolve(webRoot, process.env.OUT_DIR)
  : resolve(webRoot, 'dist');

function readPackageVersion() {
  const pkgPath = resolve(webRoot, 'package.json');
  if (existsSync(pkgPath)) {
    try {
      const pkg = JSON.parse(readFileSync(pkgPath, 'utf8'));
      if (typeof pkg.version === 'string' && pkg.version.trim()) {
        return pkg.version.trim();
      }
    } catch {
      // Fall back to default version below.
    }
  }
  return '0.1.0';
}

const SERVICE_NAME = 'zerolog-native-music-player';
const VERSION = readPackageVersion();
const LICENSE = 'MIT';
const BUILT_AT = new Date().toISOString();

const rawBase = process.env.VITE_BASE_PATH || '/music-player/';
const BASE_PATH =
  rawBase === '/' ? '/' : `/${rawBase.replace(/^\/+|\/+$/g, '')}/`;
const SITE_ORIGIN = (process.env.SITE_ORIGIN || 'https://zerolog.ch').replace(
  /\/+$/,
  '',
);
const SITE_BASE_URL = `${SITE_ORIGIN}${BASE_PATH}`;

const PROVIDER_COUNTS = Object.freeze({
  providersTotal: 14,
  providersNativeReady: 2,
  providersSelfHostedReady: 3,
  providersExternalOnly: 1,
  providersPolicyBlocked: 8,
});

const STATIC_ROUTES = [
  {
    dir: 'providers',
    slug: 'providers/',
    priority: '0.9',
    title: 'Provider Matrix & Policy Gates — ZeroLog Native Music Player',
    description:
      'Honest provider policy matrix across all 14 music sources: Local & Radio native playback, Subsonic/Jellyfin/Plex self-hosted servers, Bandcamp external links, and 8 policy-blocked streaming platforms.',
  },
  {
    dir: 'architecture',
    slug: 'architecture/',
    priority: '0.8',
    title: 'Architecture & ADRs — ZeroLog Native Music Player',
    description:
      'Rust and egui/wgpu native desktop architecture, lock-free Symphonia audio pipeline, policy-gated 10-band biquad EQ, SQLite provider isolation, and Architecture Decision Records.',
  },
  {
    dir: 'downloads',
    slug: 'downloads/',
    priority: '0.9',
    title: 'Downloads & MIT Source Builds — ZeroLog Native Music Player',
    description:
      'Build and run ZeroLog Native Music Player (100% MIT licensed) on Linux, macOS, and Windows with reproducible Cargo workspaces, SBOM, and zero telemetry.',
  },
];

function writeFileEnsure(relPath, content) {
  const fullPath = resolve(distDir, relPath);
  mkdirSync(dirname(fullPath), { recursive: true });
  writeFileSync(fullPath, content, 'utf8');
}

function escapeHtml(str) {
  return String(str)
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;');
}

function escapeAttr(str) {
  return escapeHtml(str).replaceAll("'", '&#39;');
}

function assetHref(pathWithoutLeadingSlash) {
  return `${BASE_PATH}${String(pathWithoutLeadingSlash).replace(/^\/+/, '')}`;
}

function canonicalUrl(relPath = '') {
  const relative = String(relPath).replace(/^\/+/, '');
  return `${SITE_BASE_URL}${relative}`;
}

function upsertHeadTag(html, regex, replacementTag) {
  if (regex.test(html)) {
    return html.replace(regex, replacementTag);
  }
  return html.replace(/<\/head>/i, `    ${replacementTag}\n  </head>`);
}

function rewriteRouteHtml(templateHtml, { title, description, canonical }) {
  let html = templateHtml;

  // Normalize any relative "./" asset references so nested static routes resolve cleanly.
  html = html
    .replace(/(src|href)="\.\//gi, `$1="${BASE_PATH}`)
    .replace(/(src|href)='\.\//gi, `$1='${BASE_PATH}`);

  const safeTitle = escapeHtml(title);
  const safeDesc = escapeAttr(description);
  const safeCanonical = escapeAttr(canonical);

  html = upsertHeadTag(
    html,
    /<title>[\s\S]*?<\/title>/i,
    `<title>${safeTitle}</title>`,
  );

  html = upsertHeadTag(
    html,
    /<meta\b[^>]*\bname=["']description["'][^>]*>/i,
    `<meta name="description" content="${safeDesc}" />`,
  );

  html = upsertHeadTag(
    html,
    /<link\b[^>]*\brel=["']canonical["'][^>]*>/i,
    `<link rel="canonical" href="${safeCanonical}" />`,
  );

  // Update hreflang alternates if present in index.html.
  html = html.replace(
    /<link\b([^>]*\brel=["']alternate["'][^>]*\bhreflang=["'][^"']+["'][^>]*)\bhref=["'][^"']*["']([^>]*)>/gi,
    `<link$1href="${safeCanonical}"$2>`,
  );

  // Keep OpenGraph & Twitter card tags synchronized with route SEO metadata.
  html = upsertHeadTag(
    html,
    /<meta\b[^>]*\bproperty=["']og:title["'][^>]*>/i,
    `<meta property="og:title" content="${safeTitle}" />`,
  );
  html = upsertHeadTag(
    html,
    /<meta\b[^>]*\bproperty=["']og:description["'][^>]*>/i,
    `<meta property="og:description" content="${safeDesc}" />`,
  );
  html = upsertHeadTag(
    html,
    /<meta\b[^>]*\bproperty=["']og:url["'][^>]*>/i,
    `<meta property="og:url" content="${safeCanonical}" />`,
  );
  html = upsertHeadTag(
    html,
    /<meta\b[^>]*\bname=["']twitter:title["'][^>]*>/i,
    `<meta name="twitter:title" content="${safeTitle}" />`,
  );
  html = upsertHeadTag(
    html,
    /<meta\b[^>]*\bname=["']twitter:description["'][^>]*>/i,
    `<meta name="twitter:description" content="${safeDesc}" />`,
  );

  return html;
}

function build404Css() {
  const fontPrefix = assetHref('assets/');
  return `/* Self-hosted Inter font faces & ZeroLog tokens for 404.html (strict CSP, zero external requests) */
@font-face {
  font-family: 'Inter';
  font-style: normal;
  font-weight: 400;
  font-display: swap;
  src: url('${fontPrefix}inter-latin-ext-400-normal-C1nco2VV.woff2') format('woff2');
  unicode-range: U+0100-02BA, U+02BD-02C5, U+02C7-02CC, U+02CE-02D7, U+02DD-02FF, U+0304, U+0308, U+0329, U+1D00-1DBF, U+1E00-1E9F, U+1EF2-1EFF, U+2020, U+20A0-20AB, U+20AD-20C0, U+2113, U+2C60-2C7F, U+A720-A7FF;
}
@font-face {
  font-family: 'Inter';
  font-style: normal;
  font-weight: 400;
  font-display: swap;
  src: url('${fontPrefix}inter-latin-400-normal-C38fXH4l.woff2') format('woff2');
  unicode-range: U+0000-00FF, U+0131, U+0152-0153, U+02BB-02BC, U+02C6, U+02DA, U+02DC, U+0304, U+0308, U+0329, U+2000-206F, U+20AC, U+2122, U+2191, U+2193, U+2212, U+2215, U+FEFF, U+FFFD;
}
@font-face {
  font-family: 'Inter';
  font-style: normal;
  font-weight: 600;
  font-display: swap;
  src: url('${fontPrefix}inter-latin-ext-600-normal-D2bJ5OIk.woff2') format('woff2');
  unicode-range: U+0100-02BA, U+02BD-02C5, U+02C7-02CC, U+02CE-02D7, U+02DD-02FF, U+0304, U+0308, U+0329, U+1D00-1DBF, U+1E00-1E9F, U+1EF2-1EFF, U+2020, U+20A0-20AB, U+20AD-20C0, U+2113, U+2C60-2C7F, U+A720-A7FF;
}
@font-face {
  font-family: 'Inter';
  font-style: normal;
  font-weight: 600;
  font-display: swap;
  src: url('${fontPrefix}inter-latin-600-normal-LgqL8muc.woff2') format('woff2');
  unicode-range: U+0000-00FF, U+0131, U+0152-0153, U+02BB-02BC, U+02C6, U+02DA, U+02DC, U+0304, U+0308, U+0329, U+2000-206F, U+20AC, U+2122, U+2191, U+2193, U+2212, U+2215, U+FEFF, U+FFFD;
}
@font-face {
  font-family: 'Inter';
  font-style: normal;
  font-weight: 700;
  font-display: swap;
  src: url('${fontPrefix}inter-latin-ext-700-normal-Ca8adRJv.woff2') format('woff2');
  unicode-range: U+0100-02BA, U+02BD-02C5, U+02C7-02CC, U+02CE-02D7, U+02DD-02FF, U+0304, U+0308, U+0329, U+1D00-1DBF, U+1E00-1E9F, U+1EF2-1EFF, U+2020, U+20A0-20AB, U+20AD-20C0, U+2113, U+2C60-2C7F, U+A720-A7FF;
}
@font-face {
  font-family: 'Inter';
  font-style: normal;
  font-weight: 700;
  font-display: swap;
  src: url('${fontPrefix}inter-latin-700-normal-Yt3aPRUw.woff2') format('woff2');
  unicode-range: U+0000-00FF, U+0131, U+0152-0153, U+02BB-02BC, U+02C6, U+02DA, U+02DC, U+0304, U+0308, U+0329, U+2000-206F, U+20AC, U+2122, U+2191, U+2193, U+2212, U+2215, U+FEFF, U+FFFD;
}

:root, [data-theme='light'] {
  color-scheme: light;
  --bg: #FFFFFF;
  --card: #FAFAFA;
  --input: #FFFFFF;
  --border: #E4E4E7;
  --fg: #09090B;
  --muted-fg: #71717A;
  --accent: #633BFF;
  --accent-hover: #532BE8;
  --accent-ink: #532BE8;
  --hover: #F4F4F5;
  --status-info: #532BE8;
  --status-info-bg: #F5F3FF;
  --status-info-border: #DDD6FE;
  --focus-ring: 0 0 0 3px rgba(99, 59, 255, 0.25);
  --font-sans: 'Inter', -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif;
  --font-mono: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
}

.dark, [data-theme='dark'] {
  color-scheme: dark;
  --bg: #0D0D10;
  --card: #141417;
  --input: #111114;
  --border: #303036;
  --fg: #FAFAFA;
  --muted-fg: #A1A1AA;
  --accent: #633BFF;
  --accent-hover: #734FFF;
  --accent-ink: #A491FF;
  --hover: #202024;
  --status-info: #A491FF;
  --status-info-bg: rgba(99, 59, 255, 0.18);
  --status-info-border: rgba(164, 145, 255, 0.38);
  --focus-ring: 0 0 0 3px rgba(115, 79, 255, 0.38);
}

*, *::before, *::after {
  box-sizing: border-box;
}

body {
  margin: 0;
  min-height: 100vh;
  display: flex;
  flex-direction: column;
  font-family: var(--font-sans);
  background: var(--bg);
  color: var(--fg);
  line-height: 1.55;
  -webkit-font-smoothing: antialiased;
}

a {
  color: var(--accent-ink);
  text-decoration: none;
}

a:hover {
  text-decoration: underline;
}

a:focus-visible,
button:focus-visible {
  outline: none;
  box-shadow: var(--focus-ring);
}

.site-header {
  position: sticky;
  top: 0;
  z-index: 40;
  height: 72px;
  background: var(--bg);
  border-bottom: 1px solid var(--border);
}

.header-inner {
  max-width: 1120px;
  height: 100%;
  margin: 0 auto;
  padding: 0 24px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
}

.brand-link {
  display: inline-flex;
  align-items: center;
  gap: 10px;
  color: var(--fg);
  text-decoration: none;
}

.brand-link:hover {
  text-decoration: none;
}

.brand-icon {
  width: 32px;
  height: 32px;
  border-radius: 7px;
  display: block;
  flex-shrink: 0;
}

.brand-name {
  font-weight: 700;
  font-size: 16px;
  letter-spacing: -0.02em;
}

.brand-divider {
  width: 1px;
  height: 18px;
  background: var(--border);
  display: inline-block;
}

.brand-sub {
  color: var(--muted-fg);
  font-size: 14px;
  font-weight: 500;
}

.theme-btn {
  height: 36px;
  padding: 0 12px;
  border-radius: 8px;
  border: 1px solid var(--border);
  background: var(--card);
  color: var(--fg);
  font-family: var(--font-sans);
  font-size: 13px;
  font-weight: 600;
  cursor: pointer;
}

.theme-btn:hover {
  background: var(--hover);
}

.main-content {
  flex: 1;
  width: 100%;
  max-width: 720px;
  margin: 0 auto;
  padding: 72px 24px;
  display: flex;
  align-items: center;
  justify-content: center;
}

.card {
  width: 100%;
  padding: 36px 32px;
  border-radius: 16px;
  border: 1px solid var(--border);
  background: var(--card);
  text-align: center;
}

.badge {
  display: inline-flex;
  align-items: center;
  padding: 4px 12px;
  border-radius: 9999px;
  font-family: var(--font-mono);
  font-size: 12px;
  font-weight: 600;
  color: var(--status-info);
  background: var(--status-info-bg);
  border: 1px solid var(--status-info-border);
}

.card h1 {
  margin: 16px 0 12px;
  font-size: clamp(26px, 4vw, 34px);
  letter-spacing: -0.03em;
  line-height: 1.15;
}

.card p {
  margin: 0 auto;
  max-width: 520px;
  font-size: 15px;
  color: var(--muted-fg);
}

.cta-row {
  margin-top: 28px;
  display: flex;
  justify-content: center;
  flex-wrap: wrap;
  gap: 12px;
}

.btn-primary {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 11px 22px;
  border-radius: 10px;
  background: var(--accent);
  color: #FFFFFF;
  font-size: 14px;
  font-weight: 600;
  text-decoration: none;
}

.btn-primary:hover {
  background: var(--accent-hover);
  text-decoration: none;
}

.btn-secondary {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 10px 18px;
  border-radius: 10px;
  border: 1px solid var(--border);
  background: var(--input);
  color: var(--fg);
  font-size: 14px;
  font-weight: 600;
  text-decoration: none;
}

.btn-secondary:hover {
  background: var(--hover);
  text-decoration: none;
}

.route-links {
  margin-top: 24px;
  padding-top: 20px;
  border-top: 1px solid var(--border);
  display: flex;
  justify-content: center;
  flex-wrap: wrap;
  gap: 16px;
  font-size: 13px;
}

.site-footer {
  border-top: 1px solid var(--border);
  background: var(--bg);
}

.footer-inner {
  max-width: 1120px;
  margin: 0 auto;
  padding: 20px 24px;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  font-size: 13px;
  color: var(--muted-fg);
}

.footer-brand {
  display: inline-flex;
  align-items: center;
  gap: 8px;
}

.footer-brand-icon {
  width: 20px;
  height: 20px;
  border-radius: 5px;
  display: block;
}

.footer-links {
  display: flex;
  flex-wrap: wrap;
  gap: 16px;
}

.footer-links a {
  color: var(--muted-fg);
}

.footer-links a:hover {
  color: var(--fg);
}

@media (max-width: 640px) {
  .brand-divider, .brand-sub {
    display: none;
  }
  .main-content {
    padding: 40px 16px;
  }
  .card {
    padding: 28px 20px;
  }
}
`;
}

function build404Js() {
  return `(function () {
  var btn = document.getElementById('theme-toggle-404');
  if (!btn) return;
  function sync() {
    var isDark = document.documentElement.classList.contains('dark');
    btn.textContent = isDark ? 'Light' : 'Dark';
    btn.setAttribute(
      'aria-label',
      isDark ? 'Switch to light theme' : 'Switch to dark theme'
    );
  }
  sync();
  btn.addEventListener('click', function () {
    var nextDark = !document.documentElement.classList.contains('dark');
    document.documentElement.classList.toggle('dark', nextDark);
    document.documentElement.setAttribute('data-theme', nextDark ? 'dark' : 'light');
    try {
      var nextTheme = nextDark ? 'dark' : 'light';
      window.localStorage.setItem('zl-theme', nextTheme);
      window.localStorage.setItem('zl_nmp_theme', nextTheme);
    } catch (_err) {}
    sync();
  });
})();
`;
}

function build404Html() {
  return `<!DOCTYPE html>
<html lang="en">
  <head>
    <meta charset="UTF-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1.0" />
    <title>Page Not Found (404) — ZeroLog Native Music Player</title>
    <meta name="description" content="The requested ZeroLog Native Music Player page could not be found." />
    <meta name="robots" content="noindex, follow" />
    <meta name="theme-color" content="#633BFF" />
    <link rel="icon" href="${assetHref('assets/favicon.ico')}" sizes="any" />
    <link rel="icon" type="image/png" sizes="32x32" href="${assetHref('assets/icon-32.png')}" />
    <link rel="icon" type="image/png" sizes="16x16" href="${assetHref('assets/icon-16.png')}" />
    <link rel="apple-touch-icon" sizes="180x180" href="${assetHref('assets/apple-touch-icon.png')}" />
    <link rel="stylesheet" href="${assetHref('assets/seo-404.css')}" />
    <script src="${assetHref('theme-init.js')}"></script>
  </head>
  <body>
    <header class="site-header">
      <div class="header-inner">
        <a class="brand-link" href="${BASE_PATH}">
          <img
            src="${assetHref('assets/zerolog-klein.webp')}"
            width="32"
            height="32"
            alt=""
            draggable="false"
            class="brand-icon"
          />
          <span class="brand-name">ZeroLog</span>
          <span class="brand-divider" aria-hidden="true"></span>
          <span class="brand-sub">Native Music Player</span>
        </a>
        <button type="button" id="theme-toggle-404" class="theme-btn">Dark</button>
      </div>
    </header>
    <main class="main-content">
      <section class="card" aria-labelledby="not-found-title">
        <span class="badge">HTTP 404</span>
        <h1 id="not-found-title">Page not found</h1>
        <p>
          The requested route does not exist on ZeroLog Native Music Player.
          Return to the interactive player demo or browse ZeroLog Public Good tools.
        </p>
        <div class="cta-row">
          <a class="btn-primary" href="${BASE_PATH}">Back to Native Music Player</a>
          <a class="btn-secondary" href="/public-good">ZeroLog Public Good</a>
        </div>
        <nav class="route-links" aria-label="Available sections">
          <a href="${BASE_PATH}providers/">Providers</a>
          <a href="${BASE_PATH}architecture/">Architecture &amp; ADRs</a>
          <a href="${BASE_PATH}downloads/">Downloads</a>
        </nav>
      </section>
    </main>
    <footer class="site-footer">
      <div class="footer-inner">
        <div class="footer-brand">
          <img
            src="${assetHref('assets/zerolog-klein.webp')}"
            width="20"
            height="20"
            alt=""
            draggable="false"
            class="footer-brand-icon"
          />
          <span>ZeroLog Native Music Player · MIT License · Zero Telemetry · v${escapeHtml(VERSION)}</span>
        </div>
        <div class="footer-links">
          <a href="${BASE_PATH}">Player</a>
          <a href="/public-good">Public Good</a>
          <a href="${BASE_PATH}status.json">status.json</a>
        </div>
      </div>
    </footer>
    <script src="${assetHref('assets/seo-404.js')}" defer></script>
  </body>
</html>
`;
}

// ---------------------------------------------------------------------------
// Main post-build generation
// ---------------------------------------------------------------------------
const indexPath = resolve(distDir, 'index.html');
if (!existsSync(indexPath)) {
  throw new Error(
    `[generate-seo] Missing ${indexPath}. Run \`vite build\` before running generate-seo.mjs.`,
  );
}

const rootIndexHtml = readFileSync(indexPath, 'utf8');

// Ensure root index.html has a canonical link if omitted by the SPA template.
if (!/<link\b[^>]*\brel=["']canonical["'][^>]*>/i.test(rootIndexHtml)) {
  const withCanonical = upsertHeadTag(
    rootIndexHtml,
    /<link\b[^>]*\brel=["']canonical["'][^>]*>/i,
    `<link rel="canonical" href="${escapeAttr(canonicalUrl(''))}" />`,
  );
  writeFileEnsure('index.html', withCanonical);
}

// 1. dist/healthz
writeFileEnsure('healthz', 'ok\n');

// 2. dist/status.json (and dist/api/v1/status mirror for direct static hosting)
const statusPayload = {
  service: SERVICE_NAME,
  version: VERSION,
  license: LICENSE,
  status: 'ok',
  builtAt: BUILT_AT,
  ...PROVIDER_COUNTS,
  telemetry: false,
};
const statusJson = `${JSON.stringify(statusPayload, null, 2)}\n`;
writeFileEnsure('status.json', statusJson);
writeFileEnsure('api/v1/status', statusJson);

// 3. dist/version.json
const versionPayload = {
  name: SERVICE_NAME,
  version: VERSION,
  license: LICENSE,
  builtAt: BUILT_AT,
};
writeFileEnsure('version.json', `${JSON.stringify(versionPayload, null, 2)}\n`);

// 4. dist/robots.txt
const robotsTxt = `User-agent: *\nAllow: /\n\nSitemap: ${canonicalUrl('sitemap.xml')}\n`;
writeFileEnsure('robots.txt', robotsTxt);

// 5. dist/sitemap.xml
const lastmod = BUILT_AT.slice(0, 10);
const sitemapEntries = [
  { loc: canonicalUrl(''), priority: '1.0' },
  ...STATIC_ROUTES.map((route) => ({
    loc: canonicalUrl(route.slug),
    priority: route.priority,
  })),
];
const sitemapXml = `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
${sitemapEntries
  .map(
    (entry) => `  <url>
    <loc>${escapeHtml(entry.loc)}</loc>
    <lastmod>${lastmod}</lastmod>
    <changefreq>weekly</changefreq>
    <priority>${entry.priority}</priority>
  </url>`,
  )
  .join('\n')}
</urlset>
`;
writeFileEnsure('sitemap.xml', sitemapXml);

// 6. dist/404.html + self-hosted stylesheet & theme toggle script
writeFileEnsure('assets/seo-404.css', build404Css());
writeFileEnsure('assets/seo-404.js', build404Js());
writeFileEnsure('404.html', build404Html());

// 7. Clean static route copies with route-specific SEO metadata
for (const route of STATIC_ROUTES) {
  const routeHtml = rewriteRouteHtml(rootIndexHtml, {
    title: route.title,
    description: route.description,
    canonical: canonicalUrl(route.slug),
  });
  writeFileEnsure(`${route.dir}/index.html`, routeHtml);
}

console.log(
  `[generate-seo] Emitted static SEO & monitoring artifacts into ${distDir} (service=${SERVICE_NAME}, version=${VERSION}, base=${BASE_PATH}, routes=${STATIC_ROUTES.length})`,
);
