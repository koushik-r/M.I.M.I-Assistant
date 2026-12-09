/* The guide: a page inside the Work Manager window, next to the Settings gear. */
(() => {
  const layer = document.getElementById('docsLayer');
  const settings = document.getElementById('settingsLayer');
  const nav = layer.querySelectorAll('.docs-nav button');
  const pages = layer.querySelectorAll('article[data-doc]');
  function show(name) {
    const gone = [...nav].find((b) => b.dataset.doc === name && b.hidden);   // a page whose menu entry is hidden for this role (Release notes: Developer only)
    if (gone || ![...pages].some((a) => a.dataset.doc === name)) name = 'start';
    for (const a of pages) a.hidden = a.dataset.doc !== name;
    for (const b of nav) b.classList.toggle('sel', b.dataset.doc === name);
    layer.scrollTop = 0;
  }
  const open = (name) => { layer.hidden = false; show(name || 'start'); };
  const close = () => { layer.hidden = true; };
  document.getElementById('docsBtn').addEventListener('click', () => open());
  document.getElementById('docsClose').addEventListener('click', close);
  for (const b of nav) b.addEventListener('click', () => show(b.dataset.doc));
  addEventListener('keydown', (e) => { if (e.key === 'Escape' && !layer.hidden && settings.hidden) close(); });
  layer.addEventListener('click', (e) => {
    const t = e.target.closest('a, button[data-settings]');
    if (!t) return;
    if (t.matches('button[data-settings]')) { close(); window.workManager.openSettings(t.dataset.settings); return; }
    if (t.dataset.goto) { e.preventDefault(); show(t.dataset.goto); return; }
    e.preventDefault();
  });
})();
