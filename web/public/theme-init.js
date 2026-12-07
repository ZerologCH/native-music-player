(function () {
  var isDark = true;
  var pref = 'dark';
  try {
    var stored = window.localStorage.getItem('zl_nmp_theme');
    if (stored === 'light') {
      pref = 'light';
      isDark = false;
    } else if (stored === 'dark') {
      pref = 'dark';
      isDark = true;
    } else if (stored === 'system') {
      pref = 'system';
      isDark = !(
        window.matchMedia &&
        window.matchMedia('(prefers-color-scheme: light)').matches
      );
    } else {
      var legacy = window.localStorage.getItem('zl-theme');
      if (legacy === 'light') {
        pref = 'light';
        isDark = false;
      } else if (legacy === 'dark') {
        pref = 'dark';
        isDark = true;
      }
    }
  } catch (_err) {
    pref = 'dark';
    isDark = true;
  }
  document.documentElement.classList.toggle('dark', isDark);
  document.documentElement.setAttribute('data-theme', isDark ? 'dark' : 'light');
  document.documentElement.setAttribute('data-theme-preference', pref);
})();
