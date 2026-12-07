import {
  createContext,
  createElement,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from 'react';

export type ThemePreference = 'system' | 'light' | 'dark';
export type ResolvedTheme = 'light' | 'dark';
export type Theme = ResolvedTheme;

export const THEME_STORAGE_KEY = 'zl_nmp_theme';
export const THEME_INIT_SYNC_KEY = 'zl-theme';

const LIGHT_MEDIA_QUERY = '(prefers-color-scheme: light)';
const THEME_CHANGE_EVENT = 'zl-nmp-theme-change';

function isThemePreference(value: string | null): value is ThemePreference {
  return value === 'system' || value === 'light' || value === 'dark';
}

export function getSystemTheme(): ResolvedTheme {
  if (
    typeof window !== 'undefined' &&
    typeof window.matchMedia === 'function' &&
    window.matchMedia(LIGHT_MEDIA_QUERY).matches
  ) {
    return 'light';
  }
  return 'dark';
}

export function resolveTheme(preference: ThemePreference): ResolvedTheme {
  if (preference === 'system') {
    return getSystemTheme();
  }
  return preference;
}

export function getInitialThemePreference(): ThemePreference {
  if (typeof window === 'undefined') {
    return 'dark';
  }
  try {
    const stored = window.localStorage.getItem(THEME_STORAGE_KEY);
    if (isThemePreference(stored)) {
      return stored;
    }
    // Fall back to shared ZeroLog theme-init key if previously set on this origin.
    const legacy = window.localStorage.getItem(THEME_INIT_SYNC_KEY);
    if (legacy === 'dark' || legacy === 'light') {
      return legacy;
    }
  } catch {
    // Ignore storage access errors in restricted browsing contexts.
  }
  return 'dark';
}

export function getInitialTheme(): ResolvedTheme {
  return resolveTheme(getInitialThemePreference());
}

export function applyThemePreference(
  preference: ThemePreference,
  persist = true,
): ResolvedTheme {
  const resolved = resolveTheme(preference);
  if (typeof document !== 'undefined') {
    document.documentElement.classList.toggle('dark', resolved === 'dark');
    document.documentElement.setAttribute('data-theme', resolved);
    document.documentElement.setAttribute('data-theme-preference', preference);
  }
  if (persist && typeof window !== 'undefined') {
    try {
      window.localStorage.setItem(THEME_STORAGE_KEY, preference);
      // Keep public/theme-init.js in sync for zero-flash hydration on reload.
      if (preference === 'system') {
        window.localStorage.removeItem(THEME_INIT_SYNC_KEY);
      } else {
        window.localStorage.setItem(THEME_INIT_SYNC_KEY, preference);
      }
    } catch {
      // Ignore storage access errors in restricted browsing contexts.
    }
  }
  return resolved;
}

export function applyTheme(theme: ThemePreference, persist = true): ResolvedTheme {
  return applyThemePreference(theme, persist);
}

export function cycleThemePreference(current: ThemePreference): ThemePreference {
  if (current === 'system') return 'dark';
  if (current === 'dark') return 'light';
  return 'system';
}

export function subscribeSystemTheme(
  listener: (resolved: ResolvedTheme) => void,
): () => void {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
    return () => undefined;
  }
  const mql = window.matchMedia(LIGHT_MEDIA_QUERY);
  const handler = (event: MediaQueryListEvent): void => {
    listener(event.matches ? 'light' : 'dark');
  };
  if (typeof mql.addEventListener === 'function') {
    mql.addEventListener('change', handler);
    return () => mql.removeEventListener('change', handler);
  }
  // Legacy Safari fallback.
  if (typeof mql.addListener === 'function') {
    mql.addListener(handler);
    return () => mql.removeListener(handler);
  }
  return () => undefined;
}

export interface ThemeContextValue {
  preference: ThemePreference;
  resolvedTheme: ResolvedTheme;
  setPreference: (next: ThemePreference) => void;
  cycleTheme: () => void;
  toggleTheme: () => void;
}

const ThemeContext = createContext<ThemeContextValue | null>(null);

function useThemeState(enabled: boolean): ThemeContextValue {
  const [preference, setPreferenceState] = useState<ThemePreference>(() =>
    enabled ? getInitialThemePreference() : 'dark',
  );
  const [resolvedTheme, setResolvedTheme] = useState<ResolvedTheme>(() =>
    enabled ? resolveTheme(getInitialThemePreference()) : 'dark',
  );

  useEffect(() => {
    if (!enabled) {
      return undefined;
    }
    const nextResolved = applyThemePreference(preference, false);
    setResolvedTheme(nextResolved);

    if (preference !== 'system') {
      return undefined;
    }
    return subscribeSystemTheme((sysTheme) => {
      applyThemePreference('system', false);
      setResolvedTheme(sysTheme);
    });
  }, [enabled, preference]);

  useEffect(() => {
    if (!enabled || typeof window === 'undefined') {
      return undefined;
    }
    const onCustomSync = (event: Event): void => {
      const detail = (event as CustomEvent<ThemePreference>).detail;
      if (isThemePreference(detail)) {
        setPreferenceState(detail);
      }
    };
    const onStorage = (event: StorageEvent): void => {
      if (event.key === THEME_STORAGE_KEY && isThemePreference(event.newValue)) {
        setPreferenceState(event.newValue);
      }
    };
    window.addEventListener(THEME_CHANGE_EVENT, onCustomSync);
    window.addEventListener('storage', onStorage);
    return () => {
      window.removeEventListener(THEME_CHANGE_EVENT, onCustomSync);
      window.removeEventListener('storage', onStorage);
    };
  }, [enabled]);

  const setPreference = useCallback((next: ThemePreference) => {
    const nextResolved = applyThemePreference(next, true);
    setPreferenceState(next);
    setResolvedTheme(nextResolved);
    if (typeof window !== 'undefined' && typeof CustomEvent === 'function') {
      window.dispatchEvent(new CustomEvent<ThemePreference>(THEME_CHANGE_EVENT, { detail: next }));
    }
  }, []);

  const cycleTheme = useCallback(() => {
    setPreference(cycleThemePreference(preference));
  }, [preference, setPreference]);

  const toggleTheme = useCallback(() => {
    setPreference(resolvedTheme === 'dark' ? 'light' : 'dark');
  }, [resolvedTheme, setPreference]);

  return useMemo(
    () => ({
      preference,
      resolvedTheme,
      setPreference,
      cycleTheme,
      toggleTheme,
    }),
    [preference, resolvedTheme, setPreference, cycleTheme, toggleTheme],
  );
}

export interface ThemeProviderProps {
  children: ReactNode;
}

export function ThemeProvider({ children }: ThemeProviderProps) {
  const value = useThemeState(true);
  return createElement(ThemeContext.Provider, { value }, children);
}

export function useTheme(): ThemeContextValue {
  const ctx = useContext(ThemeContext);
  const fallback = useThemeState(ctx === null);
  return ctx ?? fallback;
}
