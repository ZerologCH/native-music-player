import { useCallback, useState } from 'react';
import {
  Check,
  Copy,
  Download,
  ExternalLink,
  Film,
  Image as ImageIcon,
  Layers,
  Monitor,
  ShieldCheck,
  Terminal,
} from 'lucide-react';
import { BUILD_AND_DOWNLOAD } from '../data/architecture';
import { useI18n } from '../lib/i18n';

interface CommandBlockItem {
  readonly id: string;
  readonly label: { readonly en: string; readonly de: string };
  readonly command: string;
  readonly purpose: { readonly en: string; readonly de: string };
}

const PLATFORM_BUILD_COMMANDS: readonly CommandBlockItem[] = [
  {
    id: 'win11-release',
    label: {
      en: 'Windows 11 x64: Primary Release Build (multi-service default)',
      de: 'Windows 11 x64: Primärer Release-Build (multi-service Standard)',
    },
    command: 'cargo build --release --locked --target x86_64-pc-windows-msvc',
    purpose: {
      en: 'Builds the primary Windows 11 x64 binary (DX12/Vulkan iGPU-first, WASAPI, Windows Credential Manager, SMTC).',
      de: 'Baut das primäre Windows-11-x64-Binary (DX12/Vulkan iGPU-zuerst, WASAPI, Windows Credential Manager, SMTC).',
    },
  },
  {
    id: 'linux-release',
    label: {
      en: 'Linux x64: Secondary Release Build (Wayland / X11)',
      de: 'Linux x64: Sekundärer Release-Build (Wayland / X11)',
    },
    command: 'cargo build --release --locked --target x86_64-unknown-linux-gnu',
    purpose: {
      en: 'Builds the Linux x64 binary (Vulkan/OpenGL, PipeWire/ALSA via CPAL, Secret Service keyring).',
      de: 'Baut das Linux-x64-Binary (Vulkan/OpenGL, PipeWire/ALSA über CPAL, Secret-Service-Keyring).',
    },
  },
];

const DIAGNOSTIC_BENCH_COMMANDS: readonly CommandBlockItem[] = [
  {
    id: 'cli-diagnostics',
    label: {
      en: 'Runtime GPU, Audio & Policy Diagnostics',
      de: 'Laufzeit-GPU-, Audio- & Policy-Diagnose',
    },
    command: 'native-music-player --diagnostics',
    purpose: {
      en: 'Prints detected wgpu adapters (iGPU preference), audio backend capabilities, and active policy profile without launching a window.',
      de: 'Gibt erkannte wgpu-Adapter (iGPU-Präferenz), Audio-Backend-Fähigkeiten und aktives Policy-Profil ohne Fensterstart aus.',
    },
  },
  {
    id: 'cli-bench-10k',
    label: {
      en: '10,000-Track Local Search & Virtualization Benchmark',
      de: '10 000-Track-Such- & Virtualisierungs-Benchmark',
    },
    command: 'native-music-player --bench-10k',
    purpose: {
      en: 'Runs a reproducible local 10,000-track catalog indexing and search p95 benchmark directly on your hardware.',
      de: 'Führt einen reproduzierbaren lokalen 10 000-Track-Indexierungs- und Such-p95-Benchmark direkt auf Ihrer Hardware aus.',
    },
  },
  {
    id: 'cli-capabilities',
    label: {
      en: 'Print Compiled Provider Capabilities (JSON)',
      de: 'Kompilierte Provider-Fähigkeiten ausgeben (JSON)',
    },
    command: 'native-music-player --print-capabilities',
    purpose: {
      en: 'Dumps the exact PolicyGate matrix and compile-time profile (multi-service vs. spotify-standalone) for auditing.',
      de: 'Gibt die exakte PolicyGate-Matrix und das Compile-Time-Profil (multi-service vs. spotify-standalone) zur Prüfung aus.',
    },
  },
];

export function DownloadsSection() {
  const { lang, t } = useI18n();
  const [copiedId, setCopiedId] = useState<string | null>(null);

  const handleCopy = useCallback(async (id: string, text: string) => {
    try {
      if (
        typeof navigator !== 'undefined' &&
        navigator.clipboard &&
        typeof navigator.clipboard.writeText === 'function'
      ) {
        await navigator.clipboard.writeText(text);
      }
      setCopiedId(id);
      window.setTimeout(() => {
        setCopiedId((prev) => (prev === id ? null : prev));
      }, 2000);
    } catch {
      setCopiedId(id);
      window.setTimeout(() => {
        setCopiedId((prev) => (prev === id ? null : prev));
      }, 2000);
    }
  }, []);

  const renderCommandCard = (item: CommandBlockItem) => {
    const isCopied = copiedId === item.id;
    return (
      <div key={item.id} className="command-card">
        <div className="command-card-head">
          <span className="command-label">{item.label[lang]}</span>
          <button
            type="button"
            className={`btn-ghost${isCopied ? ' is-active' : ''}`}
            onClick={() => void handleCopy(item.id, item.command)}
            aria-label={`${isCopied ? t.downloads.copied : t.downloads.copyCommand}: ${item.label[lang]}`}
          >
            {isCopied ? (
              <Check size={13} aria-hidden="true" />
            ) : (
              <Copy size={13} aria-hidden="true" />
            )}
            <span>
              {isCopied ? t.downloads.copied : t.downloads.copyCommand}
            </span>
          </button>
        </div>
        <pre className="code-block">
          <code>{item.command}</code>
        </pre>
        <p style={{ margin: 0, fontSize: '13px', color: 'var(--ink-2)' }}>
          {item.purpose[lang]}
        </p>
      </div>
    );
  };

  return (
    <section
      id="downloads"
      aria-labelledby="downloads-heading"
      className="section-block"
    >
      <div className="section-head">
        <div>
          <h2 id="downloads-heading" className="section-title">
            {t.downloads.heading}
          </h2>
          <p className="section-lead" style={{ marginTop: 'var(--s2)' }}>
            {t.downloads.subtitle}
          </p>
        </div>
        <div
          style={{
            display: 'flex',
            flexWrap: 'wrap',
            alignItems: 'center',
            gap: 'var(--s2)',
          }}
        >
          <span className="status-tag status-ok">
            <ShieldCheck size={13} aria-hidden="true" />
            {BUILD_AND_DOWNLOAD.license} License · v{BUILD_AND_DOWNLOAD.version}
          </span>
          <span className="status-tag status-info">
            Rust &gt;= {BUILD_AND_DOWNLOAD.rustMinVersion}
          </span>
        </div>
      </div>

      <div className="download-grid">
        <div className="platform-list">
          {BUILD_AND_DOWNLOAD.platforms.map((platform) => (
            <article key={platform.id} className="platform-card">
              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 'var(--s2)',
                  flexWrap: 'wrap',
                }}
              >
                <h3
                  className="platform-card-title"
                  style={{
                    display: 'inline-flex',
                    alignItems: 'center',
                    gap: 'var(--s2)',
                  }}
                >
                  <Monitor size={16} aria-hidden="true" />
                  <span>{platform.name}</span>
                </h3>
                <span
                  className={`status-tag ${
                    platform.tier === 'primary' ? 'status-ready' : 'status-info'
                  }`}
                >
                  {platform.tier === 'primary'
                    ? lang === 'de'
                      ? 'Primärziel'
                      : 'Primary Target'
                    : lang === 'de'
                      ? 'Sekundärziel'
                      : 'Secondary Target'}
                </span>
              </div>

              <div
                style={{
                  display: 'flex',
                  flexDirection: 'column',
                  gap: '4px',
                  fontSize: '13px',
                  color: 'var(--ink-2)',
                }}
              >
                <div>
                  <strong style={{ color: 'var(--ink)' }}>GPU:</strong>{' '}
                  {platform.graphicsBackend}
                </div>
                <div>
                  <strong style={{ color: 'var(--ink)' }}>Audio:</strong>{' '}
                  {platform.audioBackend}
                </div>
                <div>
                  <strong style={{ color: 'var(--ink)' }}>OS:</strong>{' '}
                  {platform.mediaIntegration}
                </div>
              </div>

              <p className="platform-card-notes">{platform.packaging[lang]}</p>
              {platform.tier === 'primary' ? (
                <div
                  style={{
                    display: 'flex',
                    flexDirection: 'column',
                    gap: 'var(--s2)',
                    marginTop: 'var(--s1)',
                  }}
                >
                  <div
                    style={{
                      display: 'flex',
                      flexWrap: 'wrap',
                      alignItems: 'center',
                      gap: 'var(--s2)',
                    }}
                  >
                    <a
                      href="https://github.com/ZerologCH/native-music-player/releases/download/v0.1.1/native-music-player-v0.1.1-windows-x64.exe"
                      className="btn-primary"
                      rel="noopener noreferrer"
                    >
                      <Download size={14} aria-hidden="true" />
                      <span>
                        {lang === 'de'
                          ? 'Windows x64 (.exe) laden — v0.1.1'
                          : 'Download Windows x64 (.exe) — v0.1.1'}
                      </span>
                    </a>
                    <a
                      href="https://github.com/ZerologCH/native-music-player/releases/download/v0.1.1/native-music-player-v0.1.1-android-arm64.apk"
                      className="btn-secondary"
                      rel="noopener noreferrer"
                    >
                      <Download size={14} aria-hidden="true" />
                      <span>
                        {lang === 'de'
                          ? 'Android arm64 (.apk) — v0.1.1'
                          : 'Download Android arm64 (.apk) — v0.1.1'}
                      </span>
                    </a>
                    <a
                      href="https://github.com/ZerologCH/native-music-player/releases/download/v0.1.1/SHA256SUMS.txt"
                      target="_blank"
                      rel="noopener noreferrer"
                      className="btn-secondary"
                    >
                      <span>SHA256SUMS</span>
                      <ExternalLink size={12} aria-hidden="true" />
                    </a>
                  </div>
                  <div
                    style={{
                      fontSize: '11px',
                      fontFamily: 'var(--font-mono)',
                      color: 'var(--ink-2)',
                      background: 'var(--surface-2)',
                      border: '1px solid var(--border)',
                      borderRadius: '8px',
                      padding: '8px 10px',
                      display: 'flex',
                      flexDirection: 'column',
                      gap: '4px',
                      overflowWrap: 'anywhere',
                    }}
                  >
                    <div>
                      <strong style={{ color: 'var(--ink)' }}>SHA-256 (.exe):</strong>{' '}
                      <code>7fa94e17fe5221535056023276a2897a92e83bc10df3d529281fbdc8f00c31bb</code>
                    </div>
                    <div>
                      <strong style={{ color: 'var(--ink)' }}>SHA-256 (.apk):</strong>{' '}
                      <code>1520449095ddb51348257b49272498036dc76ef95ec2dd41d71e2b691a16520f</code>
                    </div>
                  </div>
                </div>
              ) : null}
              <p
                style={{
                  margin: 0,
                  fontSize: '12px',
                  color: 'var(--ink-3)',
                  paddingTop: 'var(--s2)',
                  borderTop: '1px solid var(--border)',
                }}
              >
                {platform.requirements[lang]}
              </p>
            </article>
          ))}

          <article className="platform-card">
            <div className="crate-card-head">
              <h3
                className="platform-card-title"
                style={{
                  display: 'inline-flex',
                  alignItems: 'center',
                  gap: 'var(--s2)',
                }}
              >
                <Layers size={16} aria-hidden="true" />
                <span>{t.downloads.featureFlagsTitle}</span>
              </h3>
            </div>
            <p className="platform-card-notes">{t.downloads.featureFlagsBody}</p>

            <div
              style={{
                display: 'flex',
                flexDirection: 'column',
                gap: 'var(--s3)',
                marginTop: 'var(--s2)',
              }}
            >
              <div className="account-card">
                <div className="crate-card-head">
                  <span className="crate-name">multi-service</span>
                  <span className="status-tag status-ready">
                    {lang === 'de' ? 'Standardprofil' : 'Default Profile'}
                  </span>
                </div>
                <p className="account-card-note">
                  {lang === 'de'
                    ? 'Enthält Local Library, Internet Radio und selbstgehostete Server (OpenSubsonic/Navidrome, Jellyfin, Plex). Schaltet Spotify zur Kompilierzeit aus, um Spotify Developer Policy III.5 und III.11 strikt einzuhalten.'
                    : 'Includes Local Library, Internet Radio, and self-hosted servers (OpenSubsonic/Navidrome, Jellyfin, Plex). Excludes Spotify at compile time to uphold Spotify Developer Policy III.5 and III.11.'}
                </p>
                <pre className="code-block">
                  <code>cargo build --release --locked</code>
                </pre>
              </div>

              <div className="account-card">
                <div className="crate-card-head">
                  <span className="crate-name">spotify-standalone</span>
                  <span className="status-tag status-warn">
                    {lang === 'de' ? 'Isoliertes Profil' : 'Isolated Profile'}
                  </span>
                </div>
                <p className="account-card-note">
                  {lang === 'de'
                    ? 'Compile-Time-isoliertes Profil für einen eigenständigen Spotify-Connect-Kandidaten ohne andere Streaming-Dienste im selben Binary, solange keine schriftliche Spotify-Mehrdienst-Freigabe vorliegt.'
                    : 'Compile-time isolated profile for a standalone Spotify Connect candidate with no other streaming services in the same binary prior to written multi-service approval from Spotify.'}
                </p>
                <pre className="code-block">
                  <code>
                    cargo check -p nmp-providers --no-default-features --features
                    spotify-standalone
                  </code>
                </pre>
              </div>
            </div>
          </article>

          <article className="platform-card">
            <div className="crate-card-head">
              <span
                className="command-label"
                style={{
                  display: 'inline-flex',
                  alignItems: 'center',
                  gap: '6px',
                }}
              >
                <Film size={15} aria-hidden="true" />
                {lang === 'de'
                  ? 'MIT Blender-4.x-Animationspipeline'
                  : 'MIT Blender 4.x Animation Pipeline'}
              </span>
              <span className="status-tag status-ok">MIT</span>
            </div>
            <p className="platform-card-notes">
              {lang === 'de'
                ? 'Die prozedurale 3D-Plattenteller-Szene kann vollständig reproduzierbar und lizenzfrei mit Blender 4.x aus dem Repository gerendert werden.'
                : 'The procedural 3D studio platter asset can be reproduced headlessly with Blender 4.x directly from the MIT-licensed repository script.'}
            </p>
            <div className="mono-cell" style={{ color: 'var(--accent-text)' }}>
              scripts/blender/render_studio_platter.py
            </div>

            <div
              style={{
                paddingTop: 'var(--s3)',
                marginTop: 'var(--s2)',
                borderTop: '1px solid var(--border)',
                display: 'flex',
                flexDirection: 'column',
                gap: 'var(--s2)',
              }}
            >
              <div className="crate-card-head">
                <span
                  className="command-label"
                  style={{
                    display: 'inline-flex',
                    alignItems: 'center',
                    gap: '6px',
                  }}
                >
                  <ImageIcon size={15} aria-hidden="true" />
                  {lang === 'de'
                    ? 'CC0-Fotografie-Nachweise (lokal gebündelt)'
                    : 'CC0 Local Photography Credits'}
                </span>
                <span className="status-tag status-info">CC0 1.0</span>
              </div>
              <p className="platform-card-notes">
                {lang === 'de'
                  ? 'Alle Fotografien liegen lokal im Build ohne externe CDN-Aufrufe und stehen unter CC0 1.0 Public Domain.'
                  : 'All photographs are bundled locally with zero external CDN requests under CC0 1.0 Public Domain.'}
              </p>
              <a
                href="./assets/photos/CREDITS.md"
                target="_blank"
                rel="noopener noreferrer"
                className="footer-link mono-cell"
                style={{
                  minHeight: '44px',
                  display: 'inline-flex',
                  alignItems: 'center',
                  gap: '5px',
                  color: 'var(--accent-text)',
                }}
              >
                <span>./assets/photos/CREDITS.md</span>
                <ExternalLink size={12} aria-hidden="true" />
              </a>
            </div>
          </article>
        </div>

        <div
          style={{
            display: 'flex',
            flexDirection: 'column',
            gap: 'var(--s6)',
            minWidth: 0,
          }}
        >
          <div className="command-stack">
            <h3 style={{ fontSize: '20px' }}>
              {lang === 'de'
                ? 'Windows 11 x64 & Linux x64 Release-Builds'
                : 'Windows 11 x64 & Linux x64 Release Builds'}
            </h3>
            {PLATFORM_BUILD_COMMANDS.map(renderCommandCard)}
          </div>

          <div className="command-stack">
            <h3
              style={{
                fontSize: '20px',
                display: 'inline-flex',
                alignItems: 'center',
                gap: 'var(--s2)',
              }}
            >
              <Terminal size={18} aria-hidden="true" />
              <span>
                {lang === 'de'
                  ? 'Diagnose- & 10 000-Track-Benchmark-Befehle'
                  : 'Diagnostic & 10,000-Track Benchmark Commands'}
              </span>
            </h3>
            {DIAGNOSTIC_BENCH_COMMANDS.map(renderCommandCard)}
          </div>

          <div className="command-stack">
            <h3 style={{ fontSize: '20px' }}>{t.downloads.commandsTitle}</h3>
            {BUILD_AND_DOWNLOAD.commands.map(renderCommandCard)}
          </div>
        </div>
      </div>

      <div className="notice-banner is-ok" role="note">
        <ShieldCheck
          size={18}
          className="policy-banner-icon"
          style={{ color: 'var(--status-ok)' }}
          aria-hidden="true"
        />
        <div className="policy-banner-content">
          <p className="policy-banner-title">
            {BUILD_AND_DOWNLOAD.licenseSummary[lang]}
          </p>
          <p className="policy-banner-text" style={{ marginBottom: 'var(--s3)' }}>
            {t.downloads.sbomNotice}
          </p>
          <div style={{ display: 'flex', flexWrap: 'wrap', gap: 'var(--s3)' }}>
            <a
              href={BUILD_AND_DOWNLOAD.repositoryUrl}
              target="_blank"
              rel="noopener noreferrer"
              className="btn-secondary"
            >
              <span>{t.downloads.sourceRepoLabel}</span>
              <ExternalLink size={13} aria-hidden="true" />
            </a>
            <a href="https://zerolog.ch/public-good" className="btn-ghost">
              <span>{t.downloads.publicGoodLabel}</span>
              <ExternalLink size={13} aria-hidden="true" />
            </a>
          </div>
        </div>
      </div>

      <span className="sr-only" role="status" aria-live="polite">
        {copiedId ? t.downloads.copied : ''}
      </span>
    </section>
  );
}
