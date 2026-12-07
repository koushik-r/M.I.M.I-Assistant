const $ = (id) => document.getElementById(id);
const msg = (text, err) => { $('msg').textContent = text || ''; $('msg').className = err ? 'err' : ''; };
const el = (tag, props = {}, ...kids) => { const e = Object.assign(document.createElement(tag), props); e.append(...kids); return e; };

function render(lib) {
  const list = $('list');
  list.textContent = '';
  const mimi = el('div', { className: 'card' + (lib.active ? '' : ' active') });
  mimi.append(el('div', { className: 'row' }, el('b', { textContent: 'Mimi (built-in)' }),
    el('button', { textContent: lib.active ? 'Use' : 'In use', disabled: !lib.active, className: 'primary', onclick: () => window.companions.select(null).then(render, (e) => msg(String(e), true)) })));
  list.append(mimi);
  for (const it of lib.items) {
    const on = it.id === lib.active;
    const card = el('div', { className: 'card' + (on ? ' active' : '') });
    const info = [it.author && `by ${it.author}`, it.version && `VRM ${it.version}`, `${(it.bytes / 1048576).toFixed(1)} MB`].filter(Boolean).join(' · ');
    card.append(el('div', { className: 'row' }, el('b', { textContent: it.name || 'Companion' }),
      el('button', { textContent: on ? 'In use' : 'Use', disabled: on, className: 'primary', onclick: () => window.companions.select(it.id).then(render, (e) => msg(String(e), true)) }),
      el('button', { textContent: 'Remove', onclick: () => { if (confirm(`Remove ${it.name || 'this companion'}? The file is deleted from Mimi's library.`)) window.companions.remove(it.id).then(render, (e) => msg(String(e), true)); } })));
    card.append(el('small', { textContent: info }));
    if (it.license) card.append(el('small', { textContent: `Licence: ${it.license}` }));
    const size = el('input', { type: 'range', min: 0.5, max: 1.6, step: 0.05, value: it.scale });
    const lift = el('input', { type: 'range', min: -0.5, max: 0.5, step: 0.02, value: it.offsetY });
    let t = 0;
    const save = () => { clearTimeout(t); t = setTimeout(() => window.companions.tune(it.id, Number(size.value), Number(lift.value)).catch((e) => msg(String(e), true)), 250); };
    size.oninput = lift.oninput = save;
    card.append(el('label', { className: 's' }, 'Size', size), el('label', { className: 's' }, 'Height', lift));
    list.append(card);
  }
}

async function add(file) {
  if (!file) return;
  if (!/\.vrm$/i.test(file.name)) return msg('Please choose a .vrm file.', true);
  msg(`Checking ${file.name}…`);
  try { const it = await window.companions.import(file); msg(`Added ${it.name}. Press Use to wear it.`); render(await window.companions.list()); }
  catch (e) { msg(String(e), true); }
}

$('drop').onclick = () => $('file').click();
$('file').onchange = (e) => { add(e.target.files[0]); e.target.value = ''; };
for (const ev of ['dragenter', 'dragover']) addEventListener(ev, (e) => { e.preventDefault(); $('drop').classList.add('over'); });
for (const ev of ['dragleave', 'drop']) addEventListener(ev, (e) => { e.preventDefault(); $('drop').classList.remove('over'); });
addEventListener('drop', (e) => add(e.dataTransfer.files[0]));
window.companions.on('companions-changed', render);
window.companions.list().then(render, (e) => msg(String(e), true));
