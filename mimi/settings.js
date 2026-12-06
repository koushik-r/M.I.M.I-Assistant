const $ = (id) => document.getElementById(id);
const api = window.settings;
const TABS = ['dispatcher', 'music'];
const PRESETS = [5, 15, 30, 60, 120, 180, 300, 480, 720, 1440];
const presetLabel = (m) => (m < 60 ? `${m} minutes` : m === 60 ? '1 hour' : `${m / 60} hours`);
const FIELDS = ['name', 'hotkey', 'startState', 'backendUrl', 'backendTokenEnv', 'eventsFile', 'port'];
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
    $('tab' + t[0].toUpperCase() + t.slice(1)).className = t === name ? 'sel' : '';
  }
}
for (const t of TABS) $('tab' + t[0].toUpperCase() + t.slice(1)).onclick = () => tab(t);
api.onTab((t) => TABS.includes(t) && tab(t));
const startTab = new URLSearchParams(location.search).get('tab');
if (TABS.includes(startTab)) tab(startTab);

/* ---------- General ---------- */
function fillGeneral() {
  for (const k of FIELDS) $(k).value = data.config[k] ?? '';
  $('file').textContent = data.configFile || '%APPDATA%\\Mimi\\config.json';
  formFilled = true;
}
function renderPrefs() {
  for (const b of $('size').querySelectorAll('button')) b.className = Number(b.dataset.v) === data.prefs.size ? 'sel' : '';
  if (document.activeElement !== $('roam')) $('roam').value = data.prefs.roam;
}
for (const b of $('size').querySelectorAll('button')) b.onclick = async () => { await api.pref('size', Number(b.dataset.v)); load(); };
$('roam').onchange = async () => { await api.pref('roam', $('roam').value); load(); };
$('saveGeneral').onclick = async () => {
  const c = {};
  for (const k of FIELDS) c[k] = $(k).value;
  c.jamendoClientId = data.config.jamendoClientId || '';   // edited on the Music tab, not here
  c.autoStartDispatcher = data.config.autoStartDispatcher !== false;   // edited on the Dispatcher tab
  const r = await api.save(c);
  const m = $('saveMsg');
  if (!r.ok) { m.className = 'msg err'; m.textContent = r.error; return; }
  m.className = r.restart.length ? 'msg warn' : 'msg ok';
  m.textContent = r.restart.length ? `Saved. Restart the app for: ${r.restart.join(', ')}.` : 'Saved.';
  formFilled = false;
  await load();
};

/* ---------- Dispatcher ---------- */
function renderDispatcher() {
  const s = data.dispatcher;
  $('noDisp').hidden = !!s; $('dispBody').hidden = !s;
  if (!s) return;
  const manual = s.mode === 'manual';
  $('mAuto').className = manual ? '' : 'sel'; $('mManual').className = manual ? 'sel' : '';
  $('modeHelp').textContent = manual ? 'Manual: only cards you choose with "Work on this" are worked on.' : 'Auto: every queued card is worked on, Story first, then Bug, Defect, Issue.';
  $('swDisp').className = 'sw' + (s.on ? ' on' : ''); $('swDisp').disabled = !s.running;
  $('swComp').className = 'sw' + (s.companionOn ? ' on' : '');
  if (s.pollMinutes && document.activeElement !== $('pollNum') && document.activeElement !== $('pollSel')) {
    $('pollNum').value = s.pollMinutes;
    $('pollSel').value = PRESETS.includes(s.pollMinutes) ? String(s.pollMinutes) : '';
  }
  const info = $('info'); info.replaceChildren();
  for (const [k, v] of [['Azure DevOps project', s.adoUrl || '-'], ['Fetched states', (s.fetchStates || []).join(', ') || '-'],
    ['Worked on', (s.workStates || []).join(', ') || '-'], ['Poll interval', s.pollMinutes ? s.pollMinutes + ' minutes' : '-'],
    ['When a card needs you', s.onBlock === 'halt' ? 'stop the whole queue' : 'wait for you, others carry on']]) info.append(el('span', 'k', k), el('span', '', v));
}
$('mAuto').onclick = async () => { await api.dispatcher.setMode('auto'); load(); };
$('mManual').onclick = async () => { await api.dispatcher.setMode('manual'); load(); };
$('swDisp').onclick = async () => { if (data?.dispatcher) { await api.dispatcher.setOn(!data.dispatcher.on); load(); } };
$('swComp').onclick = async () => { if (data?.dispatcher) { await api.dispatcher.setCompanion(!data.dispatcher.companionOn); setTimeout(load, 300); } };
$('pollSel').onchange = () => { if ($('pollSel').value) $('pollNum').value = $('pollSel').value; };
$('pollSave').onclick = async () => {
  const ok = await api.dispatcher.setPollMinutes(Number($('pollNum').value));
  $('pollSave').textContent = ok ? 'Saved' : 'Enter 1-1440';
  setTimeout(() => { $('pollSave').textContent = 'Save'; load(); }, 1500);
};

/* ---------- Dispatcher settings: Azure DevOps sign-in, folders, work items ---------- */
const DF = { orgUrl: 'd_orgUrl', project: 'd_project', reposDir: 'd_reposDir', dataDir: 'd_dataDir', workItemTypes: 'd_workItemTypes', states: 'd_states',
  workStates: 'd_workStates', environmentField: 'd_environmentField', onBlock: 'd_onBlock', cardTimeout: 'd_cardTimeout' };
const LISTS = ['workItemTypes', 'states', 'workStates'];
let dispDirty = false, dAuth = 'pat';
const dmsg = (text, cls = 'ok') => { $('dMsg').className = 'msg ' + cls; $('dMsg').textContent = text; };
function fillDisp() {
  const v = data.dispcfg.values;
  for (const [k, id] of Object.entries(DF)) $(id).value = LISTS.includes(k) ? (v[k] || []).join(', ') : (v[k] ?? '');
  dAuth = v.auth;
}
const dispValues = () => ({ auth: dAuth, pollMinutes: data.dispcfg.values.pollMinutes, ...Object.fromEntries(Object.entries(DF).map(([k, id]) => [k, $(id).value])) });
for (const id of Object.values(DF)) { $(id).addEventListener('input', () => { dispDirty = true; }); $(id).addEventListener('change', () => { dispDirty = true; }); }
function authRows() {
  for (const b of $('d_auth').querySelectorAll('button')) b.className = b.dataset.v === dAuth ? 'sel' : '';
  $('patRow').hidden = dAuth !== 'pat'; $('azRow').hidden = dAuth !== 'az';
}
for (const b of $('d_auth').querySelectorAll('button')) b.onclick = () => { dAuth = b.dataset.v; dispDirty = true; authRows(); };
let runNote = '';
function renderRun() {
  const { python, running } = data.dispRun;
  $('runHelp').textContent = runNote || (!python ? 'Python 3.9 or newer was not found. Install it from python.org (tick "Add python.exe to PATH"), then reopen Settings.'
    : running ? `Running (${python}).` : `Not running. Uses ${python}.`);
  $('runStart').disabled = !python || running; $('runRestart').disabled = !python; $('runStop').disabled = !running;
  $('swAuto').className = 'sw' + (data.config.autoStartDispatcher !== false ? ' on' : '');
}
async function runAction(name) {
  for (const id of ['runStart', 'runRestart', 'runStop']) $(id).disabled = true;
  runNote = name === 'stop' ? 'Stopping…' : 'Starting…'; $('runHelp').textContent = runNote;
  const r = await api.dispatcherConfig[name]();
  runNote = r.message; await load();
  setTimeout(() => { runNote = ''; renderRun(); }, 8000);
}
$('runStart').onclick = () => runAction('start');
$('runRestart').onclick = () => runAction('restart');
$('runStop').onclick = () => runAction('stop');
$('swAuto').onclick = async () => { const r = await api.save({ ...data.config, autoStartDispatcher: data.config.autoStartDispatcher === false }); if (!r.ok) dmsg(r.error, 'err'); await load(); };
function renderDispcfg() {
  const d = data.dispcfg;
  $('dFile').textContent = d.file;
  if (!dispDirty) fillDisp();
  authRows();
  $('patHelp').textContent = d.patSet ? 'A token is saved for your Windows user. Paste a new one to replace it.' : 'Needs Work Items (Read). Kept only in your Windows user settings, never in a file.';
  $('patClear').disabled = !d.patSet;
  const b = $('dispStatus'), run = data.dispRun.running;
  b.hidden = false;
  if (d.missing.length) { b.className = 'banner'; b.textContent = `Configure the dispatcher: still needed ${d.missing.join(', ')}.`; }
  else if (!run) { b.className = 'banner'; b.textContent = 'Setup is complete. Press Start below to run the dispatcher.'; }
  else { b.className = 'banner ok'; b.textContent = 'Setup is complete and the dispatcher is running.'; }
  renderRun();
}
$('d_reposBrowse').onclick = async () => { const f = await api.folder('Pick the folder that holds your repos'); if (f) { $('d_reposDir').value = f; dispDirty = true; } };
$('d_dataBrowse').onclick = async () => { const f = await api.folder('Pick the dispatcher data folder'); if (f) { $('d_dataDir').value = f; dispDirty = true; } };
// One Save for everything on this tab: the connection/folders/work items, and the repos list.
$('dSave').onclick = async () => {
  const r = await api.dispatcherConfig.save(dispValues());
  if (!r.ok) { dmsg(r.error, 'err'); return; }
  dispDirty = false;
  let text = !r.changed ? 'Nothing changed.' : r.restartApp ? 'Saved. Restart Mimi and the dispatcher to apply the new data folder.' : 'Saved. Press Restart to apply it.', cls = r.changed ? 'warn' : 'ok';
  if (svcDirty) {
    const sr = await api.services.save(svcRows.map(({ name, kind, path, enabled }) => ({ name, kind, path, enabled })));
    if (!sr.ok) { dmsg(`Settings saved, but the repos were not: ${sr.error}`, 'err'); await load(); return; }
    svcDirty = false;
    text = sr.skipped.length ? `Saved. The dispatcher will skip: ${sr.skipped.join('; ')}` : `${text} Repos saved: the dispatcher picks them up within 30 seconds.`;
    cls = sr.skipped.length ? 'warn' : cls;
    $('svcMsg').textContent = '';
  }
  dmsg(text, cls);
  await load();
};
$('patSave').onclick = async () => {
  const r = await api.dispatcherConfig.setPat($('patInput').value);
  $('patInput').value = '';
  if (!r.ok) { dmsg(r.error, 'err'); return; }
  dmsg('Token saved for your Windows user.'); await load();
};
$('patClear').onclick = async () => {
  const r = await api.dispatcherConfig.setPat(null);
  if (!r.ok) { dmsg(r.error, 'err'); return; }
  dmsg('Token removed.'); await load();
};
$('azLogin').onclick = async () => {
  await api.dispatcherConfig.azLogin();
  $('azHelp').textContent = 'A terminal opened. Finish signing in there (browser or code), then press Check.';
};
$('azCheck').onclick = async () => {
  $('azHelp').textContent = 'Checking…';
  const s = await api.dispatcherConfig.azStatus();
  $('azHelp').textContent = s.signedIn ? `Signed in as ${s.user}${s.tenant ? ' (' + s.tenant + ')' : ''}.`
    : !s.installed ? 'The Azure CLI was not found. Install it from learn.microsoft.com/cli/azure/install-azure-cli, then press Sign in.'
    : 'Not signed in yet. Press Sign in, finish in the terminal, then Check.';
};

/* ---------- Services (one block per repo the dispatcher works in) ---------- */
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
    box.append(el('div', 'empty', data.services.note || 'No services yet. Add one, or start the dispatcher to list the ones in config.yaml.'));
    return;
  }
  svcRows.forEach((r, i) => {
    const wrap = el('div', 'svc');
    const title = el('div', 'name', r.name); title.append(svcChip(r), el('span', 'chip', r.source));
    if (r.problem && r.enabled) title.append(el('span', 'sub', '  ' + r.problem));
    const sw = el('button', 'sw' + (r.enabled ? ' on' : '')); sw.title = r.enabled ? 'Dispatcher works in this service' : 'Dispatcher ignores this service';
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
  if (!$('d_reposDir').value) { $('d_reposDir').value = r.folder; dispDirty = true; }
  const norm = (p) => p.toLowerCase().replace(/\\/g, '/');
  const names = new Set(svcRows.map((x) => x.name.toLowerCase())), paths = new Set(svcRows.map((x) => norm(x.path)));
  const picks = [];
  box.append(el('div', 'sub', `Found ${r.repos.length} repo(s) in ${r.folder}. Tick the ones the dispatcher may work in.`));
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
    $('svcMsg').className = 'msg warn'; $('svcMsg').textContent = 'Added to the list. Press Save dispatcher settings to apply.';
  };
  cancel.onclick = () => { box.hidden = true; };
  bar.append(add, cancel, el('span', 'sub', 'Also set as your Repos folder on the Dispatcher tab (save it there).'));
  box.append(bar);
};
/* ---------- Music ---------- */
function renderMusic() {
  const { tracks, state } = data.music;
  $('now').textContent = state.title ? `${state.playing ? '▶' : '⏸'} ${state.title}` : 'Nothing playing';
  $('count').textContent = `${tracks.length} song${tracks.length === 1 ? '' : 's'} in your playlist`;
  $('mPlay').textContent = state.playing ? '⏸' : '▶';
  for (const b of ['mPrev', 'mPlay', 'mNext']) $(b).disabled = !tracks.length;
  $('clearAll').disabled = !tracks.length;
  if (document.activeElement !== $('vol')) $('vol').value = data.prefs.volume;
  const box = $('tracks'); box.replaceChildren();
  if (!tracks.length) { box.append(el('div', 'empty', 'No songs yet. Add songs or a folder.')); return; }
  for (const t of tracks) {
    const row = el('div', 'track' + (state.title === t.title && state.playing ? ' now' : ''));
    const play = el('button', 'ghost small', '▶'); play.onclick = () => api.music.play(t.id);
    const rm = el('button', 'ghost small', '✕'); rm.title = 'Remove from playlist (the file is not deleted)'; rm.onclick = () => api.music.remove(t.id);
    row.append(play, el('span', 't', t.title), el('span', 'tag', t.artist || ''), rm);
    box.append(row);
  }
}
/* web search: results hold only a random id; main adds the real address when asked */
const mmsg = (text, cls = '') => { $('mmsg').className = 'msg ' + cls; $('mmsg').textContent = text; };
const jamFields = () => { const j = $('msrc').value === 'jamendo'; $('jamRow').hidden = !j; $('mtrend').hidden = j; };
jamFields();
const fmtDur = (s) => (s > 0 ? ` ${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}` : '');
$('msrc').onchange = jamFields;
$('jamSave').onclick = async () => {
  const r = await api.save({ ...data.config, jamendoClientId: $('jamId').value });
  mmsg(r.ok ? 'Client ID saved.' : r.error, r.ok ? 'ok' : 'err'); await load();
};
async function doSearch(trending) {
  const q = trending === true ? '' : $('mq').value.trim(), box = $('mresults');
  if (trending === true) $('mq').value = '';
  const aud = $('msrc').value === 'audius';
  if (q.length < 2 && !(aud && ($('mlang').value || trending === true))) { mmsg('Type at least 2 characters', 'err'); return; }
  mmsg('Searching…'); $('msearch').disabled = true; $('mtrend').disabled = true;
  const r = await api.music.search($('msrc').value, q, $('mlang').value);
  $('msearch').disabled = false; $('mtrend').disabled = false;
  box.replaceChildren();
  if (!r.ok) { box.hidden = true; mmsg(r.error, 'err'); return; }
  box.hidden = !r.results.length;
  mmsg(r.results.length ? `${r.results.length} found` : 'Nothing found. Try another word.', r.results.length ? 'ok' : 'warn');
  for (const t of r.results) {
    const row = el('div', 'track');
    const play = el('button', 'small', '▶'); play.title = 'Add and play now';
    const add = el('button', 'ghost small', '＋'); add.title = 'Add to your playlist';
    const done = (res) => { if (!res.ok) mmsg(res.error, 'err'); else { add.textContent = '✓'; add.disabled = true; } };
    play.onclick = async () => done(await api.music.add(t.rid, true));
    add.onclick = async () => done(await api.music.add(t.rid, false));
    row.append(play, add, el('span', 't', t.title), el('span', 'tag', (t.artist || '') + fmtDur(t.duration)));
    box.append(row);
  }
}
api.music.languages().then((ls) => { for (const l of ls) { const o = document.createElement('option'); o.value = l.id; o.textContent = l.label; $('mlang').append(o); } });
$('mlang').onchange = () => { if ($('msrc').value === 'audius') doSearch(); };
$('msearch').onclick = () => doSearch();
$('mtrend').onclick = () => doSearch(true);
$('mq').onkeydown = (e) => { if (e.key === 'Enter') doSearch(); };
$('clearAll').onclick = () => { if (confirm('Remove every song from the playlist? Your files are not deleted.')) api.music.clear(); };
$('back').onclick = () => api.close();
$('mPrev').onclick = () => api.music.cmd('prev');
$('mPlay').onclick = () => api.music.cmd('toggle');
$('mNext').onclick = () => api.music.cmd('next');
$('vol').oninput = () => api.pref('volume', Number($('vol').value));

/* ---------- loading ---------- */
async function load() {
  try { data = await api.get(); } catch { return; }
  if (!data) return;
  if (!formFilled) fillGeneral();
  renderPrefs(); renderDispcfg(); renderDispatcher(); renderServices(); renderMusic();
  if (document.activeElement !== $('jamId')) $('jamId').value = data.config.jamendoClientId || '';
}
api.onChange(load);
load();
setInterval(load, 4000);   // dispatcher state lives in files; music and prefs also push changes
