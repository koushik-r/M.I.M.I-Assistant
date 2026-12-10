const $ = (id) => document.getElementById(id);
const api = window.settings;
const TABS = ['general', 'workManager', 'music', 'companion'];
const SUMMARY_PRESETS = [
  ['summary.txt', 'summary.txt (one file, default)'],
  ['{dd}-{MM}-{yyyy}.txt', 'DD-MM-YYYY.txt (one per day)'],
  ['{yyyy}-{MM}-{dd}.txt', 'YYYY-MM-DD.txt (one per day)'],
  ['{yyyy}-{MM}.txt', 'YYYY-MM.txt (one per month)'],
  ['{project}.txt', '<project>.txt'],
  ['{user}-{yyyy}-{MM}.txt', '<user>-YYYY-MM.txt'],
];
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

$('d_summaryPreset').replaceChildren(...SUMMARY_PRESETS.map(([v, l]) => Object.assign(el('option'), { value: v, textContent: l })), Object.assign(el('option'), { value: '', textContent: 'Custom…' }));
$('d_summaryPreset').onchange = () => { if ($('d_summaryPreset').value) { $('d_summaryName').value = $('d_summaryPreset').value; wmDirty = true; } };
$('d_summaryName').addEventListener('input', () => { $('d_summaryPreset').value = SUMMARY_PRESETS.some((p) => p[0] === $('d_summaryName').value) ? $('d_summaryName').value : ''; });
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
  tab(TABS.includes(name) && !((name === 'music' || name === 'companion') && !(data && (data.devMode || data.adminMode))) ? name : 'general');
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
const startTab = new URLSearchParams(location.search).get('settings');   // set when the app opens the window straight into Settings

/* ---------- General ---------- */
function syncAssistant() {
  const local = $('backendKind').value === 'local';
  $('modelRow').hidden = !local; $('tokenRow').hidden = local;
  $('backendUrl').placeholder = local ? LOCAL_URL : 'https://…';
  $('urlHelp').textContent = ''; $('kindHelp').textContent = '';   // how to set these up is in the Guide
}
$('backendKind').addEventListener('change', syncAssistant);
function fillGeneral() {
  for (const k of FIELDS) $(k).value = data.config[k] ?? (k === 'backendKind' ? 'custom' : '');
  syncAssistant();
  $('file').textContent = data.configFile || '%APPDATA%\\WorkManagement\\config.json';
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
  $('updText').textContent = u ? `Version ${u.version} is available.` : '';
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
  if (r.ok) { m.className = 'msg ok'; m.textContent = 'Installing. Work Management will restart.'; }
  else { m.className = r.cancelled ? 'msg' : 'msg err'; m.textContent = r.cancelled ? '' : r.error; }
};
$('swUpdates').onclick = async () => { const r = await api.save({ ...data.config, checkUpdates: data.config.checkUpdates === false }); if (!r.ok) $('updMsg').textContent = r.error; await load(); };

/* ---------- Companion: what she's allowed to show (music, card updates, app updates, chat) ---------- */
const COMPANION_SWITCHES = [['swMusicEnabled', 'companionMusic'], ['swCardsEnabled', 'companionCards'], ['swUpdatesEnabled', 'companionUpdates'], ['swChatEnabled', 'companionChat']];
function renderCompanionSwitches() {
  for (const [id, key] of COMPANION_SWITCHES) $(id).className = 'sw' + (data.config[key] !== false ? ' on' : '');
}
for (const [id, key] of COMPANION_SWITCHES) $(id).onclick = async () => {
  const r = await api.save({ ...data.config, [key]: data.config[key] === false });
  if (!r.ok) { $('saveMsg').className = 'msg err'; $('saveMsg').textContent = r.error; }
  await load();
};
$('delData').onclick = async () => {
  const m = $('delMsg'); m.className = 'msg'; m.textContent = '';
  const r = await api.deleteData($('delWork').checked);
  if (r && r.ok) { m.className = 'msg ok'; m.textContent = 'Deleted. Closing Work Management...'; }
  else if (r && !r.cancelled) { m.className = 'msg err'; m.textContent = (r && r.error) || 'Could not delete'; }
};
$('saveGeneral').onclick = async () => {
  const c = {};
  for (const k of FIELDS) c[k] = $(k).value;
  c.youtubeApiKey = data.config.youtubeApiKey || '';   // edited on the Music tab, not here
  c.checkUpdates = data.config.checkUpdates !== false;
  c.autoStartWorkManager = data.config.autoStartWorkManager !== false;   // edited on the Work Manager tab
  for (const [, key] of COMPANION_SWITCHES) c[key] = data.config[key] !== false;   // edited on the Companion tab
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
  $('modeHelp').textContent = manual ? 'Manual (default): only cards you press Start on are worked on.' : 'Auto: every queued card is worked on, Story first, then Bug, Defect, Issue.';
  $('swWm').className = 'sw' + (s.on ? ' on' : ''); $('swWm').disabled = !s.running;
  $('swComp').className = 'sw' + (s.companionOn ? ' on' : ''); $('swComp2').className = 'sw' + (s.companionOn ? ' on' : '');
  if (s.pollMinutes && document.activeElement !== $('pollNum') && document.activeElement !== $('pollSel')) {
    $('pollNum').value = s.pollMinutes;
    $('pollSel').value = PRESETS.includes(s.pollMinutes) ? String(s.pollMinutes) : '';
  }
  if (Number.isFinite(s.idleMinutes) && document.activeElement !== $('idleNum') && document.activeElement !== $('idleUnit')) {
    const m = s.idleMinutes, unit = m === 0 ? 0 : m % 1440 === 0 ? 1440 : m % 60 === 0 ? 60 : 1;
    $('idleUnit').value = String(unit); $('idleNum').value = unit ? m / unit : ''; $('idleNum').disabled = unit === 0;
  }
  const info = $('info'); info.replaceChildren();
  for (const [k, v] of [['Azure DevOps project', s.adoUrl || '-'], ['Fetched states', (s.fetchStates || []).join(', ') || '-'],
    ['Worked on', (s.workStates || []).join(', ') || '-'], ['Refresh interval', s.pollMinutes ? s.pollMinutes + ' minutes' : '-'], ['End idle sessions after', s.idleMinutes === 0 ? 'never' : Number.isFinite(s.idleMinutes) ? s.idleMinutes + ' minutes' : '-'],
    ['When a card needs you', s.onBlock === 'halt' ? 'stop the whole queue' : 'wait for you, others carry on'],
    ['Error log (detailed)', s.errorLog || '-']]) info.append(el('span', 'k', k), el('span', '', v));
}
$('mAuto').onclick = async () => { await api.workManager.setMode('auto'); load(); };
$('mManual').onclick = async () => { await api.workManager.setMode('manual'); load(); };
$('swWm').onclick = async () => { if (data?.workManager) { await api.workManager.setOn(!data.workManager.on); load(); } };
const toggleCompanion = async () => { if (data?.workManager) { await api.workManager.setCompanion(!data.workManager.companionOn); setTimeout(load, 300); } };
$('swComp').onclick = toggleCompanion; $('swComp2').onclick = toggleCompanion;
$('idleUnit').onchange = () => { $('idleNum').disabled = $('idleUnit').value === '0'; if ($('idleNum').disabled) $('idleNum').value = ''; else if (!$('idleNum').value) $('idleNum').value = 1; };
$('idleSave').onclick = async () => {
  const unit = Number($('idleUnit').value), n = unit === 0 ? 0 : Number($('idleNum').value) * unit;
  const ok = Number.isInteger(n) && n >= 0 && n <= 525600 && (unit === 0 || n >= 1) && await api.workManager.setIdleMinutes(n);
  $('idleSave').textContent = ok ? 'Saved' : 'Enter 1 min - 365 days';
  setTimeout(() => { $('idleSave').textContent = 'Save'; load(); }, 1500);
};
$('pollSel').onchange = () => { if ($('pollSel').value) $('pollNum').value = $('pollSel').value; };
$('pollSave').onclick = async () => {
  const ok = await api.workManager.setPollMinutes(Number($('pollNum').value));
  $('pollSave').textContent = ok ? 'Saved' : 'Enter 1-1440';
  setTimeout(() => { $('pollSave').textContent = 'Save'; load(); }, 1500);
};

/* ---------- Work Manager settings: Azure DevOps sign-in, folders, work items ---------- */
const DF = { orgUrl: 'd_orgUrl', project: 'd_project', reposDir: 'd_reposDir', dataDir: 'd_dataDir', workItemTypes: 'd_workItemTypes', states: 'd_states', priorityTypes: 'd_priorityTypes', priorityStates: 'd_priorityStates', attachTypes: 'd_attachTypes',
  workStates: 'd_workStates', environmentField: 'd_environmentField', onBlock: 'd_onBlock', aiProvider: 'd_aiProvider', copilotModel: 'd_copilotModel', cardTimeout: 'd_cardTimeout', summaryName: 'd_summaryName', summaryDir: 'd_summaryDir' };
const LISTS = ['workItemTypes', 'states', 'workStates', 'priorityTypes', 'priorityStates', 'attachTypes'];
let wmDirty = false, dAuth = 'pat', dPr = false;
const dmsg = (text, cls = 'ok') => { $('dMsg').className = 'msg ' + cls; $('dMsg').textContent = text; };
function fillWm() {
  const v = data.wmConfig.values;
  for (const [k, id] of Object.entries(DF)) $(id).value = LISTS.includes(k) ? (v[k] || []).join(', ') : (v[k] ?? '');
  dAuth = v.auth; dPr = !!v.openPr; renderPr();
  for (const [id, key, dflt] of CTX) $(id).checked = v[key] === undefined ? dflt : !!v[key];
  showAttachTypes(); showCopilotModel();
  drawPickers();
  if (!board.auto && v.orgUrl && v.project) { board.auto = true; fetchBoard(false, true); }   // once per window, so the lists are ready without a click
  $('d_summaryPreset').value = SUMMARY_PRESETS.some((p) => p[0] === $('d_summaryName').value) ? $('d_summaryName').value : '';
}
const wmValues = () => ({ auth: dAuth, openPr: dPr, ...Object.fromEntries(CTX.map(([id, key]) => [key, $(id).checked])), pollMinutes: data.wmConfig.values.pollMinutes, ...Object.fromEntries(Object.entries(DF).map(([k, id]) => [k, $(id).value])) });
for (const id of Object.values(DF)) { $(id).addEventListener('input', () => { wmDirty = true; }); $(id).addEventListener('change', () => { wmDirty = true; }); }
function renderPr() { $('d_openPr').className = 'sw' + (dPr ? ' on' : ''); }
$('d_openPr').onclick = () => { dPr = !dPr; wmDirty = true; renderPr(); };
/* what Claude gets from the card: checkboxes (description and acceptance criteria are on unless unticked) */
const CTX = [['c_description', 'ctxDescription', true], ['c_acceptance', 'ctxAcceptance', true], ['c_links', 'ctxLinks', false], ['c_comments', 'ctxComments', false], ['c_attach', 'attachToContext', false]];
function showCopilotModel() { $('copilotModelRow').hidden = $('d_aiProvider').value !== 'copilot'; }
$('d_aiProvider').addEventListener('change', showCopilotModel);
function showAttachTypes() { $('attachTypesRow').hidden = !$('c_attach').checked; }
for (const [id] of CTX) $(id).addEventListener('change', () => { wmDirty = true; showAttachTypes(); });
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
function renderWorkManagerConfig() {
  const d = data.wmConfig;
  $('dFile').textContent = d.file;
  if (!wmDirty) fillWm();
  authRows();
  $('patHelp').textContent = d.patSet ? 'Token saved.' : '';
  $('patClear').disabled = !d.patSet;
  const b = $('wmStatus'), run = data.wmRun.running;
  b.hidden = false;
  if (d.missing.length) { b.className = 'banner'; b.textContent = `Configure the Work Manager: still needed ${d.missing.join(', ')}.`; }
  else if (!run) { b.className = 'banner'; b.textContent = 'Setup is complete. Press Start below to run the Work Manager.'; }
  else { b.className = 'banner ok'; b.textContent = 'Setup is complete and the Work Manager is running.'; }
  renderRun();
}
$('d_reposBrowse').onclick = async () => { const f = await api.folder('Pick the folder that holds your repos'); if (f) { $('d_reposDir').value = f; wmDirty = true; } };
$('d_summaryBrowse').onclick = async () => { const f = await api.folder('Pick the summary folder'); if (f) { $('d_summaryDir').value = f; wmDirty = true; } };
$('d_dataBrowse').onclick = async () => { const f = await api.folder('Pick the Work Manager data folder'); if (f) { $('d_dataDir').value = f; wmDirty = true; } };
$('dSave').onclick = async () => {
  const r = await api.workManagerConfig.save(wmValues());
  if (!r.ok) { dmsg(r.error, 'err'); return; }
  wmDirty = false;
  let text = !r.changed ? 'Nothing changed.' : r.restartApp ? 'Saved. Restart the app and the Work Manager to apply the new data folder.' : 'Saved. Press Restart to apply it.', cls = r.changed ? 'warn' : 'ok';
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
  $('azHelp').textContent = 'Terminal opened.';
};
$('azCheck').onclick = async () => {
  $('azHelp').textContent = 'Checking…';
  const s = await api.workManagerConfig.azStatus();
  $('azHelp').textContent = s.signedIn ? `Signed in as ${s.user}${s.tenant ? ' (' + s.tenant + ')' : ''}.`
    : !s.installed ? 'Azure CLI not found.'
    : 'Not signed in.';
};

/* ---------- Work item types and states: fetched from the board, picked from a list, shown as chips ---------- */
function csv(v) { return v.split(',').map((s) => s.trim()).filter(Boolean); }
const board = { types: [], states: [], attach: ['pdf', 'png', 'jpg', 'jpeg', 'gif', 'webp', 'txt', 'md', 'csv', 'json', 'xml', 'log', 'eml', 'html', 'htm', 'yaml', 'yml', 'sql'], auto: false, busy: false };   // attach: the file types that can be given to Claude (not from the board)
const PICKERS = [['d_workItemTypes', 'types', 'work item type'], ['d_states', 'states', 'state'], ['d_workStates', 'states', 'state'], ['d_priorityTypes', 'types', 'work item type'], ['d_priorityStates', 'states', 'state'], ['d_attachTypes', 'attach', 'file type']];
function setPick(id, list) {
  $(id).value = list.join(', '); wmDirty = true; drawPickers();
  if (id === 'd_workItemTypes') { clearTimeout(setPick.t); setPick.t = setTimeout(() => fetchBoard(true), 500); }   // the states on offer follow the chosen types
}
function drawPickers() {
  for (const [id, src, noun] of PICKERS) {
    const root = $(id + '_pick'); if (!root) continue;
    const chosen = csv($(id).value), opts = board[src].filter((x) => !chosen.includes(x));
    root.replaceChildren();
    const chips = el('div', 'pchips');
    if (!chosen.length) chips.append(el('span', 'tiny', 'Nothing selected yet'));
    for (const c of chosen) {
      const chip = el('span', 'pchip', c);
      const x = el('button', 'x', '✕', 'Remove'); x.type = 'button'; x.onclick = () => setPick(id, chosen.filter((v) => v !== c));
      chip.append(x); chips.append(chip);
    }
    root.append(chips);
    const sel = el('select', 'field');
    const have = board[src].length > 0;
    sel.append(Object.assign(el('option'), { value: '', textContent: !have ? `Fetch from board to choose a ${noun}` : opts.length ? `Select a ${noun} to add…` : `Every ${noun} is added` }));
    for (const o of opts) sel.append(Object.assign(el('option'), { value: o, textContent: o }));
    sel.disabled = !opts.length;                       // nothing to pick until the board has been fetched; names are never typed by hand
    sel.onchange = () => { if (sel.value) setPick(id, [...chosen, sel.value]); };
    root.append(sel);
  }
}
async function fetchBoard(statesOnly, quiet) {
  if (board.busy) return;
  board.busy = true; $('d_boardFetch').disabled = true;
  const msg = $('d_boardMsg'); msg.className = 'tiny'; msg.textContent = 'Fetching from the board…';
  const fail = (e) => { msg.className = quiet ? 'tiny' : 'tiny err'; msg.textContent = e; };
  try {
    if (!statesOnly) {
      const t = await api.workManagerConfig.fetchTypes();
      if (!t.ok) return fail(t.error);
      board.types = t.types;
    }
    const chosen = csv($('d_workItemTypes').value), use = chosen.length ? chosen : board.types;
    if (use.length) {
      const r = await api.workManagerConfig.fetchStates(use);
      if (!r.ok) return fail(r.error);
      board.states = r.states;
    }
    msg.className = 'tiny ok'; msg.textContent = `Found ${board.types.length} work item type(s) and ${board.states.length} state(s) on the board.`;
  } catch { fail('Could not fetch from the board.'); }
  finally { board.busy = false; $('d_boardFetch').disabled = false; drawPickers(); }
}
$('d_boardFetch').onclick = () => fetchBoard(false);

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
  $('swCapture').classList.toggle('on', look.captureProof !== false); $('swCapture').setAttribute('aria-pressed', String(look.captureProof !== false));
}
$('swCapture').onclick = () => setLook('captureProof', look.captureProof === false);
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

/* ---------- Sign-in: the built-in developer pair unlocks Developer mode, the user account is the normal view ---------- */
function renderDev() {
  const on = !!data.devMode, companion = on || !!data.adminMode, role = data.role || 'none', ok = data.devConfigured !== false;
  for (const e of document.querySelectorAll('[data-dev]')) e.hidden = !on;
  for (const e of document.querySelectorAll('[data-companion]')) e.hidden = !companion;
  $('devForm').hidden = role !== 'none';
  $('acctOut').hidden = role === 'none';
  $('acctTitle').textContent = role === 'none' ? 'Sign in' : 'Signed in';
  $('acctHelp').textContent = !ok ? 'Sign-in is not set up in this build.' : role === 'none' ? 'Sign in to unlock features.' : role === 'dev' ? 'Extra features are unlocked.' : role === 'admin' ? 'Music and the Companion are unlocked.' : 'You are signed in.';
  if (role === 'dev' && document.activeElement !== $('usrName') && document.activeElement !== $('usrPw')) {
    $('usrName').value = data.userName || '';
    $('userHelp').textContent = data.userName ? 'The one user on this computer. Change the name or set a new password.' : 'No user yet. Create the one user for this computer.';
  }
  if (!companion && (!$('music').hidden || !$('companion').hidden)) tab('general');
}
const devMsg = (t, c = 'ok') => { $('devMsg').className = 'msg ' + c; $('devMsg').textContent = t; };
async function signIn() {
  const r = await api.session.signIn($('devId').value, $('devPw').value);
  $('devPw').value = '';
  if (!r.ok) { devMsg(r.error, 'err'); return; }
  $('devId').value = ''; devMsg('Signed in.'); await load();
}
$('devUnlock').onclick = signIn;
$('devPw').onkeydown = (e) => { if (e.key === 'Enter') signIn(); };
$('devId').onkeydown = (e) => { if (e.key === 'Enter') $('devPw').focus(); };
$('acctOut').onclick = async () => { await api.session.signOut(); hide(); if (window.openGate) window.openGate(); };   // close Settings and show the sign-in screen
$('usrSave').onclick = async () => {
  const r = await api.session.saveUser($('usrName').value, $('usrPw').value);
  $('usrPw').value = '';
  devMsg(r.ok ? 'User account saved.' : r.error, r.ok ? 'ok' : 'err');
  if (r.ok) await load();
};

/* ---------- Code graph: where the graph is written, how it is built, and which repo + branch pairs it covers ---------- */
const gapi = window.workManager.graph;
let gcfg = null, gDirty = false;
const gBranches = new Map();                 // repo path -> branch names
const gMsg = (t, c = 'ok') => { $('g_msg').className = 'msg ' + c; $('g_msg').textContent = t; };
const gTouch = () => { gDirty = true; };
function gRepos() { return ((data && data.services && data.services.rows) || []).filter((r) => r.path && r.enabled !== false); }
async function gLoadBranches(path) {
  if (!path || gBranches.has(path)) return;
  gBranches.set(path, await gapi.branches(path).catch(() => []));
  drawGraph();
}
function drawGraph() {
  if (!gcfg) return;
  $('g_root').value = gcfg.root; $('g_build').value = gcfg.buildCommand; $('g_update').value = gcfg.updateCommand;
  for (const b of $('g_method').querySelectorAll('button')) b.className = b.dataset.v === gcfg.method ? 'sel' : '';
  $('g_buildRow').hidden = $('g_updRow').hidden = gcfg.method === 'claude';
  const box = $('g_targets'); box.replaceChildren();
  const repos = gRepos();
  gcfg.targets.forEach((t, i) => {
    const row = el('div', 'set');
    row.append(el('div', 'txt'));
    const rs = el('select', 'field'); rs.append(Object.assign(el('option'), { value: '', textContent: 'Repo' }));
    for (const r of repos) rs.append(Object.assign(el('option'), { value: r.name, textContent: r.name }));
    rs.value = t.repo;
    const path = (repos.find((r) => r.name === t.repo) || {}).path || '';
    if (path) gLoadBranches(path);
    const bs = el('select', 'field'); bs.append(Object.assign(el('option'), { value: '', textContent: 'Branch' }));
    const names = [...new Set([...(gBranches.get(path) || []), ...(t.branch ? [t.branch] : [])])];
    for (const n of names) bs.append(Object.assign(el('option'), { value: n, textContent: n }));
    bs.value = t.branch;
    rs.onchange = () => { t.repo = rs.value; t.branch = ''; gTouch(); drawGraph(); };
    bs.onchange = () => { t.branch = bs.value; gTouch(); };
    const rm = el('button', 'ghost', '✕'); rm.title = 'Remove'; rm.onclick = () => { gcfg.targets.splice(i, 1); gTouch(); drawGraph(); };
    row.append(rs, bs, rm); box.append(row);
  });
  if (!gcfg.targets.length) box.append(el('div', 'empty', 'No repo and branch added yet.'));
}
function renderGraph() {
  if (gDirty || !data) return;
  gapi.get().then((g) => { if (g && !gDirty) { gcfg = { root: g.root, method: g.method, buildCommand: g.buildCommand || 'graphify extract {path} --code-only', updateCommand: g.updateCommand || 'graphify update {path}', targets: (g.targets || []).map((t) => ({ ...t })) }; drawGraph(); } });
}
$('g_root').oninput = () => { if (gcfg) { gcfg.root = $('g_root').value; gTouch(); } };
$('g_build').oninput = () => { if (gcfg) { gcfg.buildCommand = $('g_build').value; gTouch(); } };
$('g_update').oninput = () => { if (gcfg) { gcfg.updateCommand = $('g_update').value; gTouch(); } };
$('g_browse').onclick = async () => { const f = await api.folder('Pick the folder for the code graphs'); if (f && gcfg) { gcfg.root = f; gTouch(); drawGraph(); } };
for (const b of $('g_method').querySelectorAll('button')) b.onclick = () => { if (gcfg) { gcfg.method = b.dataset.v; gTouch(); drawGraph(); } };
$('g_add').onclick = () => { if (gcfg) { gcfg.targets.push({ repo: '', branch: '' }); gTouch(); drawGraph(); } };
$('g_save').onclick = async () => {
  if (!gcfg) return;
  const r = await gapi.save({ ...gcfg, targets: gcfg.targets.filter((t) => t.repo && t.branch) });
  if (!r.ok) { gMsg(r.error, 'err'); return; }
  gDirty = false; gMsg('Saved.'); renderGraph(); setTimeout(() => gMsg(''), 2500);
};

/* ---------- loading ---------- */
async function load() {
  if (layer.hidden) return;
  try { data = await api.get(); } catch { return; }
  if (!data) return;
  if (!formFilled) fillGeneral();
  renderPrefs(); renderUpdate(); renderCompanionSwitches(); renderWorkManagerConfig(); renderWorkManager(); renderServices(); renderGraph(); renderMusic(); renderDev();
}
api.onChange(load);
setInterval(load, 4000);   // Work Manager state lives in files; music and prefs also push changes (load() does nothing while the layer is closed)
if (startTab !== null) show(startTab);
