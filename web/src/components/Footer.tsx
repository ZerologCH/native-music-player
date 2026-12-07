import { useI18n } from '../lib/i18n';

export function Footer() {
  const { lang, t } = useI18n();
  const isDe = lang === 'de';

  return (
    <footer className="site-footer">
      <div className="footer-inner">
        <div className="footer-brand">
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
          <span>
            ZeroLog Native Music Player · {t.footer.mitNotice} ·{' '}
            {isDe ? 'Keine Telemetrie' : 'Zero telemetry'}
          </span>
        </div>

        <nav className="footer-links" aria-label={isDe ? 'Fusszeilen-Links' : 'Footer links'}>
          <a href="/public-good" className="footer-link">
            {t.footer.publicGood}
          </a>
          <a href="./assets/photos/CREDITS.md" className="footer-link">
            {isDe ? 'CC0-Fotonachweise' : 'CC0 photo credits'}
          </a>
          <a href="mailto:info@zerolog.ch" className="footer-link">
            info@zerolog.ch
          </a>
        </nav>
      </div>
    </footer>
  );
}

export default Footer;
