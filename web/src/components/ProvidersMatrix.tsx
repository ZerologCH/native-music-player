import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import {
  Ban,
  CheckCircle2,
  ExternalLink,
  FileText,
  Globe,
  HardDrive,
  Lock,
  Search,
  Server,
  ShieldAlert,
  ShieldCheck,
  Sliders,
  X,
} from 'lucide-react';
import {
  getProviderGateCounts,
  PROVIDERS,
  type GateStatus,
  type ProviderId,
  type ProviderRecord,
} from '../data/providers';
import { useI18n, type Lang } from '../lib/i18n';

export type ProviderFilterKey =
  | 'all'
  | 'ready'
  | 'self-hosted'
  | 'external'
  | 'blocked';

export interface ProvidersMatrixProps {
  selectedAdrId?: string | null;
  onSelectAdr?: (providerId: ProviderId | null) => void;
}

function matchesFilter(
  provider: ProviderRecord,
  filter: ProviderFilterKey,
): boolean {
  switch (filter) {
    case 'all':
      return true;
    case 'ready':
      return provider.gateStatus === 'ready';
    case 'self-hosted':
      return provider.gateStatus === 'user-server';
    case 'external':
      return provider.gateStatus === 'external-only';
    case 'blocked':
      return (
        provider.gateStatus === 'blocked' ||
        provider.gateStatus === 'requires-approval'
      );
  }
}

function getGateLabel(status: GateStatus, lang: Lang): string {
  switch (status) {
    case 'ready':
      return lang === 'de' ? 'Bereit (Nativ)' : 'Ready (Native)';
    case 'user-server':
      return 'Self-Hosted';
    case 'external-only':
      return lang === 'de' ? 'Nur extern' : 'External Only';
    case 'requires-approval':
      return lang === 'de' ? 'Freigabe erforderlich' : 'Requires Approval';
    case 'blocked':
      return lang === 'de' ? 'Blockiert' : 'Blocked';
  }
}

function getGateTagClass(status: GateStatus): string {
  switch (status) {
    case 'ready':
      return 'status-tag status-ready';
    case 'user-server':
      return 'status-tag status-user-server';
    case 'external-only':
      return 'status-tag status-external-only';
    case 'requires-approval':
      return 'status-tag status-requires-approval';
    case 'blocked':
      return 'status-tag status-blocked';
  }
}

function GateIndicatorIcon({ status }: { status: GateStatus }) {
  switch (status) {
    case 'ready':
      return <CheckCircle2 size={13} aria-hidden="true" />;
    case 'user-server':
      return <Server size={13} aria-hidden="true" />;
    case 'external-only':
      return <ExternalLink size={13} aria-hidden="true" />;
    case 'requires-approval':
      return <ShieldAlert size={13} aria-hidden="true" />;
    case 'blocked':
      return <Ban size={13} aria-hidden="true" />;
  }
}

function findProviderByAdrOrId(
  selectedId: string | null | undefined,
): ProviderRecord | null {
  if (!selectedId) {
    return null;
  }
  const normalized = selectedId.trim().toLowerCase();
  return (
    PROVIDERS.find(
      (provider) =>
        provider.id.toLowerCase() === normalized ||
        provider.adrId.toLowerCase() === normalized,
    ) ?? null
  );
}

export function ProvidersMatrix({
  selectedAdrId,
  onSelectAdr,
}: ProvidersMatrixProps) {
  const { lang, t } = useI18n();
  const [filter, setFilter] = useState<ProviderFilterKey>('all');
  const [searchQuery, setSearchQuery] = useState('');
  const [internalSelectedId, setInternalSelectedId] =
    useState<ProviderId | null>(null);

  const isControlled = selectedAdrId !== undefined;
  const effectiveSelectedId = isControlled ? selectedAdrId : internalSelectedId;
  const activeAdrProvider = useMemo(
    () => findProviderByAdrOrId(effectiveSelectedId),
    [effectiveSelectedId],
  );

  const closeButtonRef = useRef<HTMLButtonElement | null>(null);
  const lastTriggerRef = useRef<HTMLElement | null>(null);

  const selectProviderAdr = useCallback(
    (providerId: ProviderId | null) => {
      if (providerId !== null && typeof document !== 'undefined') {
        const activeEl = document.activeElement;
        if (activeEl instanceof HTMLElement) {
          lastTriggerRef.current = activeEl;
        }
      }
      if (!isControlled) {
        setInternalSelectedId(providerId);
      }
      onSelectAdr?.(providerId);
    },
    [isControlled, onSelectAdr],
  );

  const handleCloseDrawer = useCallback(() => {
    selectProviderAdr(null);
    const previousTrigger = lastTriggerRef.current;
    if (previousTrigger && previousTrigger.isConnected) {
      requestAnimationFrame(() => {
        previousTrigger.focus();
      });
    }
  }, [selectProviderAdr]);

  useEffect(() => {
    if (!activeAdrProvider) {
      return undefined;
    }

    const frame = requestAnimationFrame(() => {
      closeButtonRef.current?.focus();
    });

    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        handleCloseDrawer();
      }
    };

    document.addEventListener('keydown', onKeyDown);
    return () => {
      cancelAnimationFrame(frame);
      document.removeEventListener('keydown', onKeyDown);
    };
  }, [activeAdrProvider, handleCloseDrawer]);

  const counts = useMemo(() => getProviderGateCounts(), []);
  const blockedTotal = counts.blocked + counts.requiresApproval;

  const filterTabs: readonly {
    readonly key: ProviderFilterKey;
    readonly label: string;
    readonly count: number;
  }[] = useMemo(
    () => [
      {
        key: 'all',
        label: lang === 'de' ? 'Alle' : 'All',
        count: counts.total,
      },
      {
        key: 'ready',
        label: lang === 'de' ? 'Bereit' : 'Ready',
        count: counts.ready,
      },
      {
        key: 'self-hosted',
        label: 'Self-hosted',
        count: counts.userServer,
      },
      {
        key: 'external',
        label: lang === 'de' ? 'Extern' : 'External',
        count: counts.externalOnly,
      },
      {
        key: 'blocked',
        label: lang === 'de' ? 'Blockiert / Freigabe' : 'Blocked / Gated',
        count: blockedTotal,
      },
    ],
    [lang, counts, blockedTotal],
  );

  const filteredProviders = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return PROVIDERS.filter((provider) => {
      if (!matchesFilter(provider, filter)) {
        return false;
      }
      if (!q) {
        return true;
      }
      return (
        provider.name.toLowerCase().includes(q) ||
        provider.id.toLowerCase().includes(q) ||
        provider.adrId.toLowerCase().includes(q) ||
        provider.playbackBackend.toLowerCase().includes(q) ||
        provider.authModel[lang].toLowerCase().includes(q) ||
        provider.gateSummary[lang].toLowerCase().includes(q)
      );
    });
  }, [filter, searchQuery, lang]);

  const inspectLabel = lang === 'de' ? 'ADR prüfen' : 'Inspect ADR';

  return (
    <section
      id="providers"
      aria-labelledby="providers-heading"
      className="section-block"
    >
      <div className="section-head">
        <div>
          <h2 id="providers-heading" className="section-title">
            {t.providers.heading}
          </h2>
          <p className="section-lead" style={{ marginTop: 'var(--s2)' }}>
            {t.providers.subtitle}
          </p>
        </div>

        <div
          style={{
            display: 'flex',
            flexWrap: 'wrap',
            alignItems: 'center',
            gap: 'var(--s2)',
          }}
          aria-label={lang === 'de' ? 'Provider-Übersicht' : 'Provider counts'}
        >
          <span className="status-tag status-ready">
            <CheckCircle2 size={13} aria-hidden="true" />
            {counts.ready} {lang === 'de' ? 'Bereit' : 'Ready'}
          </span>
          <span className="status-tag status-user-server">
            <Server size={13} aria-hidden="true" />
            {counts.userServer} Self-hosted
          </span>
          <span className="status-tag status-external-only">
            <ExternalLink size={13} aria-hidden="true" />
            {counts.externalOnly} {lang === 'de' ? 'Extern' : 'External'}
          </span>
          <span className="status-tag status-blocked">
            <Ban size={13} aria-hidden="true" />
            {blockedTotal} {lang === 'de' ? 'Blockiert / Freigabe' : 'Blocked / Gated'}
          </span>
        </div>
      </div>

      <div className="notice-banner" role="note">
        <ShieldCheck
          size={18}
          className="policy-banner-icon"
          aria-hidden="true"
        />
        <div className="policy-banner-content">
          <p className="policy-banner-title">
            {t.providers.complianceBannerTitle}
          </p>
          <p className="policy-banner-text">
            {t.providers.complianceBannerBody}
          </p>
        </div>
      </div>

      <div className="filter-bar">
        <div
          className="segmented-tabs"
          role="group"
          aria-label={
            lang === 'de'
              ? 'Provider nach Gate-Status filtern'
              : 'Filter providers by gate status'
          }
        >
          {filterTabs.map((tab) => {
            const active = filter === tab.key;
            return (
              <button
                key={tab.key}
                type="button"
                data-filter={tab.key}
                className={`segmented-tab${active ? ' is-active' : ''}`}
                aria-pressed={active}
                onClick={() => setFilter(tab.key)}
              >
                <span>{tab.label}</span>
                <span
                  className="mono"
                  style={{
                    fontSize: '12px',
                    opacity: active ? 0.9 : 0.75,
                  }}
                >
                  {tab.count}
                </span>
              </button>
            );
          })}
        </div>

        <div className="player-search-wrap" style={{ marginLeft: 'auto' }}>
          <Search
            size={15}
            className="player-search-icon"
            aria-hidden="true"
          />
          <input
            type="search"
            className="player-search-input"
            value={searchQuery}
            onChange={(event) => setSearchQuery(event.target.value)}
            placeholder={t.providers.searchPlaceholder}
            aria-label={t.providers.searchPlaceholder}
          />
        </div>
      </div>

      <div
        className="table-scroll"
        tabIndex={0}
        aria-label={
          lang === 'de'
            ? 'Tabelle der 14 Musik-Provider und Policy-Gates'
            : 'Table of 14 music providers and policy gates'
        }
      >
        <table className="providers-table">
          <thead>
            <tr>
              <th scope="col">{t.providers.colProvider}</th>
              <th scope="col">{t.providers.colPolicyStatus}</th>
              <th scope="col">{t.providers.colPlaybackMode}</th>
              <th scope="col">{t.providers.colAuth}</th>
              <th scope="col">{t.providers.colDspCache}</th>
              <th scope="col">{t.providers.colAdr}</th>
            </tr>
          </thead>
          <tbody>
            {filteredProviders.length === 0 ? (
              <tr>
                <td
                  colSpan={6}
                  style={{
                    textAlign: 'center',
                    padding: 'var(--s8) var(--s4)',
                    color: 'var(--ink-2)',
                  }}
                >
                  {t.providers.noMatch}
                </td>
              </tr>
            ) : (
              filteredProviders.map((provider) => {
                const isSelected = activeAdrProvider?.id === provider.id;
                return (
                  <tr
                    key={provider.id}
                    data-provider-id={provider.id}
                    data-gate-status={provider.gateStatus}
                    style={
                      isSelected
                        ? { backgroundColor: 'var(--accent-soft)' }
                        : undefined
                    }
                  >
                    <td>
                      <div
                        style={{
                          display: 'flex',
                          flexDirection: 'column',
                          gap: '2px',
                          minWidth: '150px',
                        }}
                      >
                        <strong style={{ color: 'var(--ink)' }}>
                          {provider.name}
                        </strong>
                        <span className="mono-cell">{provider.adrId}</span>
                      </div>
                    </td>

                    <td>
                      <span className={getGateTagClass(provider.gateStatus)}>
                        <GateIndicatorIcon status={provider.gateStatus} />
                        <span>{getGateLabel(provider.gateStatus, lang)}</span>
                      </span>
                    </td>

                    <td>
                      <span className="mono-cell">
                        {provider.playbackBackend}
                      </span>
                    </td>

                    <td style={{ minWidth: '210px', maxWidth: '300px' }}>
                      <span style={{ color: 'var(--ink-2)' }}>
                        {provider.authModel[lang]}
                      </span>
                    </td>

                    <td style={{ minWidth: '190px' }}>
                      <div className="cap-chip-list">
                        <span
                          className={`cap-chip ${provider.dspAllowed ? 'is-yes' : 'is-no'}`}
                        >
                          <Sliders
                            size={11}
                            aria-hidden="true"
                            style={{ marginRight: '4px' }}
                          />
                          DSP:{' '}
                          {provider.dspAllowed
                            ? t.providers.yes
                            : t.providers.no}
                        </span>
                        <span
                          className={`cap-chip ${provider.offlineCache ? 'is-yes' : 'is-no'}`}
                        >
                          <HardDrive
                            size={11}
                            aria-hidden="true"
                            style={{ marginRight: '4px' }}
                          />
                          Cache:{' '}
                          {provider.offlineCache
                            ? t.providers.yes
                            : t.providers.no}
                        </span>
                      </div>
                    </td>

                    <td>
                      <button
                        type="button"
                        className={`btn-ghost${isSelected ? ' is-active' : ''}`}
                        onClick={() => selectProviderAdr(provider.id)}
                        aria-haspopup="dialog"
                        aria-expanded={isSelected}
                        aria-label={`${inspectLabel}: ${provider.name} (${provider.adrId})`}
                      >
                        <FileText size={14} aria-hidden="true" />
                        <span>{inspectLabel}</span>
                      </button>
                    </td>
                  </tr>
                );
              })
            )}
          </tbody>
        </table>
      </div>

      {activeAdrProvider ? (
        <div
          className="drawer-backdrop"
          onClick={(event) => {
            if (event.target === event.currentTarget) {
              handleCloseDrawer();
            }
          }}
        >
          <div
            className="adr-drawer"
            role="dialog"
            aria-modal="true"
            aria-labelledby="adr-drawer-title"
            aria-describedby="adr-drawer-summary"
          >
            <div className="drawer-header">
              <div>
                <div
                  style={{
                    display: 'flex',
                    flexWrap: 'wrap',
                    alignItems: 'center',
                    gap: 'var(--s2)',
                    marginBottom: 'var(--s2)',
                  }}
                >
                  <span className="mono-cell">{activeAdrProvider.adrId}</span>
                  <span
                    className={getGateTagClass(activeAdrProvider.gateStatus)}
                  >
                    <GateIndicatorIcon status={activeAdrProvider.gateStatus} />
                    <span>
                      {getGateLabel(activeAdrProvider.gateStatus, lang)}
                    </span>
                  </span>
                </div>
                <h3 id="adr-drawer-title" className="drawer-title">
                  {lang === 'de'
                    ? `${activeAdrProvider.name}: ${t.providers.adrDrawerTitle}`
                    : `${activeAdrProvider.name} — ${t.providers.adrDrawerTitle}`}
                </h3>
                <p id="adr-drawer-summary" className="drawer-subtitle mono">
                  {activeAdrProvider.adrFile} · {activeAdrProvider.adrDate}
                </p>
              </div>
              <button
                ref={closeButtonRef}
                type="button"
                className="icon-btn"
                onClick={handleCloseDrawer}
                aria-label={t.providers.closeAdr}
              >
                <X size={16} aria-hidden="true" />
              </button>
            </div>

            <div className="drawer-body">
              <div className="adr-section">
                <h3>
                  {lang === 'de'
                    ? 'Gate-Status & Zusammenfassung'
                    : 'Gate Status & Summary'}
                </h3>
                <p>{activeAdrProvider.gateSummary[lang]}</p>
              </div>

              <div className="adr-section">
                <h3>
                  {lang === 'de'
                    ? 'Wiedergabe-Backend & Pfad'
                    : 'Playback Backend & Path'}
                </h3>
                <p style={{ marginBottom: 'var(--s2)' }}>
                  <span className="mono-cell">
                    {activeAdrProvider.playbackBackend}
                  </span>
                </p>
                <p>{activeAdrProvider.plannedPath[lang]}</p>
              </div>

              <div className="adr-section">
                <h3>{lang === 'de' ? 'Authentifizierung' : 'Authentication'}</h3>
                <p>{activeAdrProvider.authModel[lang]}</p>
              </div>

              <div className="adr-section">
                <h3>
                  <Globe
                    size={14}
                    aria-hidden="true"
                    style={{
                      display: 'inline',
                      verticalAlign: '-2px',
                      marginRight: '6px',
                    }}
                  />
                  {lang === 'de'
                    ? 'Region Schweiz (CH)'
                    : 'Switzerland (CH) Region Note'}
                </h3>
                <p>{activeAdrProvider.regionCh[lang]}</p>
              </div>

              <div className="adr-section">
                <h3>{lang === 'de' ? 'Abonnement' : 'Subscription'}</h3>
                <p>{activeAdrProvider.subscription[lang]}</p>
              </div>

              <div className="adr-section">
                <h3>
                  {lang === 'de'
                    ? 'Quotas & Rate-Limits'
                    : 'Quotas & Rate Limits'}
                </h3>
                <p>{activeAdrProvider.quotas[lang]}</p>
              </div>

              <div className="adr-section">
                <h3>
                  {lang === 'de'
                    ? 'Cache-, DSP- & Branding-Regel'
                    : 'Cache, DSP & Branding Rule'}
                </h3>
                <p>{activeAdrProvider.cacheAndBranding[lang]}</p>
              </div>

              <div className="adr-section">
                <h3>
                  <Lock
                    size={14}
                    aria-hidden="true"
                    style={{
                      display: 'inline',
                      verticalAlign: '-2px',
                      marginRight: '6px',
                    }}
                  />
                  {lang === 'de' ? 'Mehrdienst-Regel' : 'Multi-Service Rule'}
                </h3>
                <p>{activeAdrProvider.multiServiceRule[lang]}</p>
              </div>

              <div className="adr-section">
                <h3>{t.providers.colCapabilities}</h3>
                <div className="cap-chip-list">
                  {(
                    [
                      ['search', activeAdrProvider.search, t.providers.capabilityLabels.search],
                      ['library', activeAdrProvider.library, t.providers.capabilityLabels.library],
                      ['playlists', activeAdrProvider.playlists, t.providers.capabilityLabels.playlists],
                      ['seek', activeAdrProvider.seek, t.providers.capabilityLabels.seek],
                      ['dsp', activeAdrProvider.dspAllowed, t.providers.capabilityLabels.dspAllowed],
                      ['cache', activeAdrProvider.offlineCache, t.providers.capabilityLabels.offlineCache],
                      [
                        'multiQueue',
                        activeAdrProvider.multiServiceQueueAllowed,
                        t.providers.capabilityLabels.multiServiceQueue,
                      ],
                    ] as const
                  ).map(([key, allowed, label]) => (
                    <span
                      key={key}
                      className={`cap-chip ${allowed ? 'is-yes' : 'is-no'}`}
                    >
                      {label}: {allowed ? t.providers.yes : t.providers.no}
                    </span>
                  ))}
                </div>
              </div>

              <div className="adr-section">
                <h3>
                  {lang === 'de' ? 'Offizielle Quellen' : 'Official Sources'}
                </h3>
                <ul>
                  {activeAdrProvider.officialSources.map((source) => (
                    <li key={source.url}>
                      <a
                        href={source.url}
                        target="_blank"
                        rel="noopener noreferrer"
                        style={{
                          display: 'inline-flex',
                          alignItems: 'center',
                          gap: '5px',
                        }}
                      >
                        <span>{source.label}</span>
                        <ExternalLink size={12} aria-hidden="true" />
                      </a>
                    </li>
                  ))}
                </ul>
              </div>

              <div className="adr-section">
                <h3>{lang === 'de' ? 'ADR-Dateipfad' : 'ADR File Path'}</h3>
                <p className="mono-cell">{activeAdrProvider.adrFile}</p>
              </div>
            </div>

            <div className="drawer-footer">
              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 'var(--s3)',
                  flexWrap: 'wrap',
                }}
              >
                <span>
                  {lang === 'de'
                    ? 'Drücken Sie Escape oder klicken Sie ausserhalb zum Schliessen.'
                    : 'Press Escape or click outside to close.'}
                </span>
                <button
                  type="button"
                  className="btn-secondary"
                  onClick={handleCloseDrawer}
                >
                  {lang === 'de' ? 'Schliessen' : 'Close'}
                </button>
              </div>
            </div>
          </div>
        </div>
      ) : null}
    </section>
  );
}
