import { useEffect, useRef, useState, type MouseEvent } from 'react';
import { Menu, Moon, Sun, X } from 'lucide-react';
import { useI18n } from '../lib/i18n';
import { useTheme } from '../lib/theme';

export interface HeaderProps {
  activeSection?: string;
  onNavigate?: (id: string) => void;
}

interface NavItem {
  readonly id: 'player' | 'providers' | 'architecture' | 'downloads';
  readonly href: string;
  readonly label: { readonly en: string; readonly de: string };
}

const NAV_ITEMS: readonly NavItem[] = [
  { id: 'player', href: '#player', label: { en: 'Player', de: 'Player' } },
  { id: 'providers', href: '#providers', label: { en: 'Providers', de: 'Provider' } },
  { id: 'architecture', href: '#architecture', label: { en: 'Architecture', de: 'Architektur' } },
  { id: 'downloads', href: '#downloads', label: { en: 'Downloads', de: 'Downloads' } },
];

const FOCUSABLE_SELECTOR =
  'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

function BrandMark() {
  return (
    <svg
      width="28"
      height="28"
      viewBox="0 0 28 28"
      fill="none"
      aria-hidden="true"
      className="brand-icon"
    >
      <rect
        x="1.5"
        y="1.5"
        width="25"
        height="25"
        rx="5"
        stroke="currentColor"
        strokeWidth="1.5"
      />
      <path
        d="M6.5 9.5H13.5L6.5 18.5H13.5"
        stroke="currentColor"
        strokeWidth="1.75"
        strokeLinecap="square"
        strokeLinejoin="miter"
      />
      <path
        d="M16.5 9.5V18.5H21.5"
        stroke="currentColor"
        strokeWidth="1.75"
        strokeLinecap="square"
        strokeLinejoin="miter"
      />
    </svg>
  );
}

export function Header({ activeSection = 'player', onNavigate }: HeaderProps = {}) {
  const { lang, setLang, t } = useI18n();
  const { resolvedTheme, toggleTheme } = useTheme();
  const [mobileOpen, setMobileOpen] = useState(false);

  const menuBtnRef = useRef<HTMLButtonElement | null>(null);
  const closeBtnRef = useRef<HTMLButtonElement | null>(null);
  const drawerRef = useRef<HTMLDivElement | null>(null);
  const wasOpenRef = useRef(false);

  useEffect(() => {
    if (typeof window === 'undefined' || typeof document === 'undefined') {
      return undefined;
    }

    if (!mobileOpen) {
      if (wasOpenRef.current) {
        wasOpenRef.current = false;
        const trigger = menuBtnRef.current;
        if (trigger && trigger.isConnected) {
          trigger.focus();
        }
      }
      return undefined;
    }

    wasOpenRef.current = true;
    const previousOverflow = document.body.style.overflow;
    document.body.style.overflow = 'hidden';

    const focusFrame = window.requestAnimationFrame(() => {
      closeBtnRef.current?.focus();
    });

    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.key === 'Escape') {
        event.preventDefault();
        setMobileOpen(false);
        return;
      }

      if (event.key === 'Tab') {
        const drawer = drawerRef.current;
        if (!drawer) {
          return;
        }
        const focusables = Array.from(
          drawer.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR),
        ).filter((el) => !el.hasAttribute('disabled') && el.tabIndex !== -1);

        if (focusables.length === 0) {
          event.preventDefault();
          return;
        }

        const first = focusables[0];
        const last = focusables[focusables.length - 1];
        const active = document.activeElement as HTMLElement | null;

        if (event.shiftKey) {
          if (!active || active === first || !drawer.contains(active)) {
            event.preventDefault();
            last.focus();
          }
        } else if (!active || active === last || !drawer.contains(active)) {
          event.preventDefault();
          first.focus();
        }
      }
    };

    window.addEventListener('keydown', onKeyDown);
    return () => {
      window.cancelAnimationFrame(focusFrame);
      document.body.style.overflow = previousOverflow;
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [mobileOpen]);

  const handleNavClick = (event: MouseEvent<HTMLAnchorElement>, id: string): void => {
    setMobileOpen(false);
    if (onNavigate) {
      event.preventDefault();
      onNavigate(id);
    }
  };

  const handleLangToggle = (): void => {
    setLang(lang === 'en' ? 'de' : 'en');
  };

  const isDark = resolvedTheme === 'dark';
  const themeActionLabel = isDark ? t.nav.switchThemeToLight : t.nav.switchThemeToDark;
  const themeDisplayLabel = isDark ? t.nav.themeDark : t.nav.themeLight;

  return (
    <>
      <a href="#main-content" className="skip-link">
        {t.skipToContent}
      </a>

      <header className="site-header">
        <div className="header-inner">
          <a
            href="#player"
            className="brand-btn"
            onClick={(event) => handleNavClick(event, 'player')}
          >
            <BrandMark />
            <span className="brand-wordmark">
              <span className="brand-name">Native Music Player</span>
              <span className="brand-divider" aria-hidden="true" />
              <span className="brand-sub">MIT</span>
            </span>
          </a>

          <nav className="desktop-nav" aria-label={t.nav.primaryNavAria}>
            {NAV_ITEMS.map((item) => {
              const isActive = activeSection === item.id;
              return (
                <a
                  key={item.id}
                  href={item.href}
                  className={`nav-pill-item${isActive ? ' is-active' : ''}`}
                  aria-current={isActive ? 'location' : undefined}
                  onClick={(event) => handleNavClick(event, item.id)}
                >
                  {item.label[lang]}
                </a>
              );
            })}
          </nav>

          <div className="header-actions">
            <a href="/public-good" className="header-link header-desktop-only">
              {t.nav.publicGood}
            </a>

            <button
              type="button"
              className="lang-toggle-btn"
              onClick={handleLangToggle}
              aria-label={t.nav.switchLang}
            >
              <span className={lang === 'en' ? 'lang-active' : 'lang-inactive'}>EN</span>
              <span className="lang-sep" aria-hidden="true">
                /
              </span>
              <span className={lang === 'de' ? 'lang-active' : 'lang-inactive'}>DE</span>
            </button>

            <button
              type="button"
              className="theme-cycle-btn"
              onClick={toggleTheme}
              aria-label={themeActionLabel}
              aria-pressed={isDark}
            >
              {isDark ? (
                <Moon size={15} aria-hidden="true" />
              ) : (
                <Sun size={15} aria-hidden="true" />
              )}
              <span className="theme-cycle-label">{themeDisplayLabel}</span>
            </button>

            <button
              ref={menuBtnRef}
              type="button"
              className="icon-btn mobile-menu-btn"
              onClick={() => setMobileOpen((prev) => !prev)}
              aria-expanded={mobileOpen}
              aria-controls="mobile-nav-drawer"
              aria-label={mobileOpen ? t.nav.closeMenu : t.nav.openMenu}
            >
              {mobileOpen ? <X size={18} aria-hidden="true" /> : <Menu size={18} aria-hidden="true" />}
            </button>
          </div>
        </div>
      </header>

      {mobileOpen && (
        <div
          className="mobile-drawer-backdrop"
          role="presentation"
          onClick={() => setMobileOpen(false)}
        >
          <div
            ref={drawerRef}
            id="mobile-nav-drawer"
            className="mobile-drawer"
            role="dialog"
            aria-modal="true"
            aria-label={t.nav.primaryNavAria}
            onClick={(event) => event.stopPropagation()}
          >
            <div className="mobile-drawer-header">
              <div className="mobile-drawer-brand">
                <BrandMark />
                <span className="brand-name">Native Music Player</span>
              </div>
              <button
                ref={closeBtnRef}
                type="button"
                className="icon-btn"
                onClick={() => setMobileOpen(false)}
                aria-label={t.nav.closeMenu}
              >
                <X size={18} aria-hidden="true" />
              </button>
            </div>

            <nav className="mobile-drawer-nav" aria-label={t.nav.primaryNavAria}>
              {NAV_ITEMS.map((item) => {
                const isActive = activeSection === item.id;
                return (
                  <a
                    key={item.id}
                    href={item.href}
                    className={`mobile-drawer-item${isActive ? ' is-active' : ''}`}
                    aria-current={isActive ? 'location' : undefined}
                    onClick={(event) => handleNavClick(event, item.id)}
                  >
                    {item.label[lang]}
                  </a>
                );
              })}
            </nav>

            <div className="mobile-drawer-footer">
              <a
                href="/public-good"
                className="mobile-drawer-item"
                onClick={() => setMobileOpen(false)}
              >
                {t.nav.publicGood}
              </a>
            </div>
          </div>
        </div>
      )}
    </>
  );
}

export default Header;
