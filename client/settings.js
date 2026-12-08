const $ = (id) => document.getElementById(id);
const api = window.settings;
const TABS = ['general', 'workManager', 'music', 'companion'];
const PRESETS = [5, 15, 30, 60, 120, 180, 300, 480, 720, 1440];
const presetLabel = (m) => (m < 60 ? `${m} minutes` : m === 60 ? '1 hour' : `${m / 60} hours`);
const FIELDS = ['name', 'hotkey', 'startState', 'backendKind', 'backendUrl', 'backendModel', 'backendTokenEnv', 'eventsFile', 'port'];
const LOCAL_URL = 'http://127.0.0.1:11434/v1/chat/completions';   // Ollama; LM Studio is http://localhost:1234/v1/chat/completions
let data = null, formFilled = false;

function el(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined && text !== null) e.textContent = text;
  return e;
}

$('pollSel').replaceChildren(...PRESETS.map((m) => Object.assign(el('option'), { value: m, textContent: presetLabel(m) })),
  Object.assign(el('option'), { value: '', textContent: 'Custom' }));

function tab(name) {
  for (const t of TABS) {
    $(t).hidden = t !== name;
    $('tab' + t[0].toUpperCase() + t.slice(1)).className = 'service-tab' + (t === name ? ' active' : '');
  }
}
for (const t of TABS) $('tab' + t[0].toUpperCase() + t.slice(1)).onclick = () => tab(t);
/* Settings is a layer inside the Work Manager window (it used to be its own window). */
const layer = $('settingsLayer');
function show(name) {
  formFilled = false;                                   // refill the form from saved values on every open
  layer.hidden = false;
  tab(TABS.includes(name) ? name : 'general');
  layer.scrollTop = 0;
  load();
}
function hide() {
  if (layer.hidden) return;
  layer.hidden = true;
  api.close();                                          // tells the dashboard to refresh
}
api.onOpen(show);
api.onClose(hide);
addEventListener('keydown', (e) => { if (e.key === 'Escape' && !layer.hidden) hide(); });
const startTab = new URLSearchParams(location.search).get('settings');   // set when Mimi opens the window straight into Settings

/* ---------- General ---------- */
function syncAssistant() {
  const local = $('backendKind').value === 'local';
  $('modelRow').hidden = !local; $('tokenRow').hidden = local;
  $('backendUrl').placeholder = local ? LOCAL_URL : 'https://…';
  $('urlHelp').textContent = local
    ? 'The model server on this computer. Empty uses Ollama (' + LOCAL_URL + '). LM Studio: http://localhost:1234/v1/chat/completions. Only this computer is allowed, so her chat never leaves it.'
    : 'Her chat brain. Empty uses a few built-in offline replies.';
  $('kindHelp').textContent = local ? 'Runs on your computer through an OpenAI-compatible server (Ollama, LM Studio). No API key needed.' : 'Her own JSON protocol, or a model running on this computer.';
}
$('backendKind').addEventListener('change', syncAssistant);
function fillGeneral() {
  for (const k of FIELDS) $(k).value = data.config[k] ?? (k === 'backendKind' ? 'custom' : '');
  syncAssistant();
  $('file').textContent = data.configFile || '%APPDATA%\\Mimi\\config.json';
  formFilled = true;
}
function renderPrefs() {
  for (const b of $('size').querySelectorAll('button')) b.className = Number(b.dataset.v) === data.prefs.size ? 'sel' : '';
  if (document.activeElement !== $('roam')) $('roam').value = data.prefs.roam;
}
for (const b of $('size').querySelectorAll('button')) b.onclick = async () => { await api.pref('size', Number(b.dataset.v)); load(); };
$('roam').onchange = async () => { await api.pref('roam', $('roam').value); load(); };
function renderUpdate() {
  $('ver').textContent = 'v' + data.update.current;
  const u = data.update.available;
  $('updText').textContent = u ? `Version ${u.version} is available.` : 'Checks GitHub for new releases.';
  $('updInstall').hidden = !u;
  $('updInstall').textContent = u ? `Install ${u.version}` : 'Install';
  $('swUpdates').className = 'sw' + (data.config.checkUpdates !== false ? ' on' : '');
}
$('updCheck').onclick = async () => {
  const m = $('updMsg'); m.className = 'msg'; m.textContent = 'Checking...';
  const r = await api.update.check();
  if (!r.ok) { m.className = 'msg err'; m.textContent = r.error; return; }
  m.className = 'msg ok'; m.textContent = r.update ? '' : 'You have the latest version.';
  await load();
};
$('updInstall').onclick = async () => {
  const m = $('updMsg'); m.className = 'msg'; m.textContent = 'Downloading...';
  const r = await api.update.install();
  if (r.ok) { m.className = 'msg ok'; m.textContent = 'Installing. Mimi will restart.'; }
  else { m.className = r.cancelled ? 'msg' : 'msg err'; m.textContent = r.cancelled ? '' : r.error; }
};
$('swUpdates').onclick = async () => { const r = await api.save({ ...data.config, checkUpdates: data.config.checkUpdates === false }); if (!r.ok) $('updMsg').textContent = r.error; await load(); };
$('delData').onclick = async () => {
  const m = $('delMsg'); m.className = 'msg'; m.textContent = '';
  const r = await api.deleteData($('delWork').checked);
  if (r && r.ok) { m.className = 'msg ok'; m.textContent = 'Deleted. Closing Mimi...'; }
  else if (r && !r.cancelled) { m.className = 'msg err'; m.textContent = (r && r.error) || 'Could not delete'; }
};
$('saveGeneral').onclick = async () => {
  const c = {};
  for (const k of FIELDS) c[k] = $(k).value;
  c.youtubeApiKey = data.config.youtubeApiKey || '';   // edited on the Music tab, not here
  c.checkUpdates = data.config.checkUpdates !== false;
  c.autoStartWorkManager = data.config.autoStartWorkManager !== false;   // edited on the Work Manager tab
  const r = await api.save(c);
  const m = $('saveMsg');
  if (!r.ok) { m.className = 'msg err'; m.textContent = r.error; return; }
  m.className = r.restart.length ? 'msg warn' : 'msg ok';
  m.textContent = r.restart.length ? `Saved. Restart the app for: ${r.restart.join(', ')}.` : 'Saved.';
  formFilled = false;
  await load();
};

/* ---------- Work Manager ---------- */
function renderWorkManager() {
  const s = data.workManager;
  $('noWm').hidden = !!s; $('wmBody').hidden = !s;
  if (!s) return;
  const manual = s.mode === 'manual';
  $('mAuto').className = manual ? '' : 'sel'; $('mManual').className = manual ? 'sel' : '';
  $('modeHelp').textContent = manual ? 'Manual: only cards you choose with "Work on this" are worked on.' : 'Auto: every queued card is worked on, Story first, then Bug, Defect, Issue.';
  $('swWm').className = 'sw' + (s.on ? ' on' : ''); $('swWm').disabled = !s.running;
  $('swComp').className = 'sw' + (s.companionOn ? ' on' : ''); $('swComp2').className = 'sw' + (s.companionOn ? ' on' : '');
  if (s.pollMinutes && document.activeElement !== $('pollNum') && document.activeElement !== $('pollSel')) {
    $('pollNum').value = s.pollMinutes;
    $('pollSel').value = PRESETS.includes(s.pollMinutes) ? String(s.pollMinutes) : '';
  }
  const info = $('info'); info.replaceChildren();
  for (const [k, v] of [['Azure DevOps project', s.adoUrl || '-'], ['Fetched states', (s.fetchStates || []).join(', ') || '-'],
    ['Worked on', (s.workStates || []).join(', ') || '-'], ['Poll interval', s.pollMinutes ? s.pollMinutes + ' minutes' : '-'],
    ['When a card needs you', s.onBlock === 'halt' ? 'stop the whole queue' : 'wait for you, others carry on'],
    ['Error log (detailed)', s.errorLog || '-']]) info.append(el('span', 'k', k), el('span', '', v));
}
$('mAuto').onclick = async () => { await api.workManager.setMode('auto'); load(); };
$('mManual').onclick = async () => { await api.workManager.setMode('manual'); load(); };
$('swWm').onclick = async () => { if (data?.workManager) { await api.workManager.setOn(!data.workManager.on); load(); } };
const toggleCompanion = async () => { if (data?.workManager) { await api.workManager.setCompanion(!data.workManager.companionOn); setTimeout(load, 300); } };
$('swComp').onclick = toggleCompanion; $('swComp2').onclick = toggleCompanion;
$('pollSel').onchange = () => { if ($('pollSel').value) $('pollNum').value = $('pollSel').value; };
$('pollSave').onclick = async () => {
  const ok = await api.workManager.setPollMinutes(Number($('pollNum').value));
  $('pollSave').textContent = ok ? 'Saved' : 'Enter 1-1440';
  setTimeout(() => { $('pollSave').textContent = 'Save'; load(); }, 1500);
};

/* ---------- Work Manager settings: Azure DevOps sign-in, folders, work items ---------- */
const DF = { orgUrl: 'd_orgUrl', project: 'd_project', reposDir: 'd_reposDir', dataDir: 'd_dataDir', workItemTypes: 'd_workItemTypes', states: 'd_states',
  workStates: 'd_workStates', environmentField: 'd_environmentField', onBlock: 'd_onBlock', cardTimeout: 'd_cardTimeout' };
const LISTS = ['workItemTypes', 'states', 'workStates'];
let wmDirty = false, dAuth = 'pat', dPr = false;
const dmsg = (text, cls = 'ok') => { $('dMsg').className = 'msg ' + cls; $('dMsg').textContent = text; };
function fillWm() {
  const v = data.wmConfig.values;
  for (const [k, id] of Object.entries(DF)) $(id).value = LISTS.includes(k) ? (v[k] || []).join(', ') : (v[k] ?? '');
  dAuth = v.auth; dPr = !!v.openPr; renderPr();
}
const wmValues = () => ({ auth: dAuth, openPr: dPr, pollMinutes: data.wmConfig.values.pollMinutes, ...Object.fromEntries(Object.entries(DF).map(([k, id]) => [k, $(id).value])) });
for (const id of Object.values(DF)) { $(id).addEventListener('input', () => { wmDirty = true; }); $(id).addEventListener('change', () => { wmDirty = true; }); }
function renderPr() { $('d_openPr').className = 'sw' + (dPr ? ' on' : ''); }
$('d_openPr').onclick = () => { dPr = !dPr; wmDirty = true; renderPr(); };
function authRows() {
  for (const b of $('d_auth').querySelectorAll('button')) b.className = b.dataset.v === dAuth ? 'sel' : '';
  $('patRow').hidden = dAuth !== 'pat'; $('azRow').hidden = dAuth !== 'az';
}
for (const b of $('d_auth').querySelectorAll('button')) b.onclick = () => { dAuth = b.dataset.v; wmDirty = true; authRows(); };
let runNote = '';
function renderRun() {
  const { program, running } = data.wmRun;
  $('runHelp').textContent = runNote || (!program ? 'The Work Manager program was not found. Build it with "npm run build:work-manager", then reopen Settings.'
    : running ? `Running (${program}).` : `Not running. Uses ${program}.`);
  $('runStart').disabled = !program || running; $('runRestart').disabled = !program; $('runStop').disabled = !running;
  $('swAuto').className = 'sw' + (data.config.autoStartWorkManager !== false ? ' on' : '');
}
async function runAction(name) {
  for (const id of ['runStart', 'runRestart', 'runStop']) $(id).disabled = true;
  runNote = name === 'stop' ? 'Stopping…' : 'Starting…'; $('runHelp').textContent = runNote;
  const r = await api.workManagerConfig[name]();
  runNote = r.message; await load();
  setTimeout(() => { runNote = ''; renderRun(); }, 8000);
}
$('runStart').onclick = () => runAction('start');
$('runRestart').onclick = () => runAction('restart');
$('runStop').onclick = () => runAction('stop');
$('swAuto').onclick = async () => { const r = await api.save({ ...data.config, autoStartWorkManager: data.config.autoStartWorkManager === false }); if (!r.ok) dmsg(r.error, 'err'); await load(); };
function renderWorkManagerConfig() {
  const d = data.wmConfig;
  $('dFile').textContent = d.file;
  if (!wmDirty) fillWm();
  authRows();
  $('patHelp').textContent = d.patSet ? 'A token is saved for your Windows user. Paste a new one to replace it.' : 'Read-only only: create it with just Work Items (Read). It is checked before it is saved, and a token that can write is refused. Kept only in your Windows user settings, never in a file.';
  $('patClear').disabled = !d.patSet;
  const b = $('wmStatus'), run = data.wmRun.running;
  b.hidden = false;
  if (d.missing.length) { b.className = 'banner'; b.textContent = `Configure the Work Manager: still needed ${d.missing.join(', ')}.`; }
  else if (!run) { b.className = 'banner'; b.textContent = 'Setup is complete. Press Start below to run the Work Manager.'; }
  else { b.className = 'banner ok'; b.textContent = 'Setup is complete and the Work Manager is running.'; }
  renderRun();
}
$('d_reposBrowse').onclick = async () => { const f = await api.folder('Pick the folder that holds your repos'); if (f) { $('d_reposDir').value = f; wmDirty = true; } };
$('d_dataBrowse').onclick = async () => { const f = await api.folder('Pick the Work Manager data folder'); if (f) { $('d_dataDir').value = f; wmDirty = true; } };
$('dSave').onclick = async () => {
  const r = await api.workManagerConfig.save(wmValues());
  if (!r.ok) { dmsg(r.error, 'err'); return; }
  wmDirty = false;
  let text = !r.changed ? 'Nothing changed.' : r.restartApp ? 'Saved. Restart Mimi and the Work Manager to apply the new data folder.' : 'Saved. Press Restart to apply it.', cls = r.changed ? 'warn' : 'ok';
  if (svcDirty) {
    const sr = await api.services.save(svcRows.map(({ name, kind, path, enabled }) => ({ name, kind, path, enabled })));
    if (!sr.ok) { dmsg(`Settings saved, but the repos were not: ${sr.error}`, 'err'); await load(); return; }
    svcDirty = false;
    text = sr.skipped.length ? `Saved. The Work Manager will skip: ${sr.skipped.join('; ')}` : `${text} Repos saved: the Work Manager picks them up within 30 seconds.`;
    cls = sr.skipped.length ? 'warn' : cls;
    $('svcMsg').textContent = '';
  }
  dmsg(text, cls);
  await load();
};
$('patSave').onclick = async () => {
  const r = await api.workManagerConfig.setPat($('patInput').value);
  $('patInput').value = '';
  if (!r.ok) { dmsg(r.error, 'err'); return; }
  dmsg('Read-only token verified and saved for your Windows user.'); await load();
};
$('patClear').onclick = async () => {
  const r = await api.workManagerConfig.setPat(null);
  if (!r.ok) { dmsg(r.error, 'err'); return; }
  dmsg('Token removed.'); await load();
};
$('azLogin').onclick = async () => {
  await api.workManagerConfig.azLogin();
  $('azHelp').textContent = 'A terminal opened. Finish signing in there (browser or code), then press Check.';
};
$('azCheck').onclick = async () => {
  $('azHelp').textContent = 'Checking…';
  const s = await api.workManagerConfig.azStatus();
  $('azHelp').textContent = s.signedIn ? `Signed in as ${s.user}${s.tenant ? ' (' + s.tenant + ')' : ''}.`
    : !s.installed ? 'The Azure CLI was not found. Install it from learn.microsoft.com/cli/azure/install-azure-cli, then press Sign in.'
    : 'Not signed in yet. Press Sign in, finish in the terminal, then Check.';
};

/* ---------- Services (one block per repo the Work Manager works in) ---------- */
let svcRows = [], svcDirty = false;
function svcChip(r) {
  if (!r.enabled) return el('span', 'chip off', 'disabled');
  return r.problem ? Object.assign(el('span', 'chip bad', 'skipped'), { title: r.problem }) : el('span', 'chip ok', 'in use');
}
function renderServices() {
  const sv = data.services;
  $('noSvc').hidden = sv.linked; $('svcBody').hidden = !sv.linked;
  $('svcFile').textContent = sv.file || 'services.json';
  if (!sv.linked || svcDirty) return;           // never redraw over edits that are not saved yet
  svcRows = sv.rows.map((r) => ({ ...r }));
  drawServices();
}
function drawServices() {
  const box = $('svcList'); box.replaceChildren();
  if (!svcRows.length) {
    box.append(el('div', 'empty', data.services.note || 'No services yet. Add one, or start the Work Manager to list the ones in config.yaml.'));
    return;
  }
  svcRows.forEach((r, i) => {
    const wrap = el('div', 'svc');
    const title = el('div', 'name', r.name); title.append(svcChip(r), el('span', 'chip', r.source));
    if (r.problem && r.enabled) title.append(el('span', 'sub', '  ' + r.problem));
    const sw = el('button', 'sw' + (r.enabled ? ' on' : '')); sw.title = r.enabled ? 'Work Manager works in this service' : 'Work Manager ignores this service';
    sw.onclick = () => { r.enabled = !r.enabled; svcDirty = true; drawServices(); };
    const row = el('div', 'row');
    const kind = el('select'); for (const k of ['backend', 'ui']) kind.append(Object.assign(el('option'), { value: k, textContent: k }));
    kind.value = r.kind; kind.onchange = () => { r.kind = kind.value; svcDirty = true; };
    const p = Object.assign(el('input', 'path'), { type: 'text', value: r.path, placeholder: 'C:/path/to/repo' });
    p.oninput = () => { r.path = p.value; svcDirty = true; };
    const browse = el('button', 'ghost small', 'Browse…');
    browse.onclick = async () => { const d = await api.services.pick(); if (d) { r.path = d.path; svcDirty = true; drawServices(); } };
    row.append(kind, p, browse);
    if (r.yaml) {
      const reset = el('button', 'ghost small', 'Reset'); reset.title = 'Back to the values in config.yaml';
      reset.onclick = () => { Object.assign(r, { kind: r.yaml.kind, path: r.yaml.path, enabled: true }); svcDirty = true; drawServices(); };
      row.append(reset);
    } else {
      const del = el('button', 'danger small', 'Remove'); del.title = 'Stop using this service (the folder is not touched)';
      del.onclick = () => { svcRows.splice(i, 1); svcDirty = true; drawServices(); };
      row.append(del);
    }
    wrap.append(title, sw, row);
    box.append(wrap);
  });
}
$('svcAdd').onclick = async () => {
  const d = await api.services.pick();
  if (!d) return;
  let name = d.name || 'service', n = 2;
  while (svcRows.some((r) => r.name.toLowerCase() === name.toLowerCase())) name = `${d.name}-${n++}`;
  svcRows.push({ name, kind: d.kind, path: d.path, enabled: true, yaml: null, source: 'settings', problem: d.git ? '' : 'path is not a git work tree' });
  svcDirty = true; drawServices();
};
$('svcScan').onclick = async () => {
  const r = await api.services.scan();
  if (!r) return;
  const box = $('svcFound'); box.hidden = false; box.replaceChildren();
  if (!r.repos.length) { box.append(el('div', 'empty', `No git repos found in ${r.folder}`)); return; }
  if (!$('d_reposDir').value) { $('d_reposDir').value = r.folder; wmDirty = true; }
  const norm = (p) => p.toLowerCase().replace(/\\/g, '/');
  const names = new Set(svcRows.map((x) => x.name.toLowerCase())), paths = new Set(svcRows.map((x) => norm(x.path)));
  const picks = [];
  box.append(el('div', 'sub', `Found ${r.repos.length} repo(s) in ${r.folder}. Tick the ones the Work Manager may work in.`));
  for (const repo of r.repos) {
    const have = names.has(repo.name.toLowerCase()) || paths.has(norm(repo.path));
    const row = el('div', 'check');
    const cb = Object.assign(el('input'), { type: 'checkbox', checked: !have, disabled: have });
    const kind = el('select'); for (const k of ['backend', 'ui']) kind.append(Object.assign(el('option'), { value: k, textContent: k })); kind.value = repo.kind; kind.disabled = have;
    row.append(cb, el('span', 't', repo.name + (have ? '  (already added)' : '')), el('span', 'tag', repo.path), kind);
    box.append(row); picks.push({ repo, cb, kind });
  }
  const bar = el('div', 'bar'); bar.style.padding = '10px 0';
  const add = el('button', '', 'Add selected'), cancel = el('button', 'ghost', 'Cancel');
  add.onclick = () => {
    for (const { repo, cb, kind } of picks) {
      if (!cb.checked || cb.disabled) continue;
      let name = repo.name, n = 2; while (svcRows.some((x) => x.name.toLowerCase() === name.toLowerCase())) name = `${repo.name}-${n++}`;
      svcRows.push({ name, kind: kind.value, path: repo.path, enabled: true, yaml: null, source: 'settings', problem: '' });
    }
    svcDirty = true; box.hidden = true; drawServices();
    $('svcMsg').className = 'msg warn'; $('svcMsg').textContent = 'Added to the list. Press Save Work Manager settings to apply.';
  };
  cancel.onclick = () => { box.hidden = true; };
  bar.append(add, cancel, el('span', 'sub', 'Also set as your Repos folder on the Work Manager tab (save it there).'));
  box.append(bar);
};
/* ---------- Appearance and layout (shared with the main window through the main process) ---------- */
const THEMES = [
  ['graphite', 'Graphite & Teal', 'Dark neutral · Recommended', '#101719', '#182326', '#65c7b2'],
  ['arctic', 'Arctic Light', 'Clean, bright and minimal', '#eef3f5', '#ffffff', '#277d91'],
  ['forest', 'Forest', 'Calm, muted green workspace', '#101a15', '#18261e', '#91c89f'],
  ['plum', 'Midnight Plum', 'Deep charcoal with violet accents', '#17131f', '#211c2b', '#b99af7'],
];
let look = { theme: 'graphite', view: 'focus', service: 'work', position: 'left', workWidth: 55 };
function drawLook() {
  const box = $('themeOptions'); box.replaceChildren();
  for (const [id, name, desc, bg, panel, accent] of THEMES) {
    const b = el('button', 'theme-option' + (look.theme === id ? ' selected' : '')); b.type = 'button'; b.setAttribute('aria-pressed', String(look.theme === id));
    const prev = el('span', 'theme-preview');
    for (const [cls, color] of [['swatch-main', bg], ['swatch-panel', panel], ['swatch-accent', accent]]) { const sw = el('span', cls); sw.style.background = color; prev.append(sw); }
    b.append(prev, el('strong', '', name), el('small', '', desc));
    if (id === 'graphite') b.append(el('span', 'theme-recommend', 'Recommended'));
    b.onclick = () => setLook('theme', id);
    box.append(b);
  }
  if (document.activeElement !== $('defView')) $('defView').value = look.view;
  if (document.activeElement !== $('defService')) $('defService').value = look.service;
  for (const b of $('sPosSeg').querySelectorAll('button')) b.classList.toggle('active', b.dataset.v === look.position);
  if (document.activeElement !== $('wRange')) $('wRange').value = look.workWidth;
  $('wLabel').textContent = look.workWidth + '%';
}
function setLook(key, value) { look[key] = value; if (key === 'theme') window.applyTheme(value); drawLook(); window.uiPrefs.set(key, value); }
$('defView').onchange = () => setLook('view', $('defView').value);
$('defService').onchange = () => setLook('service', $('defService').value);
for (const b of $('sPosSeg').querySelectorAll('button')) b.onclick = () => setLook('position', b.dataset.v);
$('wRange').oninput = () => { look.workWidth = Number($('wRange').value); $('wLabel').textContent = look.workWidth + '%'; };
$('wRange').onchange = () => setLook('workWidth', Number($('wRange').value));
window.uiPrefs.get().then((p) => { if (p) { look = { ...look, ...p }; drawLook(); } });
window.uiPrefs.onChange((p) => { if (p) { look = { ...look, ...p }; drawLook(); } });
drawLook();

/* ---------- Music settings: YouTube key and volume (searching and the playlist live in the main window) ---------- */
const mmsg = (text, cls = '') => { $('mmsg').className = 'msg ' + cls; $('mmsg').textContent = text; };
$('ytSave').onclick = async () => {
  const r = await api.save({ ...data.config, youtubeApiKey: $('ytKey').value });
  const m = $('ymsg'); m.className = 'msg ' + (r.ok ? 'ok' : 'err'); m.textContent = r.ok ? ($('ytKey').value.trim() ? 'Key saved.' : 'Key removed.') : r.error;
  await load();
};
$('openMusic').onclick = () => { window.uiPrefs.set('service', 'music'); if (look.view === 'collage') window.uiPrefs.set('view', 'focus'); hide(); };
$('back').onclick = hide;
$('sVol').oninput = () => api.pref('volume', Number($('sVol').value));
function renderMusic() {
  if (document.activeElement !== $('sVol')) $('sVol').value = data.prefs.volume;
  if (document.activeElement !== $('ytKey')) $('ytKey').value = data.config.youtubeApiKey || '';
}

/* ---------- loading ---------- */
async function load() {
  if (layer.hidden) return;
  try { data = await api.get(); } catch { return; }
  if (!data) return;
  if (!formFilled) fillGeneral();
  renderPrefs(); renderUpdate(); renderWorkManagerConfig(); renderWorkManager(); renderServices(); renderMusic();
}
api.onChange(load);
setInterval(load, 4000);   // Work Manager state lives in files; music and prefs also push changes (load() does nothing while the layer is closed)
if (startTab !== null) show(startTab);
