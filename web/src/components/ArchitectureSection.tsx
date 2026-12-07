import {
  Cpu,
  Database,
  Gauge,
  KeyRound,
  Layers,
  Lock,
  Shield,
  ShieldCheck,
  Terminal,
} from 'lucide-react';
import {
  BENCHMARK_METHODOLOGY_NOTE,
  PERFORMANCE_BUDGET_TARGETS,
  SECURITY_CONTROLS,
  TECH_STACK,
  WORKSPACE_CRATES,
  type ControlEnforcement,
  type CrateLayer,
  type SecurityControl,
} from '../data/architecture';
import { useI18n, type Lang } from '../lib/i18n';

function getLayerLabel(layer: CrateLayer, lang: Lang): string {
  switch (layer) {
    case 'app':
      return lang === 'de' ? 'Anwendung' : 'Application';
    case 'domain':
      return lang === 'de' ? 'Domäne' : 'Domain';
    case 'engine':
      return 'Engine';
    case 'integration':
      return 'Integration';
    case 'testing':
      return lang === 'de' ? 'Tests' : 'Testing';
  }
}

function getEnforcementLabel(
  enforcement: ControlEnforcement,
  lang: Lang,
): string {
  switch (enforcement) {
    case 'enforced-in-code':
      return lang === 'de' ? 'Im Code erzwungen' : 'Enforced in code';
    case 'compile-time':
      return lang === 'de' ? 'Compile-Time-Gate' : 'Compile-time gate';
    case 'ci-and-release':
      return lang === 'de' ? 'CI & Release' : 'CI & Release';
  }
}

function SecurityControlIcon({
  category,
}: {
  category: SecurityControl['category'];
}) {
  switch (category) {
    case 'network':
      return <Shield size={16} aria-hidden="true" />;
    case 'auth':
      return <KeyRound size={16} aria-hidden="true" />;
    case 'privacy':
      return <ShieldCheck size={16} aria-hidden="true" />;
    case 'storage':
      return <Database size={16} aria-hidden="true" />;
    case 'policy':
      return <Lock size={16} aria-hidden="true" />;
    case 'supply-chain':
      return <Terminal size={16} aria-hidden="true" />;
  }
}

export function ArchitectureSection() {
  const { lang, t } = useI18n();

  return (
    <section
      id="architecture"
      aria-labelledby="architecture-heading"
      className="section-block"
    >
      <div className="section-head">
        <div>
          <h2 id="architecture-heading" className="section-title">
            {t.architecture.heading}
          </h2>
          <p className="section-lead" style={{ marginTop: 'var(--s2)' }}>
            {t.architecture.subtitle}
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
          <span className="status-tag status-info">
            <Layers size={13} aria-hidden="true" />
            {WORKSPACE_CRATES.length}{' '}
            {lang === 'de' ? 'MIT-Rust-Crates' : 'MIT Rust Crates'}
          </span>
          <span className="status-tag status-ready">
            <Cpu size={13} aria-hidden="true" />
            {lang === 'de' ? 'iGPU-bevorzugt' : 'iGPU-First wgpu'}
          </span>
        </div>
      </div>

      <div className="arch-split">
        <div className="arch-media">
          <figure style={{ margin: 0 }}>
            <img
              src="./assets/photos/stage-gear.jpg"
              alt={
                lang === 'de'
                  ? 'Bühnen- und Studio-Audiohardware flach angeordnet'
                  : 'Audio hardware and studio equipment arranged cleanly on stage'
              }
              width={1280}
              height={853}
              loading="eager"
              decoding="async"
              className="arch-photo"
            />
            <figcaption
              style={{
                marginTop: 'var(--s2)',
                display: 'flex',
                justifyContent: 'space-between',
                gap: 'var(--s2)',
                flexWrap: 'wrap',
                fontSize: '12px',
                color: 'var(--ink-3)',
              }}
            >
              <span>
                {lang === 'de'
                  ? 'Deterministische Signalverarbeitung ohne Electron-Ballast'
                  : 'Deterministic signal pipeline without Electron overhead'}
              </span>
              <span className="mono">CC0 · stage-gear.jpg</span>
            </figcaption>
          </figure>

          <blockquote className="arch-quote">
            {lang === 'de'
              ? 'Lokale Audiowiedergabe ohne Hintergrund-Telemetrie: Die Oberfläche zeichnet nur bei Eingaben neu, und gesperrte Dienste bleiben sichtbar blockiert.'
              : 'Local audio playback without background telemetry: the UI repaints only on input, and restricted providers stay explicitly gated.'}
          </blockquote>

          <figure style={{ margin: 0 }}>
            <img
              src="./assets/photos/concert-hall.jpg"
              alt={
                lang === 'de'
                  ? 'Akustischer Konzertsaal mit warmer Holzarchitektur'
                  : 'Acoustic concert hall with warm architectural timber surfaces'
              }
              width={1280}
              height={853}
              loading="eager"
              decoding="async"
              className="arch-photo"
            />
            <figcaption
              style={{
                marginTop: 'var(--s2)',
                display: 'flex',
                justifyContent: 'space-between',
                gap: 'var(--s2)',
                flexWrap: 'wrap',
                fontSize: '12px',
                color: 'var(--ink-3)',
              }}
            >
              <span>
                {lang === 'de'
                  ? 'Akustische Ruhe im Leerlauf: Render-on-Demand & < 1% Idle-CPU-Ziel'
                  : 'Quiet acoustics at rest: render-on-demand & < 1% idle CPU target'}
              </span>
              <span className="mono">CC0 · concert-hall.jpg</span>
            </figcaption>
          </figure>
        </div>

        <div
          style={{
            display: 'flex',
            flexDirection: 'column',
            gap: 'var(--s6)',
            minWidth: 0,
          }}
        >
          <div className="crate-grid">
            <article className="crate-card">
              <h3 className="security-card-title">
                {t.architecture.gpuHeading}
              </h3>
              <p className="crate-desc">{t.architecture.gpuBody}</p>
            </article>
            <article className="crate-card">
              <h3 className="security-card-title">
                {t.architecture.audioHeading}
              </h3>
              <p className="crate-desc">{t.architecture.audioBody}</p>
            </article>
            <article className="crate-card" style={{ gridColumn: '1 / -1' }}>
              <h3 className="security-card-title">
                {t.architecture.storageHeading}
              </h3>
              <p className="crate-desc">{t.architecture.storageBody}</p>
            </article>
          </div>
        </div>
      </div>

      <div
        style={{
          display: 'flex',
          flexDirection: 'column',
          gap: 'var(--s4)',
          paddingTop: 'var(--s8)',
          borderTop: '1px solid var(--border)',
          minWidth: 0,
        }}
      >
        <div>
          <h3 style={{ fontSize: '24px' }}>{t.architecture.cratesHeading}</h3>
          <p className="section-lead" style={{ marginTop: 'var(--s1)' }}>
            {t.architecture.cratesSubtitle}
          </p>
        </div>

        <div
          className="table-scroll"
          tabIndex={0}
          aria-label={
            lang === 'de'
              ? 'Rust-Workspace-Crates und Sicherheitsgrenzen'
              : 'Rust workspace crates and security boundaries'
          }
        >
          <table className="data-table">
            <thead>
              <tr>
                <th scope="col">Crate</th>
                <th scope="col">{lang === 'de' ? 'Ebene' : 'Layer'}</th>
                <th scope="col">{lang === 'de' ? 'Lizenz' : 'License'}</th>
                <th scope="col">
                  {lang === 'de' ? 'Verantwortung' : 'Responsibilities'}
                </th>
                <th scope="col">
                  {lang === 'de' ? 'Sicherheitsgrenze' : 'Security Boundary'}
                </th>
              </tr>
            </thead>
            <tbody>
              {WORKSPACE_CRATES.map((crate) => (
                <tr key={crate.path}>
                  <td style={{ minWidth: '165px' }}>
                    <div className="crate-name">{crate.packageName}</div>
                    <div className="crate-path">{crate.path}</div>
                  </td>
                  <td className="mono-cell">
                    {getLayerLabel(crate.layer, lang)}
                  </td>
                  <td className="mono-cell">{crate.license}</td>
                  <td style={{ minWidth: '240px', color: 'var(--ink-2)' }}>
                    {crate.responsibilities[lang]}
                  </td>
                  <td style={{ minWidth: '260px' }}>
                    <div style={{ color: 'var(--ink)', marginBottom: '4px' }}>
                      {crate.securityBoundary[lang]}
                    </div>
                    <div style={{ fontSize: '12px', color: 'var(--ink-3)' }}>
                      {crate.unsafePolicy[lang]}
                    </div>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>

      <div
        style={{
          display: 'flex',
          flexDirection: 'column',
          gap: 'var(--s4)',
          paddingTop: 'var(--s8)',
          borderTop: '1px solid var(--border)',
        }}
      >
        <div className="section-head">
          <div>
            <h3 style={{ fontSize: '24px' }}>
              {t.architecture.benchmarksHeading}
            </h3>
            <p className="section-lead" style={{ marginTop: 'var(--s1)' }}>
              {t.architecture.benchmarksSubtitle}
            </p>
          </div>
          <span className="status-tag status-warn">
            <Gauge size={13} aria-hidden="true" />
            {lang === 'de'
              ? 'Nur V2/V3-Zielwerte'
              : 'V2/V3 TARGET Budgets Only'}
          </span>
        </div>

        <div className="notice-banner is-warn" role="note">
          <Gauge
            size={18}
            className="policy-banner-icon"
            style={{ color: 'var(--status-warn)' }}
            aria-hidden="true"
          />
          <div className="policy-banner-content">
            <p className="policy-banner-title">
              {lang === 'de'
                ? 'Technische Zielbudgets (noch nicht gemessen)'
                : 'Engineering target budgets (unmeasured)'}
            </p>
            <p className="policy-banner-text">
              {BENCHMARK_METHODOLOGY_NOTE[lang]}
            </p>
          </div>
        </div>

        <div
          className="table-scroll"
          tabIndex={0}
          aria-label={
            lang === 'de'
              ? 'Leistungs-Zielbudgets aus der V2/V3-Spezifikation'
              : 'Performance target budgets from the V2/V3 specification'
          }
        >
          <table className="data-table">
            <thead>
              <tr>
                <th scope="col">{lang === 'de' ? 'Metrik' : 'Metric'}</th>
                <th scope="col">
                  {lang === 'de' ? 'Zielbudget (V2/V3)' : 'Target Budget (V2/V3)'}
                </th>
                <th scope="col">{lang === 'de' ? 'Messstatus' : 'Status'}</th>
                <th scope="col">
                  {lang === 'de' ? 'Messmethodik & Hinweise' : 'Methodology & Notes'}
                </th>
              </tr>
            </thead>
            <tbody>
              {PERFORMANCE_BUDGET_TARGETS.map((budget) => (
                <tr key={budget.id}>
                  <td style={{ fontWeight: 600, minWidth: '190px' }}>
                    {budget.metric[lang]}
                  </td>
                  <td className="mono-cell" style={{ minWidth: '210px', color: 'var(--ink)' }}>
                    {budget.target[lang]}
                  </td>
                  <td className="mono-cell" style={{ color: 'var(--ink-2)' }}>
                    {budget.measured
                      ? budget.measured.value
                      : lang === 'de'
                        ? 'Zielwert (Messung offen)'
                        : 'Target (unmeasured)'}
                  </td>
                  <td style={{ color: 'var(--ink-2)', minWidth: '240px' }}>
                    {budget.notes[lang]}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>

      <div
        style={{
          display: 'flex',
          flexDirection: 'column',
          gap: 'var(--s6)',
          paddingTop: 'var(--s8)',
          borderTop: '1px solid var(--border)',
        }}
      >
        <div>
          <h3 style={{ fontSize: '24px' }}>{t.architecture.securityHeading}</h3>
          <p className="section-lead" style={{ marginTop: 'var(--s1)' }}>
            {t.architecture.securitySubtitle}
          </p>
        </div>

        <div className="security-list">
          {SECURITY_CONTROLS.map((control) => (
            <article key={control.id} className="security-item">
              <div
                style={{
                  display: 'flex',
                  flexWrap: 'wrap',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 'var(--s2)',
                }}
              >
                <h4
                  className="security-card-title"
                  style={{
                    display: 'inline-flex',
                    alignItems: 'center',
                    gap: 'var(--s2)',
                  }}
                >
                  <span style={{ color: 'var(--accent-text)', display: 'inline-flex' }}>
                    <SecurityControlIcon category={control.category} />
                  </span>
                  <span>{control.title[lang]}</span>
                </h4>
                <span className="track-codec-pill">
                  {getEnforcementLabel(control.enforcement, lang)}
                </span>
              </div>
              <p className="security-card-body">{control.description[lang]}</p>
              <div className="mono-cell" style={{ color: 'var(--ink-3)' }}>
                {control.crateRef}
              </div>
            </article>
          ))}
        </div>

        <div className="crate-grid">
          {TECH_STACK.map((item) => (
            <div key={item.area.en} className="crate-card">
              <span className="diagnostic-k">{item.area[lang]}</span>
              <strong
                className="mono"
                style={{ color: 'var(--ink)', fontSize: '13px' }}
              >
                {item.technology}
              </strong>
              <p className="crate-desc">{item.notes[lang]}</p>
            </div>
          ))}
        </div>
      </div>
    </section>
  );
}
