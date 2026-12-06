const $ = (id) => document.getElementById(id);
const api = window.settings;
const TABS = ['general', 'dispatcher', 'services', 'music'];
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
$('svcSave').onclick = async () => {
  const m = $('svcMsg'), r = await api.services.save(svcRows.map(({ name, kind, path, enabled }) => ({ name, kind, path, enabled })));
  if (!r.ok) { m.className = 'msg err'; m.textContent = r.error; return; }
  svcDirty = false;
  m.className = r.skipped.length ? 'msg warn' : 'msg ok';
  m.textContent = r.skipped.length ? `Saved. The dispatcher will skip: ${r.skipped.join('; ')}` : 'Saved. The dispatcher picks it up within 30 seconds.';
  await load();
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
    row.append(play, el('span', 't', t.title), rm);
    box.append(row);
  }
}
$('addFiles').onclick = () => api.music.add('files');
$('addFolder').onclick = () => api.music.add('folder');
$('clearAll').onclick = () => { if (confirm('Remove every song from the playlist? Your files are not deleted.')) api.music.clear(); };
$('mPrev').onclick = () => api.music.cmd('prev');
$('mPlay').onclick = () => api.music.cmd('toggle');
$('mNext').onclick = () => api.music.cmd('next');
$('vol').oninput = () => api.pref('volume', Number($('vol').value));

/* ---------- loading ---------- */
async function load() {
  try { data = await api.get(); } catch { return; }
  if (!data) return;
  if (!formFilled) fillGeneral();
  renderPrefs(); renderDispatcher(); renderServices(); renderMusic();
}
api.onChange(load);
load();
setInterval(load, 4000);   // dispatcher state lives in files; music and prefs also push changes
