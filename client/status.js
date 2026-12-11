const $ = (id) => document.getElementById(id);
const api = window.workManager;
const pad = (n) => String(n).padStart(2, '0');
const hms = (ms) => { const t = Math.max(0, Math.floor(ms / 1000)); return `${pad(Math.floor(t / 3600))}:${pad(Math.floor(t / 60) % 60)}:${pad(t % 60)}`; };

let cur = null;                     // last Work Manager snapshot
let seenAt = 0;                     // when it arrived (the clocks count from here)
let prefs = { devMode: false, adminMode: false, theme: 'graphite', view: 'focus', service: 'work', position: 'left', workWidth: 55 };
const companionMode = () => prefs.devMode || prefs.adminMode;   // Music and the Companion: Developer and Admin alike
let selected = null;                // card number shown in the detail panel
let lastSig = '', detailSig = '', compactSig = '';
const drafts = new Map();           // card number -> answer typed but not sent yet (survives the 3-second refresh)
const filters = { q: '', type: '', ado: '', dev: '' };

const PHASES = [
  { id: 'preparing', name: 'Preparing', hint: 'Fetching the repos and checking they are clean' },
  { id: 'claude', name: 'Assistant working', hint: 'Reading the card, changing code and committing on the branch. This is the long step' },
  { id: 'checking', name: 'Checking', hint: 'Code verifies the branch, its base and the protected branches' },
  { id: 'pushing', name: 'Pushing', hint: 'Pushing only this card\'s branch' },
];
const phaseName = (id) => (PHASES.find((p) => p.id === id) || {}).name || '';

function el(tag, cls, text, title) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined && text !== null) e.textContent = text;
  if (title) e.title = title;
  return e;
}
const btn = (label, cls, title, onclick) => { const b = el('button', 'btn ' + (cls || ''), label, title); if (onclick) b.onclick = onclick; return b; };
const chip = (text, tone, title) => el('span', 'status-chip ' + tone, text, title);

async function copy(text, button) {
  const ok = await api.copy(text);
  if (button) { const was = button.dataset.label || button.textContent; button.dataset.label = was; button.textContent = ok ? 'Copied' : 'Could not copy'; setTimeout(() => { button.textContent = was; }, 1500); }
}

/* ===================== layout, view and service (persisted by the main process) ===================== */
function setPref(key, value) { prefs[key] = value; applyLayout(); api && window.uiPrefs.set(key, value); }
function applyDev() {
  for (const e of document.querySelectorAll('[data-dev]')) e.hidden = !prefs.devMode;
  for (const e of document.querySelectorAll('[data-companion]')) e.hidden = !companionMode();
}
function applyLayout() {
  applyDev();
  const companion = companionMode();
  $('viewToggle').hidden = !companion;
  const collage = companion && prefs.view === 'collage';
  $('focus').hidden = collage; $('collage').hidden = !collage; $('tabs').hidden = collage || !companion;
  $('viewLabel').textContent = collage ? 'Focus view' : 'Collage view';
  $('viewIcon').textContent = collage ? '▣' : '▦';
  $('footView').textContent = collage ? 'COLLAGE VIEW' : 'FOCUS VIEW';
  $('footView').hidden = !companion;   // there is only one layout until Developer/Admin mode is on
  $('workView').hidden = !(prefs.service === 'work' || !companion || (prefs.service === 'code' && !prefs.devMode)); $('musicView').hidden = !(companion && prefs.service === 'music');
  $('codeView').hidden = !(prefs.devMode && prefs.service === 'code'); $('codeDocsBtn').hidden = $('codeView').hidden || !!$('tabs').hidden;
  if (window.programmerShow) window.programmerShow(!$('codeView').hidden);
  for (const t of document.querySelectorAll('.service-tab[data-service]')) {   // not the Settings tabs, which share the class
    const on = t.dataset.service === prefs.service;
    t.classList.toggle('active', on); const badge = t.querySelector('.tab-active'); if (badge) badge.hidden = !on;
  }
  for (const b of $('posSeg').querySelectorAll('button')) b.classList.toggle('active', b.dataset.position === prefs.position);
  if (document.activeElement !== $('workWidth')) $('workWidth').value = prefs.workWidth;
  $('widthLabel').textContent = prefs.workWidth + '%';
  layoutCollage();
}
/* The collage shows one column per service that is available to this person. A new service only needs a
   <section class="collage-panel" data-svc="..."> in the grid: Work Manager takes the chosen width, the others share the rest. */
function layoutCollage() {
  const panels = [...$('collageGrid').querySelectorAll('.collage-panel[data-svc]')];
  for (const p of panels) { const dev = p.hasAttribute('data-dev'); p.hidden = dev && !prefs.devMode; }
  const shown = panels.filter((p) => !p.hidden);
  const work = shown.find((p) => p.dataset.svc === 'work'), others = shown.filter((p) => p !== work);
  const ordered = work ? (prefs.position === 'left' ? [work, ...others] : [...others, work]) : others;
  ordered.forEach((p, i) => { p.style.order = i; });
  const w = prefs.workWidth, rest = others.length ? (100 - w) / others.length : 0;
  $('collageGrid').style.gridTemplateColumns = ordered.map((p) => `minmax(0, ${p === work ? (others.length ? w : 100) : rest}fr)`).join(' ');
  if (window.programmerCollage) window.programmerCollage(!$('collage').hidden && prefs.devMode);
}
$('viewToggle').onclick = () => setPref('view', prefs.view === 'collage' ? 'focus' : 'collage');
for (const t of document.querySelectorAll('.service-tab')) t.onclick = () => setPref('service', t.dataset.service);
for (const b of $('posSeg').querySelectorAll('button')) b.onclick = () => setPref('position', b.dataset.position);
$('workWidth').oninput = () => { prefs.workWidth = Number($('workWidth').value); applyLayout(); };
$('workWidth').onchange = () => window.uiPrefs.set('workWidth', Number($('workWidth').value));
$('gear').onclick = () => api.openSettings('general');
window.uiPrefs.onChange((p) => { if (p) { prefs = { ...prefs, ...p }; applyLayout(); } });
window.uiPrefs.get().then((p) => { if (p) { prefs = { ...prefs, ...p }; applyLayout(); } });

/* ===================== work items: chips ===================== */
const ADO_TONE = { 'New': 'gray', 'Dev Queue': 'blue', 'Dev Doing': 'amber', 'Dev Testing': 'green' };
const adoTone = (s) => ADO_TONE[s] || 'gray';
const DEV_TONE = { 'd-queued': 'blue', 'd-running': 'solid', 'd-done': 'green', 'd-needs': 'amber', 'd-failed': 'red', 'd-skip': 'gray', 'd-ado': 'gray' };

function linkTag(c) {
  if (c.links) {
    const pr = /Pull Request/.test(c.links), br = /Branch/.test(c.links);
    return pr && br ? 'PR + branch linked' : pr ? 'PR linked' : 'Branch linked';
  }
  if (c.state === 'Skipped' && /^Already has/.test(c.reason || '')) return /Pull Request/.test(c.reason) ? 'PR linked' : 'Branch exists';
  return '';
}

function dev(c, s) {
  const tag = linkTag(c);
  if (c.ado_state && c.workable === false && c.state !== 'Done') {
    const gone = c.ado_state === 'Not on board' || !(s.fetchStates || []).includes(c.ado_state);
    return gone ? ['Closed / moved in ADO', 'd-ado', `No longer open for you in Azure DevOps (${c.ado_state}); it will not be worked on.`]
                : ['In progress in ADO', 'd-ado', 'Someone is working on it in Azure DevOps; the Work Manager never touches it.'];
  }
  if (tag && c.state === 'Queued') return ['Left alone', 'd-skip', c.links || ''];
  switch (c.state) {
    case 'Queued': if (c.answer_pending) return ['Answer sent: waiting its turn', 'd-queued', 'It resumes its ' + AI() + ' session when the card before it finishes'];
      return c.approved ? ['Queued (chosen)', 'd-queued', ''] : s.mode === 'manual' ? ['Waiting for you to choose', 'd-queued', ''] : ['Queued', 'd-queued', ''];
    case 'Running': return [phaseName(c.phase) ? `Running: ${phaseName(c.phase)}` : 'Running', 'd-running spin', ''];
    case 'Done': return ['Completed', 'd-done', c.summary || ''];
    case 'NeedsInput': return ['Needs input', 'd-needs', c.waiting_for || c.summary || c.reason || ''];
    case 'Failed': return ['Failed', 'd-failed', [c.waiting_for, c.reason].filter(Boolean).join(': ')];
    case 'Skipped': return [tag ? 'Left alone' : 'Skipped', 'd-skip', c.reason || ''];
    default: return [c.state, 'd-skip', ''];
  }
}
const devChip = (c, s) => { const d = dev(c, s); const e = chip(d[0], DEV_TONE[d[1].split(' ')[0]] || 'gray', d[2]); if (d[1].includes('spin')) e.classList.add('spin'); return e; };
const blocked = (c) => ['NeedsInput', 'Failed'].includes(c.state);

/* ===================== stats ===================== */
function renderStats(s) {
  const states = s.fetchStates && s.fetchStates.length ? s.fetchStates : Object.keys(s.adoCounts || {});
  const total = states.reduce((n, st) => n + ((s.adoCounts || {})[st] || 0), 0);
  $('itemCount').textContent = String(total || s.counts.total || 0);
}

/* ===================== work table: filter bar ===================== */
const COLUMNS = ['#', 'Type', 'ADO state', 'Title', 'Development', 'Branch', 'Actions'];
const DEV_FILTERS = [['', 'All'], ['ado', 'In my queue (New / Dev Queue)'], ['queued', 'Queued'], ['needs', 'Needs me'], ['running', 'Running'], ['done', 'Completed']];
const SELECTS = { type: 'fType', ado: 'fAdo', dev: 'fDev' };
const FILTER_LABEL = { q: 'Search', type: 'Type', ado: 'ADO state', dev: 'Development' };
function buildHead() {
  $('thead').replaceChildren(...COLUMNS.map((l) => el('th', '', l)));
  fillSelect('dev', DEV_FILTERS);
  $('fq').oninput = () => { filters.q = $('fq').value; applyFilters(); };
  for (const [key, id] of Object.entries(SELECTS)) $(id).onchange = () => { filters[key] = $(id).value; applyFilters(); };
}
function applyFilters() { drawFilterChips(); if (cur) { renderTable(cur); renderCompact(cur); } }
function drawFilterChips() {                        // one removable chip per active filter, so it is always clear what is hiding rows
  const box = $('fchips');
  const active = Object.keys(FILTER_LABEL).filter((k) => filters[k]);
  box.hidden = !active.length; $('clearAllFilters').disabled = !active.length;
  box.replaceChildren(...active.map((k) => {
    const label = k === 'dev' ? (DEV_FILTERS.find((o) => o[0] === filters[k]) || [])[1] : filters[k];
    const b = el('button', 'fchip', '', 'Remove this filter'); b.type = 'button';
    b.append(el('span', 'k', FILTER_LABEL[k] + ':'), el('span', 'v', label || filters[k]), el('span', 'x', '×'));
    b.onclick = () => { filters[k] = ''; syncFilterInputs(); applyFilters(); };
    return b;
  }));
}
function syncFilterInputs() { $('fq').value = filters.q; for (const [key, id] of Object.entries(SELECTS)) $(id).value = filters[key]; }
function fillSelect(key, options) {                 // options: [[value, label]]
  const f = $(SELECTS[key]), sig = JSON.stringify(options);
  if (f.dataset.sig === sig) return;
  f.dataset.sig = sig;
  f.replaceChildren(...options.map(([v, l]) => Object.assign(el('option'), { value: v, textContent: l })));
  f.value = filters[key] || '';
}
function syncFilterOptions(s) {
  const uniq = (fn) => [...new Set(s.cards.map(fn).filter(Boolean))].sort();
  fillSelect('type', [['', 'All types'], ...uniq((c) => c.type).map((v) => [v, v])]);
  fillSelect('ado', [['', 'All states'], ...uniq((c) => c.ado_state).map((v) => [v, v])]);
}
$('clearAllFilters').onclick = () => { for (const k of Object.keys(filters)) filters[k] = ''; syncFilterInputs(); applyFilters(); };

function matches(c) {
  const f = filters;
  if (f.q) {
    const q = f.q.trim().toLowerCase().replace(/^#/, '');
    if (q && ![c.number, c.title, c.branch, c.type].some((v) => String(v || '').toLowerCase().includes(q))) return false;
  }
  if (f.type && c.type !== f.type) return false;
  if (f.ado && c.ado_state !== f.ado) return false;
  if (f.dev === 'ado' && c.workable === false) return false;
  if (f.dev === 'queued' && c.state !== 'Queued') return false;
  if (f.dev === 'needs' && !blocked(c)) return false;
  if (f.dev === 'running' && c.state !== 'Running') return false;
  if (f.dev === 'done' && c.state !== 'Done') return false;
  return true;
}

function select(number) { selected = number; if (cur) { renderTable(cur, true); renderDetail(cur, true); renderCompact(cur, true); } }   // highlight only

function renderTable(s, force) {
  const sig = JSON.stringify([s.cards, s.mode, s.running, s.working, filters, selected, s.adoUrl, s.fetchStates, s.priorityTypes, s.priorityStates]);
  if (!force && sig === lastSig) return;     // nothing changed: keep the DOM (and its animations) as it is
  lastSig = sig;
  syncFilterOptions(s);
  const rows = s.cards.filter(matches);
  const rank = (c) => (c.state === 'Skipped' ? 5 : c.state === 'Running' ? 0 : blocked(c) && c.workable !== false ? 1
    : c.state === 'Queued' && c.workable !== false && !linkTag(c) ? 2 : c.state === 'Queued' ? 3 : 4);   // skipped cards always sit at the bottom
  const pt = (s.priorityTypes || []).map((x) => x.toLowerCase()), ps = (s.priorityStates || []).map((x) => x.toLowerCase());
  const pidx = (list, v) => { const i = list.indexOf(String(v || '').toLowerCase()); return i < 0 ? list.length : i; };
  const prio = (c) => s.mode === 'auto' && (pt.length || ps.length) && c.state === 'Queued' ? pidx(pt, c.type) * 1000 + pidx(ps, c.ado_state) : 0;   // same order the Work Manager picks the next card in (Auto mode only: in Manual you choose)
  rows.sort((x, y) => rank(x) - rank(y) || prio(x) - prio(y));
  if (!rows.some((c) => c.number === selected)) selected = rows.length ? rows[0].number : null;
  $('empty').hidden = rows.length > 0;
  $('matchChip').textContent = `${rows.length} matching`;
  const manual = s.mode === 'manual';
  $('rows').replaceChildren(...rows.flatMap((c) => {
    const tr = el('tr', selected === c.number ? 'selected' : '');
    tr.onclick = (ev) => { if (!ev.target.closest('button, a')) openDetail(c.number); };
    const n = el('td'); const nb = el('button', 'work-id', c.number); nb.onclick = () => openDetail(c.number); n.append(nb);
    const t = el('td', '', '', c.title); const ta = el('button', 'work-title', c.title || ''); ta.onclick = () => openDetail(c.number); t.append(ta);
    const st = el('td'); if (c.ado_state) st.append(chip(c.ado_state, adoTone(c.ado_state))); else st.append(el('span', 'tiny', '-', 'Not refreshed from Azure DevOps yet'));
    const dt = el('td', 'dev'); dt.append(devChip(c, s));
    const tag = linkTag(c);
    if (tag) dt.append(el('span', 'tagchip', tag, c.links || c.reason));
    if (blocked(c)) dt.append(el('span', 'tagchip halt', 'Halted', c.reason || c.summary || ''));
    const ac = el('td', 'act');
    const workable = c.workable !== false && !tag;
    if (c.state === 'Running') {
      const b = btn('Stop', 'small danger', 'Kill the running ' + AI() + ' session. The card is parked as "Stopped by you" so you can fix it by hand.');
      b.onclick = async () => { if (!confirm(`Stop card ${c.number}? ${AI()} is killed; unfinished work stays in the repo.`)) return; b.disabled = true; await api.act(c.number, 'stop'); setTimeout(tick, 4000); };
      ac.append(b);
    } else {
      if (manual && c.state === 'Queued' && workable) {
        const b = btn(c.approved ? 'Starting…' : 'Start', 'small primary', c.approved ? 'Chosen: it starts when the card before it finishes' : 'Work on this card now');
        b.disabled = !!c.approved;
        b.onclick = async () => { b.disabled = true; await api.approve(c.number, true); setTimeout(tick, 1500); };
        ac.append(b);
      }
      if (c.state !== 'Skipped' && c.state !== 'Done') {
        const sk = btn('Skip', 'small secondary', 'Mark this card as skipped and move it to the bottom. It stays in the list (nothing changes in Azure DevOps)');
        sk.onclick = async () => { if (!confirm(`Skip card ${c.number}? It stays in the list, at the bottom.`)) return; sk.disabled = true; await api.act(c.number, 'skip'); setTimeout(tick, 1500); };
        ac.append(sk);
      }
    }
    if (blocked(c)) tr.classList.add('blocked');
    tr.append(n, el('td', '', c.type), st, t, dt, el('td', 'branch', c.branch || '', c.branch || ''), ac);
    return c.state === 'Running' ? [tr, pipelineRow(c, s)] : [tr];   // a running card always shows its progress
  }));
  drawFilterChips();
}

function pipelineRow(c, s) {
  const tr = el('tr', 'pipeline'), td = el('td'); td.colSpan = 7;
  let idx = PHASES.findIndex((p) => p.id === c.phase);
  if (idx < 0) idx = 1;                                  // a run that started before phases existed: assume Claude is working
  const pipe = el('div', 'pipe');
  PHASES.forEach((p, i) => {
    if (i) pipe.append(el('div', 'link ' + (i <= idx ? (i === idx ? 'cur' : 'done') : '')));
    const st = el('div', 'step ' + (i < idx ? 'done' : i === idx ? 'cur' : 'todo'));
    st.append(el('div', 'dot', i < idx ? '\u2713' : String(i + 1)), el('div', 'lbl', p.name));
    pipe.append(st);
  });
  const head = el('div', 'phead');
  const since = Date.parse(c.run_at);
  const t = el('span', 'elapsed', '00:00:00', 'Time since this run started');
  if (Number.isFinite(since)) t.dataset.runAt = String(since);
  head.append(el('b', '', `Card ${c.number} is being worked on`), t);
  td.append(head, pipe, el('div', 'tiny', PHASES[idx].hint));
  if (s && !s.working) td.append(el('div', 'warnline', 'No active run was found. The Work Manager may have stopped; on restart it marks this card Failed.'));
  tr.append(td);
  return tr;
}

/* ===================== detail panel (the selected card) ===================== */
function readyAnswers() {         // cards with a typed, unsent answer that can actually be continued
  if (!cur) return [];
  return cur.cards.filter((c) => blocked(c) && !(c.state === 'NeedsInput' && c.session === 'closed') && c.workable !== false && c.session_id && !c.answer_pending && (drafts.get(c.number) || '').trim());
}
function refreshMulti() {
  const n = readyAnswers().length;
  $('multi').hidden = n < 2;
  $('sendAll').textContent = `Send ${n} answers`;
  $('sendAll').disabled = false;
}
async function sendAnswer(c, button) {
  const text = (drafts.get(c.number) || '').trim();
  if (!text) return false;
  if (button) button.disabled = true;
  const ok = await api.answer(c.number, text);
  if (ok) drafts.delete(c.number);
  else if (button) { button.textContent = 'Could not send'; button.disabled = false; }
  return ok;
}

/* ===================== work item modal (opens from the table; same content as the Azure DevOps card) ===================== */
const fmtSize = (n) => (n >= 1048576 ? (n / 1048576).toFixed(1) + ' MB' : n >= 1024 ? Math.round(n / 1024) + ' KB' : n > 0 ? n + ' B' : '');
const fmtWhen = (t) => { const d = new Date(t); return Number.isFinite(d.getTime()) ? d.toLocaleString() : ''; };
/* the assistant doing the work (Settings > Work Manager > AI assistant) */
const AI = () => (cur && cur.aiProvider === 'copilot' ? 'Copilot' : 'Claude');
let modalOpen = false;
let selectedAtRender = null;
let detailTab = 'overview';
const SESSION_LABEL = { live: ['Live', 'blue'], waiting: ['Waiting for you', 'amber'], closed: ['Closed · read-only', 'gray'] };

function openDetail(number) {
  selected = number; modalOpen = true; $('modal').hidden = false; document.body.classList.add('modal-open');
  if (cur) { renderTable(cur, true); renderDetail(cur, true); renderCompact(cur, true); }
}
function closeDetail() { modalOpen = false; $('modal').hidden = true; document.body.classList.remove('modal-open'); detailSig = ''; }
$('modalBack').onclick = (e) => { if (e.target === $('modalBack')) closeDetail(); };
document.addEventListener('keydown', (e) => { if (e.key === 'Escape' && modalOpen) closeDetail(); });

const msec = (label, note) => { const d = el('section', 'msec'); const h = el('div', 'msec-h'); h.append(el('div', 'eyebrow', label)); if (note) h.append(el('span', 'tiny', note)); d.append(h); return d; };

function liveView(c) {
  const wrap = el('div', 'livewrap');
  const lines = c.live || [];
  const pane = el('div', 'live');
  if (!lines.length) pane.append(el('div', 'tiny', c.state === 'Running' ? 'Waiting for ' + AI() + ' to start…' : 'No messages could be read for this session.'));
  const who = { claude: AI(), tool: 'Step', you: 'You', start: '' };
  for (const l of lines) {
    const row = el('div', 'lv ' + l.who);
    if (who[l.who]) row.append(el('span', 'lw', who[l.who]));
    row.append(el('span', 'lt', l.text));
    pane.append(row);
  }
  wrap.append(pane);
  return wrap;
}

function cardDetails(c, s) {
  const box = msec('Card details');
  const i = c.info || {};
  const d0 = dev(c, s);
  const facts = el('dl', 'facts');
  const fact = (k, v, mono) => { if (v === undefined || v === null || String(v).trim() === '') return; facts.append(el('dt', '', k), el('dd', mono ? 'mono' : '', String(v))); };
  fact('Work Manager', d0[0]); fact('Details', d0[2] || c.links || '');
  if (blocked(c) && c.reason && c.reason !== d0[2]) fact('Reason', c.reason);
  fact('Type', c.type); fact('ADO state', c.ado_state);
  fact('Assigned to', i.assigned_to); fact('Priority', i.priority); fact('Area', i.area); fact('Iteration', i.iteration);
  fact('Created', i.created ? `${fmtWhen(i.created)}${i.created_by ? ' by ' + i.created_by : ''}` : '');
  fact('Changed', fmtWhen(i.changed));
  fact('State reason', i.reason);
  for (const [k, v] of i.extra || []) { fact(k, /date|changed|activated|resolved$|closed$/i.test(k) && fmtWhen(v) ? fmtWhen(v) : v); }
  fact('Repo', c.repo); fact('Branch', c.branch || 'Not created', true);
  fact('Last updated', c.updated_at ? fmtWhen(c.updated_at) : '');
  box.append(facts);
  if (!c.info) box.append(el('div', 'tiny', 'Board details load on the next sync.'));
  const row = (label, chips) => { if (!chips.length) return; const r = el('div', 'tagrow'); r.append(el('span', 'tiny', label)); for (const x of chips) r.append(x); box.append(r); };
  const tag = (text, tone, title, url) => { const e = chip(text, tone, title); if (url && s.adoUrl) { e.classList.add('link'); e.onclick = () => api.open(url); } return e; };
  row('Tags', String(i.tags || '').split(';').map((t) => t.trim()).filter(Boolean).map((t) => tag(t, 'gray')));
  row('Pull requests', (i.prs || []).map((p) => tag('PR #' + p.id, 'green', 'Open the pull request in Azure DevOps', p.repo && s.adoUrl ? `${s.adoUrl}/_git/${p.repo}/pullrequest/${p.id}` : '')));
  row('Branches', (i.branches || []).map((b) => tag(b, 'blue', b)));
  row('Commits', (i.commits || []).map((h) => tag(h, 'gray')));
  row('Related', (i.related || []).map((r) => tag(`${r.kind} #${r.id}`, 'gray', 'Open in Azure DevOps', s.adoUrl ? `${s.adoUrl}/_workitems/edit/${r.id}` : '')));
  return box;
}

function descriptionSection(c) {
  const box = msec('Description');
  box.append(c.description && c.description.trim() ? el('div', 'prose', c.description) : el('div', 'tiny', 'No description on this card.'));
  if (c.acceptance && c.acceptance.trim()) box.append(el('div', 'tiny', 'Acceptance criteria'), el('div', 'prose', c.acceptance));
  return box;
}

function attachmentsSection(c) {
  const list = (c.info && c.info.attachments) || [];
  const box = msec('Attachments', list.length ? String(list.length) : '');
  if (!list.length) { box.append(el('div', 'tiny', 'No attachments.')); return box; }
  const ul = el('ul', 'detail-list plain');
  for (const a of list) ul.append(el('li', '', `${a.name}${fmtSize(a.size) ? '  ·  ' + fmtSize(a.size) : ''}`));
  box.append(ul);
  return box;
}

function linksSection(c, s) {
  const list = (c.info && c.info.hyperlinks) || [];
  const box = msec('Links', list.length ? String(list.length) : '');
  if (!list.length) { box.append(el('div', 'tiny', 'No links.')); return box; }
  const ul = el('ul', 'detail-list plain');
  for (const h of list) {
    const li = el('li');
    // Any Azure DevOps link opens (other projects and the older visualstudio.com form too); the app still refuses every other address.
    if (/^https:\/\/([^\/?#@:]+\.)?(dev\.azure\.com|visualstudio\.com)(\/|$)/i.test(String(h.url).trim())) { h.url = String(h.url).trim(); const a = el('button', 'work-title', h.url, 'Open in the browser'); a.onclick = () => api.open(h.url); li.append(a); }
    else li.append(el('span', 'mono-s', h.url));
    if (h.comment) li.append(el('span', 'tiny', '  ' + h.comment));
    ul.append(li);
  }
  box.append(ul);
  return box;
}

function commentsSection(c) {
  const i = c.info || {}, n = (i.comments || []).length;
  const box = msec('Comments', n ? (i.comment_count > n ? `latest ${n} of ${i.comment_count}` : String(n)) : '');
  if (!n) { box.append(el('div', 'tiny', 'No comments.')); return box; }
  const list = el('div', 'comments');
  for (const m of i.comments) {
    const item = el('div', 'comment'); item.append(el('div', 'who', [m.by, fmtWhen(m.at)].filter(Boolean).join(' · ')), el('div', 'txt', m.text || ''));
    list.append(item);
  }
  box.append(list);
  return box;
}

const fmtNum = (n) => Number(n || 0).toLocaleString();
function tokenStrip(c) {
  const t = c.tokens;
  const box = el('div', 'tokens');
  if (!t) { box.append(el('div', 'tiny', 'Token use could not be read for this session.')); return box; }
  for (const [label, v, tip] of [['Input tokens', t.input, 'Everything sent to the model, including the cached part'], ['Output tokens', t.output, 'What ' + AI() + ' wrote back'], ['Total tokens', t.total, 'Input plus output']]) {
    const d = el('div', 'tok'); d.title = tip; d.append(el('div', 'eyebrow', label), el('strong', '', fmtNum(v))); box.append(d);
  }
  if (t.cached) box.append(el('div', 'tiny tok-note', `${fmtNum(t.cached)} of the input was cached · ${fmtNum(t.turns)} model turn${t.turns === 1 ? '' : 's'}`));
  return box;
}
function sessionSection(c, s, keepScroll) {
  const se = msec(AI() + ' session');
  se.classList.add('session');
  const [slabel, stone] = c.session_id ? (SESSION_LABEL[c.session] || SESSION_LABEL.closed) : ['No session', 'gray'];
  se.querySelector('.msec-h').append(chip(slabel, stone));
  if (!c.session_id) {
    se.append(el('div', 'tiny', c.state === 'Queued' ? AI() + ' has not started on this card yet.' : 'There is no ' + AI() + ' session for this card.'));
    if (blocked(c)) se.append(intervention(c, s));
    return se;
  }
  if (typeof c.closes_in_s === 'number') { const t = el('div', 'tiny', '', 'The session closes when nobody answers in time (Settings, Work Manager)'); t.dataset.closesAt = String(Date.now() + c.closes_in_s * 1000); se.append(t); }
  se.append(tokenStrip(c));
  const lv = liveView(c); se.append(lv);
  const pane = lv.querySelector('.live');
  if (keepScroll && !keepScroll.end) pane.scrollTop = keepScroll.top; else setTimeout(() => { pane.scrollTop = pane.scrollHeight; }, 0);
  if (c.state === 'Running') {
    const idx = Math.max(0, PHASES.findIndex((p) => p.id === c.phase));
    se.append(el('div', 'tiny', `${PHASES[idx].name}: ${PHASES[idx].hint}`));
    const since = Date.parse(c.run_at);
    if (Number.isFinite(since)) { const t = el('div', 'elapsed', '00:00:00', 'Time since this run started'); t.dataset.runAt = String(since); se.append(t); }
  }
  se.append(intervention(c, s));
  const cmd = s.aiProvider === 'copilot' ? `copilot --resume=${c.session_id}` : `claude --resume ${c.session_id}`;
  const idl = el('div', 'sid'); idl.append(el('code', '', c.session_id, c.session_id));
  const ci = btn('Copy ID', 'small secondary', 'Copy the session id'); ci.onclick = () => copy(c.session_id, ci); idl.append(ci);
  const cl = el('div', 'sid'); cl.append(el('code', '', cmd, cmd));
  const cc = btn('Copy command', 'small secondary', 'Copy the command, then paste it in a terminal to open this session'); cc.onclick = () => copy(cmd, cc); cl.append(cc);
  se.append(idl, cl, el('div', 'tiny', 'Run the command in the repo folder to open this session yourself.'));

  const steps = c.activity || [], w = c.work;
  if (steps.length) { se.append(el('div', 'tiny', 'What it did')); const ol = el('ol', 'detail-list steps'); for (const l of steps) ol.append(el('li', '', l)); se.append(ol); }
  if (w && w.commits && w.commits.length) {
    se.append(el('div', 'tiny', `${w.commits.length} commit(s) on ${c.branch} in ${w.repo}${w.pushed ? ' · pushed' : ' · not pushed yet'}` + (w.uncommitted ? ` · ${w.uncommitted} uncommitted file(s)` : '')));
    const ul = el('ol', 'detail-list'); for (const l of w.commits) ul.append(el('li', '', l)); se.append(ul);
    if (w.file_count) se.append(el('div', 'tiny', `${w.file_count} file(s) changed`), el('pre', 'files', w.files.join('\n') + (w.file_count > w.files.length ? `\n… and ${w.file_count - w.files.length} more` : '')));
  }
  return se;
}

/* the answer box: open while Claude waits for you; read-only once the session is closed or the card is finished */
function intervention(c, s) {
  const perm = el('div', 'permission-box');
  if (blocked(c)) {
    perm.append(chip(c.state === 'Failed' ? (c.waiting_for || 'Failed') : (c.waiting_for || 'Needs you'), c.state === 'Failed' ? 'red' : 'amber'));
    if (c.action) perm.append(el('div', 'hint', c.action));
    if (c.output) perm.append(el('div', 'tiny', AI() + "'s last message"), el('pre', 'out', c.output));
    const why = c.summary || c.reason || ''; if (why) perm.append(el('pre', 'why', why));
    const shut = c.state === 'NeedsInput' && c.session === 'closed';
    const can = c.workable !== false && !!c.session_id && !c.answer_pending && !shut;
    if (c.answer_pending) perm.append(el('div', 'tiny', 'Answer sent. This card runs next, one card at a time.'));
    else if (shut) perm.append(el('div', 'tiny', 'This session was closed because it waited too long for an answer, so it is read-only here. Copy the resume command below and continue it in a terminal.'));
    else if (!c.session_id) perm.append(el('div', 'tiny', 'There is no ' + AI() + ' session to continue (it failed before starting).'));
    else if (c.workable === false) perm.append(el('div', 'tiny', 'This card is no longer open for you in Azure DevOps.'));
    const ta = el('textarea', 'field'); ta.placeholder = shut ? 'Session closed (read-only)' : 'Type your answer to ' + AI() + '’s question.';
    ta.value = drafts.get(c.number) || ''; ta.disabled = !can; ta.rows = 4;
    ta.oninput = () => { drafts.set(c.number, ta.value); refreshMulti(); };
    const send = btn('Send & continue', 'small primary', 'Resumes the ' + AI() + ' session with your answer, then checks and pushes the branch as usual'); send.disabled = !can;
    send.onclick = async () => { if (await sendAnswer(c, send)) setTimeout(tick, 2500); };
    const row = el('div', 'arow'); row.append(send);
    perm.append(ta, row);
  } else if (c.state === 'Running') {
    perm.append(chip('Working', 'blue'), el('div', 'hint', AI() + ' is working on this card. You will be asked here if it needs you.'));
    const stop = btn('Stop', 'small secondary', 'Stop this run now; the card stays in the list'); stop.style.marginTop = '8px';
    stop.onclick = async () => { if (!confirm(`Stop card #${c.number}?`)) return; stop.disabled = true; await api.act(c.number, 'stop'); setTimeout(tick, 1500); };
    perm.append(stop);
  } else {
    const d = dev(c, s);
    perm.classList.add('readonly');
    perm.append(chip(c.state === 'Done' ? 'Completed · read-only' : 'Read-only', 'gray'), el('div', 'hint', d[2] || d[0]));
  }
  return perm;
}

function renderDetail(s, force) {
  if (!modalOpen) return;
  const box = $('detail');
  const c = s.cards.find((x) => x.number === selected);
  if (!c) { closeDetail(); return; }
  const sig = JSON.stringify([c && { ...c, closes_in_s: Math.floor((c.closes_in_s || 0) / 60) }, s.adoUrl, s.working, s.mode]);   // the countdown is drawn by clocks(), so the box is not rebuilt every few seconds
  if (!force && sig === detailSig) return;
  if (!force && document.activeElement && document.activeElement.tagName === 'TEXTAREA' && box.contains(document.activeElement)) return;   // never redraw under a half-typed answer
  const oldLive = box.querySelector('.live');
  const keepScroll = oldLive && selectedAtRender === selected ? { top: oldLive.scrollTop, end: oldLive.scrollTop + oldLive.clientHeight >= oldLive.scrollHeight - 8 } : null;
  const bodyTop = $('modalBody').scrollTop, same = selectedAtRender === selected;
  selectedAtRender = selected;
  detailSig = sig;
  box.replaceChildren();

  const link = s.adoUrl ? `${s.adoUrl}/_workitems/edit/${c.number}` : '';
  const head = $('modalHead'); head.replaceChildren();
  const ht = el('div', 'mh-title');
  ht.append(el('div', 'eyebrow', `WORK ITEM #${c.number}`), el('h3', '', c.title || ''));
  const chips = el('div', 'mh-chips');
  if (c.ado_state) chips.append(chip(c.ado_state, adoTone(c.ado_state)));
  chips.append(devChip(c, s));
  const tag = linkTag(c); if (tag) chips.append(chip(tag, 'green', c.links || c.reason || ''));
  if (c.type) chips.append(chip(c.type, 'gray'));
  ht.append(chips);
  const open = btn('↗ Open in Azure DevOps', 'small secondary', 'Open this work item in the browser', () => link && api.open(link)); open.disabled = !link;
  const x = btn('✕', 'icon-close ghost', 'Close (Esc)', closeDetail); x.setAttribute('aria-label', 'Close');
  head.append(ht, open, x);

  if (!same) detailTab = 'overview';
  const info = c.info || {};
  const tabs = [
    ['overview', 'Overview', ''],
    ['description', 'Description & AC', ''],
    ['attachments', 'Attachments', (info.attachments || []).length || ''],
    ['links', 'Links', (info.hyperlinks || []).length || ''],
    ['session', AI() + ' session', c.session_id ? '●' : ''],
  ];
  if (!tabs.some((t) => t[0] === detailTab)) detailTab = 'overview';
  const bar = $('modalTabs'); bar.replaceChildren();
  for (const [id, label, count] of tabs) {
    const b = el('button', 'modal-tab', label); b.type = 'button'; b.setAttribute('role', 'tab'); b.setAttribute('aria-selected', String(id === detailTab));
    if (count !== '') b.append(el('span', 'count', String(count)));
    b.onclick = () => { detailTab = id; detailSig = ''; renderDetail(cur, true); $('modalBody').scrollTop = 0; };
    bar.append(b);
  }
  if (detailTab === 'overview') box.append(cardDetails(c, s), commentsSection(c));
  else if (detailTab === 'description') box.append(descriptionSection(c));
  else if (detailTab === 'attachments') box.append(attachmentsSection(c));
  else if (detailTab === 'links') box.append(linksSection(c, s));
  else box.append(sessionSection(c, s, keepScroll));
  if (same) $('modalBody').scrollTop = bodyTop;
  clocks();   // a rebuilt run clock must not sit at 00:00:00 until the next second
}

/* ===================== collage: compact work panel ===================== */
function renderCompact(s, force) {
  const sig = JSON.stringify([s.cards.slice(0, 40).map((c) => [c.number, c.title, c.state, c.ado_state]), selected, s.running, s.on, s.working, s.pollPending, s.configured, s.adoUrl, s.counts, filters]);
  if (!force && sig === compactSig) { clocks(); return; }
  compactSig = sig;
  const box = $('cWork'); box.replaceChildren();
  const head = el('div', 'section-head'); head.append(el('h3', '', 'Work Manager'), chip(s.configured === false ? 'Not configured' : s.running ? (s.on ? 'Work Manager on' : 'Work Manager off') : 'Not running', s.configured === false || !s.running ? 'amber' : 'green'));
  box.append(head);
  if (s.configured === false) {
    box.append(el('div', 'tiny', 'The Work Manager is not set up yet.'));
    box.lastChild.style.margin = '12px 0';
    box.append(btn('Open Settings', 'small primary', '', () => api.openSettings('workManager')));
    return;
  }
  const m = el('div'); m.style.cssText = 'display:flex;gap:14px;flex-wrap:wrap;margin-top:13px';
  const mk = (label, id, cls) => { const d = el('div', 'metric'); d.style.cssText = 'padding:0;border:0;min-width:90px'; const st = el('strong', cls || '', '--:--:--'); st.id = id; d.append(el('div', 'eyebrow', label), st); m.append(d); };
  mk('NEXT SYNC', 'c_next', 'countdown'); mk('LAST SYNC', 'c_last');
  const it = el('div', 'metric'); it.style.cssText = 'padding:0;border:0;min-width:90px'; it.append(el('div', 'eyebrow', 'MY WORK ITEMS'), el('strong', '', $('itemCount').textContent)); m.append(it);
  box.append(m);
  const bar = el('div'); bar.style.cssText = 'display:flex;gap:7px;margin-top:10px';
  const poll = btn(s.pollPending ? 'Refreshing…' : '↻ Refresh', 'small', '', () => refreshNow(poll)); poll.disabled = !s.running || s.pollPending;
  const board = btn('↗ ADO board', 'small secondary', '', () => s.adoUrl && api.open(`${s.adoUrl}/_boards`)); board.disabled = !s.adoUrl;
  bar.append(poll, board); box.append(bar);
  box.append(el('div', 'tiny', 'Recent cards')); box.lastChild.style.marginTop = '10px';
  const list = s.cards.filter(matches).slice(0, 4);
  if (!list.length) box.append(el('div', 'empty', 'No cards yet.'));
  for (const c of list) {
    const b = el('button', 'compact-card' + (selected === c.number ? ' active' : ''));
    const d = dev(c, s);
    b.append(el('strong', '', `#${c.number} · ${c.ado_state || c.state}`), el('span', '', c.title || ''), el('small', '', d[0]));
    b.onclick = () => select(c.number);
    box.append(b);
  }
  const sel = s.cards.find((c) => c.number === selected);
  if (sel) {
    const line = el('div', 'tiny'); line.style.marginTop = '10px';
    line.append(`Selected: #${sel.number} · ${blocked(sel) ? (sel.waiting_for || 'needs you') : dev(sel, s)[0]}  `);
    const o = btn('Open details ›', 'small ghost', 'Show this card in the Work Manager view', () => { prefs.service = 'work'; setPref('view', 'focus'); window.uiPrefs.set('service', 'work'); openDetail(sel.number); });
    line.append(o); box.append(line);
  }
  clocks();
}

/* ===================== clocks, header and refresh ===================== */
function clocks() {
  const s = cur; if (!s) return;
  try {   // one odd element must never stop the sync clocks below
    for (const e of document.querySelectorAll('[data-closes-at]')) { const ms = Number(e.dataset.closesAt) - Date.now(); e.textContent = ms > 0 ? `Closes in ${hms(ms)} if not answered` : 'Closing…'; }
    for (const e of document.querySelectorAll('[data-run-at]')) { const t = Number(e.dataset.runAt); if (Number.isFinite(t)) e.textContent = hms(Date.now() - t); }
  } catch { /* the sync clocks still run */ }
  const since = Date.now() - seenAt;               // time since the snapshot arrived
  let nextText, nextTitle;
  if (!s.running || !s.on || !s.nextPoll) { nextText = '--:--:--'; nextTitle = !s.running ? 'Work Manager is not running' : !s.on ? 'Paused: the Work Manager is off' : 'Starting'; }
  else { const left = s.nextPoll - (s.now + since); nextText = left > 0 ? hms(left) : 'Syncing…'; nextTitle = 'Time until the next automatic sync with Azure DevOps'; }
  const lp = s.lastPoll;
  let lastText = '--:--:--', lastTitle = 'No sync yet', bad = false;
  if (lp) {
    bad = !lp.ok;
    lastText = lp.ok ? new Date(lp.at).toLocaleTimeString([], { hour12: false }) : 'Failed';
    lastTitle = lp.ok ? `${hms(s.now + since - lp.at)} ago` : `Failed${lp.error ? ': ' + lp.error : ''}`;
  }
  for (const [id, text, title, isBad] of [['next', nextText, nextTitle, false], ['last', lastText, lastTitle, bad], ['c_next', nextText, nextTitle, false], ['c_last', lastText, lastTitle, bad]]) {
    const e = $(id); if (!e) continue;
    e.textContent = text; e.title = title; e.classList.toggle('err', isBad);
  }
}

const PILL = { off: ['gray', 'Work Manager off'], bad: ['red', 'Work Manager not running'], on: ['green', 'Work Manager on'], working: ['solid', 'Work Manager working'] };
function setPill(kind, text) { const p = $('pill'); p.className = 'status-chip ' + PILL[kind][0]; p.textContent = text || PILL[kind][1]; }
const agoText = (secs) => { const m = Math.max(0, Math.round(secs / 60)); return m < 1 ? 'just now' : m < 60 ? `${m} min ago` : m < 1440 ? `${Math.round(m / 60)} h ago` : `${Math.round(m / 1440)} d ago`; };
function renderGraph(s) {
  const g = s.graph, box = $('graphStrip');
  box.hidden = !g || !g.configured;
  if (box.hidden) return;
  const now = g.now + (Date.now() - seenAt) / 1000;
  const status = $('gStatus'); status.replaceChildren();
  if (g.running) {
    status.append(chip('Updating', 'blue'), el('span', '', g.current ? ` ${g.current.repo} · ${g.current.branch}` : ''));
  } else {
    const last = Math.max(0, ...g.targets.map((t) => t.last_ok || 0));
    status.append(el('span', '', last ? `Last updated ${agoText(now - last)}` : 'Not updated yet'));
    if (g.message) status.append(el('span', 'g-note', ' · ' + g.message));
  }
  const list = $('gTargets'); list.replaceChildren();
  for (const t of g.targets) {
    const active = g.running && g.current && g.current.repo === t.repo && g.current.branch === t.branch;
    const when = active ? 'updating now' : t.ok === false ? `failed: ${t.message || 'see the log'}` : t.last_ok ? `updated ${agoText(now - t.last_ok)}` : 'not updated yet';
    const row = el('div', 'g-row' + (t.ok === false && !active ? ' bad' : ''));
    row.append(el('span', 'g-name', `${t.repo} · ${t.branch}`), el('span', 'g-when', when));
    list.append(row);
  }
  const b = $('gUpdate');
  b.disabled = !g.can_update; b.title = g.can_update ? 'Update the graph for the repos and branches set in Settings' : g.why_not;
  b.textContent = g.running ? 'Updating…' : 'Update graph';
}
$('gUpdate').onclick = async () => { $('gUpdate').disabled = true; await api.graph.now(); setTimeout(tick, 1500); };

function render(s) {
  cur = s; seenAt = Date.now();
  if (s && s.version) $('footVer').textContent = 'v' + s.version;
  if (!s) { setPill('bad', 'Work Manager not linked'); return; }
  const unconfigured = s.configured === false;       // nothing is shown until it is set up in Settings
  $('notConfigured').hidden = !unconfigured; $('dash').hidden = unconfigured;
  if (unconfigured) {
    setPill('off', 'Work Manager not configured');
    $('ncMissing').textContent = s.missing && s.missing.length ? `Still needed: ${s.missing.join(', ')}` : '';
    renderCompact(s);
    return;
  }
  if (!s.running) setPill('bad'); else if (!s.on) setPill('off'); else setPill(s.working ? 'working' : 'on');
  clocks();
  $('pollNow').disabled = !s.running || s.pollPending;
  if (s.pollPending) { if (!pollSince) pollSince = Date.now(); } else pollSince = 0;
  drawPollBtn(s.pollPending);
  $('board').disabled = !s.adoUrl;
  renderStats(s);
  renderGraph(s);
  renderTable(s);
  renderDetail(s);
  renderCompact(s);
  refreshMulti();
}

/* the Refresh button counts the seconds while a sync is running, so a slow one can be told from a stuck one */
let pollSince = 0, pollBusy = false;
const clock = (ms) => { const t = Math.floor(ms / 1000); return t < 60 ? `${t}s` : `${Math.floor(t / 60)}:${String(t % 60).padStart(2, '0')}`; };
function drawPollBtn(busy = pollBusy) {
  pollBusy = busy;
  const b = $('pollNow'), ms = pollSince ? Date.now() - pollSince : 0;
  b.textContent = busy ? `↻ Refreshing… ${clock(ms)}` : '↻ Refresh';
  b.title = !busy ? 'Fetch the latest from the board now' : ms > 60000 ? 'This is taking longer than usual: Azure DevOps may be slow or the connection stuck. It keeps trying; the button comes back when it ends.' : 'Fetching the latest from the board…';
}
setInterval(() => { if (pollBusy) drawPollBtn(); }, 1000);
async function tick() {
  if (gated) return;
  try { render(await api.get()); } catch { /* window closing */ }
}
$('ncOpen').onclick = () => api.openSettings('workManager');
api.onRefresh(() => tick());
async function refreshNow(b) {      // ask for a sync, then re-read a few times so the new board data and sync time show up as soon as it lands
  if (b) { b.disabled = true; pollSince = Date.now(); drawPollBtn(true); }
  for (const k of Object.keys(filters)) filters[k] = '';   // Refresh shows every card, not a filtered subset
  syncFilterInputs(); drawFilterChips(); if (cur) { renderTable(cur, true); renderCompact(cur, true); }
  await api.pollNow(); tick();
  for (const ms of [1200, 2500, 5000, 9000]) setTimeout(tick, ms);
}
$('pollNow').onclick = () => refreshNow($('pollNow'));
$('board').onclick = () => { if (cur && cur.adoUrl) api.open(`${cur.adoUrl}/_boards`); };
$('sendAll').onclick = async () => {
  $('sendAll').disabled = true;
  for (const c of readyAnswers()) await sendAnswer(c, null);
  setTimeout(tick, 2500);
};

/* ===================== YouTube: the real site, shown inside this window (or hidden, still playing) ===================== */
const ytWant = () => localStorage.getItem('ytShow') !== '0';
let yt = { open: false, title: '' }, ytStopped = false, ytGo = null, ytKey = '';
function ytOnScreen() {      // the YouTube page is the visible one and nothing is drawn over it
  const host = $('ytHost');
  return !!host && host.offsetParent !== null && $('settingsLayer').hidden && !modalOpen && !gated && !document.hidden;
}
function ytDraw() {
  const hidden = !ytWant(), msg = ytStopped ? 'YouTube is stopped.' : hidden ? 'Video hidden. It keeps playing.' : yt.open ? '' : 'Opening YouTube…';
  const now = ytStopped || !yt.open ? 'Not open' : yt.title ? `${hidden ? 'Playing (video hidden)' : 'Watching'}: ${yt.title}` : (hidden ? 'Video hidden: nothing playing yet' : 'Search for anything to play');
  $('ytNow').textContent = now; $('c_ytNow').textContent = now; $('ytMsg').textContent = msg;
  $('ytToggle').textContent = hidden ? 'Show video' : 'Hide video';
  $('ytStop').textContent = ytStopped ? 'Open YouTube' : 'Stop'; $('c_ytStop').hidden = ytStopped || !yt.open;
}
async function ytSync() {
  try {
    const on = ytOnScreen() && !ytStopped, r = $('ytHost').getBoundingClientRect();
    const key = [on, ytWant(), Math.round(r.x), Math.round(r.y), Math.round(r.width), Math.round(r.height), ytGo].join();
    if (key !== ytKey || !yt.open) {
      ytKey = key;
      yt = await api.music.ytView(r.x, r.y, r.width, r.height, on, ytWant(), ytGo); ytGo = null;
    } else yt = await api.music.ytStatus();
    ytDraw();
  } catch { /* window closing */ }
}
$('ytToggle').onclick = () => { localStorage.setItem('ytShow', ytWant() ? '0' : '1'); ytKey = ''; ytSync(); };
$('ytHome').onclick = () => { ytStopped = false; ytGo = 'https://www.youtube.com/'; ytKey = ''; ytSync(); };
$('ytStop').onclick = async () => { if (ytStopped) { ytStopped = false; ytKey = ''; ytSync(); } else { ytStopped = true; yt = await api.music.ytClose(); ytKey = ''; ytDraw(); } };
$('c_ytOpen').onclick = () => { ytStopped = false; prefs.service = 'music'; setPref('view', 'focus'); window.uiPrefs.set('service', 'music'); ytKey = ''; };
$('c_ytStop').onclick = () => $('ytStop').click();
$('c_codeOpen').onclick = () => { prefs.service = 'code'; setPref('view', 'focus'); window.uiPrefs.set('service', 'code'); };
window.addEventListener('resize', () => { ytKey = ''; ytSync(); });
setInterval(ytSync, 500);

/* ===================== self-lock screen: checked before anything else, even the sign-in gate =====================
 * A lock can trip in the background (a debugger just attached, too many wrong sign-ins) while this
 * window is already open and past the gate -- re-polled on a timer below, not just once at startup,
 * so the person doesn't have to fully quit the tray app (a refocus alone does not reload the page). */
async function checkLock() {
  const s = await window.settings.lock.status().catch(() => null);
  if (!s || !s.locked) return false;
  if ($('lock').hidden) {
    const isVm = s.reason === 'virtual machine';
    $('lockCode').textContent = isVm ? '' : 'Code: ' + (s.code || '');
    $('lockKey').closest('.gate-card').querySelectorAll('.vm-hide').forEach((e) => { e.hidden = isVm; });
    $('lockSignInLabel').textContent = isVm ? 'This looks like a virtual machine. Sign in below to continue.' : 'Admin / Developer unlock';
    document.body.classList.add('gated');
    $('lock').hidden = false;
    for (const e of document.body.children) if (e.id !== 'lock' && e.tagName !== 'SCRIPT') e.inert = true;
  }
  return true;
}
setInterval(checkLock, 4000);
$('lockGo').onclick = async () => {
  $('lockMsg').textContent = '';
  const r = await window.settings.lock.unlock($('lockKey').value);
  if (!r.ok) { $('lockMsg').textContent = r.error; return; }
  location.reload();
};
$('lockKey').onkeydown = (e) => { if (e.key === 'Enter') $('lockGo').click(); };
$('lockDevGo').onclick = async () => {
  $('lockDevMsg').textContent = '';
  const r = await window.settings.lock.devGenerate($('lockDevId').value, $('lockDevPw').value);
  if (!r.ok) { $('lockDevMsg').textContent = r.error; return; }
  if (r.cleared) { location.reload(); return; }   // a VM-reason lock: any sign-in already cleared it, there is no key to copy
  $('lockKey').value = r.key;
  $('lockDevMsg').textContent = 'Key computed and filled in above. Click Unlock.';
};

/* ===================== sign-in gate: asked first, every time the app starts ===================== */
let gated = true, creating = false, hasUser = true;
function setGate(on) {
  gated = on;
  document.body.classList.toggle('gated', on);
  $('gate').hidden = !on;
  for (const e of document.body.children) if (e.id !== 'gate' && e.tagName !== 'SCRIPT') e.inert = on;
}
function drawGate() {
  $('gateSub').textContent = creating ? 'Create your account' : 'Sign in to continue';
  $('gId').placeholder = creating ? 'Username or email' : 'ID or email';
  $('gPw2').hidden = !creating;
  $('gGo').textContent = creating ? 'Create account' : 'Sign in';
  $('gateTabs').hidden = hasUser;   // "Create account" is offered only until the one user account exists
  $('gtIn').className = creating ? '' : 'sel'; $('gtNew').className = creating ? 'sel' : '';
  $('gMsg').textContent = '';
}
let gateStarted = false, offline = false;
/* a running counter on the "Checking…" screen, so a slow check can be told from a stuck one */
const checkStart = Date.now();
const checkTimer = setInterval(() => {
  if ($('gateChecking').hidden) { clearInterval(checkTimer); return; }
  $('gTimer').textContent = Math.floor((Date.now() - checkStart) / 1000) + 's';
}, 250);
/* an unanswered or failed check counts as offline, so the screen is never left blank */
const netOnline = () => new Promise((resolve) => {
  const t = setTimeout(() => resolve(false), 5000);
  try { window.settings.net.online().then((v) => { clearTimeout(t); resolve(v === true); }, () => { clearTimeout(t); resolve(false); }); }
  catch { clearTimeout(t); resolve(false); }
});
function showOffline(on) {
  offline = on;
  $('gateChecking').hidden = true;
  $('gateOffline').hidden = !on; $('gateForm').hidden = on;
  $('gOffMsg').textContent = '';
}
async function openGate() {
  setGate(true); gateStarted = true;
  if (!(await netOnline())) { showOffline(true); return; }   // no sign-in is offered until the computer is online
  showOffline(false);
  const s = await window.settings.session.get().catch(() => null);
  if (s && s.role && s.role !== 'none') { await enter(); return; }
  hasUser = !s || s.hasUser !== false; creating = false;
  drawGate(); $('gId').focus();
}
async function enter() {
  setGate(false);
  const p = await window.uiPrefs.get().catch(() => null);
  if (p) prefs = { ...prefs, ...p };
  applyLayout(); tick();
}
$('gRetry').onclick = async () => {
  $('gRetry').disabled = true; $('gOffMsg').textContent = 'Checking…';
  const on = await netOnline(); $('gRetry').disabled = false;
  if (on) await openGate(); else $('gOffMsg').textContent = 'Still no internet connection.';
};
/* while the sign-in screen is up, follow the connection: offline hides the form, back online brings it back */
setInterval(async () => {
  if (!gated || !gateStarted) return;
  const on = await netOnline();
  if (!on && !offline) showOffline(true);
  else if (on && offline) await openGate();
}, 4000);
$('gtIn').onclick = () => { creating = false; drawGate(); $('gId').focus(); };
$('gtNew').onclick = () => { creating = true; drawGate(); $('gId').focus(); };
$('gateForm').onsubmit = async (e) => {
  e.preventDefault();
  const id = $('gId').value, pw = $('gPw').value;
  if (creating && pw !== $('gPw2').value) { $('gMsg').textContent = 'The two passwords do not match.'; return; }
  $('gGo').disabled = true;
  const r = creating ? await window.settings.session.createAccount(id, pw) : await window.settings.session.signIn(id, pw);
  $('gGo').disabled = false; $('gPw').value = ''; $('gPw2').value = '';
  if (!r.ok) { $('gMsg').textContent = r.error; return; }
  $('gId').value = ''; await enter();
};
window.openGate = openGate;
/* signing out (from Settings) brings the gate back */
if (window.__TAURI__) window.__TAURI__.event.listen('ui', (e) => { if (e.payload && e.payload.role === 'none' && !gated) openGate(); });

/* ===================== start ===================== */
buildHead();
applyLayout();
Promise.race([checkLock(), new Promise((r) => setTimeout(() => r(false), 6000))]).then((locked) => { if (!locked) openGate(); });
setInterval(tick, 3000);
setInterval(clocks, 1000);
/* A minimized or hidden window has its timers paused, so on return the clocks and the snapshot are stale. Catch up at once. */
const wake = () => { if (document.visibilityState === 'hidden') return; clocks(); tick(); };
document.addEventListener('visibilitychange', wake);
window.addEventListener('focus', wake);
window.addEventListener('resize', () => { clocks(); });
