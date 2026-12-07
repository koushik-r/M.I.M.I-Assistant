(() => {
  const THEMES = ['graphite', 'arctic', 'forest', 'plum'];
  const root = document.documentElement;
  const apply = (t) => {
    if (!THEMES.includes(t)) return;
    root.dataset.theme = t;
    try { localStorage.setItem('wm-theme', t); } catch { /* storage not available */ }
  };
  try { apply(localStorage.getItem('wm-theme')); } catch { /* first run */ }
  if (!root.dataset.theme) root.dataset.theme = 'graphite';
  window.applyTheme = apply;
  if (window.uiPrefs) {
    window.uiPrefs.get().then((p) => p && apply(p.theme)).catch(() => {});
    window.uiPrefs.onChange((p) => p && apply(p.theme));
  }
})();
