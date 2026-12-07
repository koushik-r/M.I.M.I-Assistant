const $ = (id) => document.getElementById(id);
const api = window.workManager;
const pad = (n) => String(n).padStart(2, '0');
const hms = (ms) => { const t = Math.max(0, Math.floor(ms / 1000)); return `${pad(Math.floor(t / 3600))}:${pad(Math.floor(t / 60) % 60)}:${pad(t % 60)}`; };

let cur = null;                     // last Work Manager snapshot
let seenAt = 0;                     // when it arrived (the clocks count from here)
let prefs = { theme: 'graphite', view: 'focus', service: 'work', position: 'left', workWidth: 55 };
let selected = null;                // card number shown in the detail panel
let lastSig = '', detailSig = '', compactSig = '';
const drafts = new Map();           // card number -> answer typed but not sent yet (survives the 3-second refresh)
const filters = { num: '', type: '', ado: '', title: '', dev: '', branch: '' };

// The steps a running card goes through. `id` matches the Work Manager's phase.
const PHASES = [
  { id: 'preparing', name: 'Preparing', hint: 'Fetching the repos and checking they are clean' },
  { id: 'claude', name: 'Claude working', hint: 'Reading the card, changing code and committing on the branch. This is the long step' },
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
function applyLayout() {
  const collage = prefs.view === 'collage';
  $('focus').hidden = collage; $('collage').hidden = !collage; $('tabs').hidden = collage;
  $('viewLabel').textContent = collage ? 'Focus view' : 'Collage view';
  $('viewIcon').textContent = collage ? '▣' : '▦';
  $('footView').textContent = collage ? 'COLLAGE VIEW' : 'FOCUS VIEW';
  $('workView').hidden = prefs.service !== 'work'; $('musicView').hidden = prefs.service !== 'music';
  for (const t of document.querySelectorAll('.service-tab')) {
    const on = t.dataset.service === prefs.service;
    t.classList.toggle('active', on); t.querySelector('.tab-active').hidden = !on;
  }
  for (const b of $('posSeg').querySelectorAll('button')) b.classList.toggle('active', b.dataset.position === prefs.position);
  if (document.activeElement !== $('workWidth')) $('workWidth').value = prefs.workWidth;
  $('widthLabel').textContent = prefs.workWidth + '%';
  $('collageGrid').style.setProperty('--work-width', prefs.workWidth + '%');
  $('cWorkPanel').style.order = prefs.position === 'left' ? 0 : 2;
  $('cMusicPanel').style.order = 1;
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

// Why a card is not being worked on: a PR/branch is linked in Azure DevOps, or a branch with its number exists.
function linkTag(c) {
  if (c.links) {
    const pr = /Pull Request/.test(c.links), br = /Branch/.test(c.links);
    return pr && br ? 'PR + branch linked' : pr ? 'PR linked' : 'Branch linked';
  }
  if (c.state === 'Skipped' && /^Already has/.test(c.reason || '')) return /Pull Request/.test(c.reason) ? 'PR linked' : 'Branch exists';
  return '';
}

// One development-status chip per card: what the Work Manager has done / will do with it. [label, class, tooltip]
function dev(c, s) {
  const tag = linkTag(c);
  if (c.ado_state && c.workable === false && c.state !== 'Done') {
    const gone = c.ado_state === 'Not on board' || !(s.fetchStates || []).includes(c.ado_state);
    return gone ? ['Closed / moved in ADO', 'd-ado', `No longer open for you in Azure DevOps (${c.ado_state}); it will not be worked on.`]
                : ['In progress in ADO', 'd-ado', 'Someone is working on it in Azure DevOps; the Work Manager never touches it.'];
  }
  if (tag && c.state === 'Queued') return ['Left alone', 'd-skip', c.links || ''];
  switch (c.state) {
    case 'Queued': if (c.answer_pending) return ['Answer sent: waiting its turn', 'd-queued', 'It resumes its Claude session when the card before it finishes'];
      return c.approved ? ['Queued (chosen)', 'd-queued', ''] : s.mode === 'manual' ? ['Waiting for you to choose', 'd-queued', ''] : ['Queued', 'd-queued', ''];
    case 'Running': return [phaseName(c.phase) ? `Running: ${phaseName(c.phase)}` : 'Running', 'd-running spin', ''];
    case 'Done': return ['Done', 'd-done', c.summary || ''];
    case 'NeedsInput': return [c.waiting_for || 'Needs input', 'd-needs', c.summary || c.reason || ''];
    case 'Failed': return [c.waiting_for || 'Failed', 'd-failed', c.reason || ''];
    case 'Skipped': return [tag ? 'Left alone' : 'Skipped', 'd-skip', c.reason || ''];
    default: return [c.state, 'd-skip', ''];
  }
}
const devChip = (c, s) => { const d = dev(c, s); const e = chip(d[0], DEV_TONE[d[1].split(' ')[0]] || 'gray', d[2]); if (d[1].includes('spin')) e.classList.add('spin'); return e; };
const blocked = (c) => ['NeedsInput', 'Failed'].includes(c.state);

/* ===================== stats ===================== */
function metric(parent, label, value, cls, note) {
  const m = el('div', 'metric' + (cls ? ' ' + cls : ''));
  m.append(el('div', 'eyebrow', label), el('strong', '', value));
  if (note) m.append(el('i', '', note));
  parent.append(m);
}
function renderStats(s) {
  const a = $('adoStats'); a.replaceChildren();
  const states = s.fetchStates && s.fetchStates.length ? s.fetchStates : Object.keys(s.adoCounts || {});
  for (const st of states) {
    const worked = (s.workStates || []).includes(st);
    metric(a, st, (s.adoCounts || {})[st] || 0, worked ? '' : 'dim', worked ? 'worked on' : 'view only');
  }
  const k = s.counts, d = $('devStats'); d.replaceChildren();
  metric(d, 'Queued', k.queued); metric(d, 'Running', k.running); metric(d, 'Done', k.done);
  metric(d, 'Needs you', k.failed + k.needsInput, k.failed + k.needsInput ? 'warn' : '');
  metric(d, 'Left alone (PR / branch)', k.linked, 'dim');
  const total = states.reduce((n, st) => n + ((s.adoCounts || {})[st] || 0), 0);
  $('itemCount').textContent = String(total || s.counts.total || 0);
  const chipEl = $('adoChip');
  const tail = (s.adoUrl || '').replace(/^https:\/\/(dev\.azure\.com\/)?/, '');
  chipEl.hidden = !tail; chipEl.textContent = tail; chipEl.title = s.adoUrl || '';
}

/* ===================== work table: header filters ===================== */
const COLUMNS = [['num', '#', 'text'], ['type', 'Type', 'select'], ['ado', 'ADO state', 'select'], ['title', 'Title', 'text'],
  ['dev', 'Development', 'select'], ['branch', 'Branch', 'text'], ['act', 'Actions', null]];
const DEV_FILTERS = [['', 'All'], ['ado', 'In my queue (New / Dev Queue)'], ['needs', 'Needs me'], ['running', 'Running'], ['done', 'Done']];
const menus = {}, marks = {};
let openMenu = '';
function buildHead() {
  const tr = $('thead');
  for (const [key, label, kind] of COLUMNS) {
    const th = el('th');
    if (!kind) { th.textContent = label; tr.append(th); continue; }
    const inner = el('span', 'th-inner');
    const b = el('button', 'column-filter'); b.type = 'button';
    marks[key] = el('span', 'filter-mark', '⌄');
    b.append(label + ' ', marks[key]);
    const menu = el('div', 'filter-menu'); menu.hidden = true;
    menu.append(el('label', '', kind === 'text' ? `Search ${label.toLowerCase()}` : `Filter ${label.toLowerCase()}`));
    let field;
    if (kind === 'text') { field = el('input', 'field'); field.type = 'text'; field.placeholder = 'Type to filter'; }
    else { field = el('select', 'field'); }
    field.oninput = field.onchange = () => { filters[key] = field.value; updateMarks(); if (cur) renderTable(cur); };
    const clear = btn('Clear filter', 'small secondary', '', () => { filters[key] = ''; field.value = ''; updateMarks(); toggleMenu(''); if (cur) renderTable(cur); });
    menu.append(field, clear);
    menu.onclick = (ev) => ev.stopPropagation();
    b.onclick = (ev) => { ev.stopPropagation(); toggleMenu(openMenu === key ? '' : key); if (openMenu === key && field.focus) field.focus(); };
    inner.append(b, menu); th.append(inner); tr.append(th);
    menus[key] = { menu, field, kind };
  }
  fillSelect('dev', DEV_FILTERS);
}
function toggleMenu(key) { openMenu = key; for (const [k, m] of Object.entries(menus)) m.menu.hidden = k !== key; }
document.addEventListener('click', (ev) => { if (openMenu && !ev.target.closest('.th-inner')) toggleMenu(''); });
function updateMarks() { for (const k of Object.keys(marks)) marks[k].textContent = filters[k] ? '●' : '⌄'; }
function fillSelect(key, options) {                 // options: [[value, label]]
  const f = menus[key].field, sig = JSON.stringify(options);
  if (f.dataset.sig === sig) return;
  f.dataset.sig = sig;
  f.replaceChildren(...options.map(([v, l]) => Object.assign(el('option'), { value: v, textContent: l })));
  f.value = filters[key] || '';
}
function syncFilterOptions(s) {
  const uniq = (fn) => [...new Set(s.cards.map(fn).filter(Boolean))].sort();
  fillSelect('type', [['', 'All'], ...uniq((c) => c.type).map((v) => [v, v])]);
  fillSelect('ado', [['', 'All'], ...uniq((c) => c.ado_state).map((v) => [v, v])]);
}
$('clearAllFilters').onclick = () => {
  for (const k of Object.keys(filters)) { filters[k] = ''; if (menus[k]) menus[k].field.value = ''; }
  updateMarks(); toggleMenu(''); if (cur) renderTable(cur);
};

function matches(c) {
  const f = filters, has = (v, q) => String(v || '').toLowerCase().includes(q.trim().toLowerCase());
  if (f.num && !String(c.number).includes(f.num.trim())) return false;
  if (f.type && c.type !== f.type) return false;
  if (f.ado && c.ado_state !== f.ado) return false;
  if (f.title && !has(c.title, f.title)) return false;
  if (f.branch && !has(c.branch, f.branch)) return false;
  if (f.dev === 'ado' && c.workable === false) return false;
  if (f.dev === 'needs' && !blocked(c)) return false;
  if (f.dev === 'running' && c.state !== 'Running') return false;
  if (f.dev === 'done' && c.state !== 'Done') return false;
  return true;
}

function select(number) { selected = number; if (cur) { renderTable(cur, true); renderDetail(cur, true); renderCompact(cur, true); } }

function renderTable(s, force) {
  const sig = JSON.stringify([s.cards, s.mode, s.running, s.working, filters, selected, s.adoUrl, s.fetchStates]);
  if (!force && sig === lastSig) return;     // nothing changed: keep the DOM (and its animations) as it is
  lastSig = sig;
  syncFilterOptions(s);
  const rows = s.cards.filter(matches);
  // Cards that need something from you come first; closed / left-alone / finished ones sink to the bottom.
  const rank = (c) => (c.state === 'Running' ? 0 : blocked(c) && c.workable !== false ? 1
    : c.state === 'Queued' && c.workable !== false && !linkTag(c) ? 2 : c.state === 'Queued' || c.state === 'Skipped' ? 3 : 4);
  rows.sort((x, y) => rank(x) - rank(y));
  if (!rows.some((c) => c.number === selected)) selected = rows.length ? rows[0].number : null;
  $('empty').hidden = rows.length > 0;
  $('matchChip').textContent = `${rows.length} matching`;
  const manual = s.mode === 'manual';
  $('rows').replaceChildren(...rows.flatMap((c) => {
    const tr = el('tr', selected === c.number ? 'selected' : '');
    tr.onclick = (ev) => { if (!ev.target.closest('button, a')) select(c.number); };
    const n = el('td'); const nb = el('button', 'work-id', c.number); nb.onclick = () => select(c.number); n.append(nb);
    const t = el('td', '', '', c.title); const ta = el('button', 'work-title', c.title || ''); ta.onclick = () => select(c.number); t.append(ta);
    const st = el('td'); if (c.ado_state) st.append(chip(c.ado_state, adoTone(c.ado_state))); else st.append(el('span', 'tiny', '-', 'Not refreshed from Azure DevOps yet'));
    const dt = el('td', 'dev'); dt.append(devChip(c, s));
    const tag = linkTag(c);
    if (tag) dt.append(el('span', 'tagchip', tag, c.links || c.reason));
    if (blocked(c)) dt.append(el('span', 'tagchip halt', 'Halted', c.reason || c.summary || ''));
    const ac = el('td', 'act');
    const workable = c.workable !== false && !tag;
    const act = (kind, b, after = 2500) => async () => { b.disabled = true; await api.act(c.number, kind); setTimeout(tick, after); };
    if (c.state === 'Running') {
      const b = btn('Stop', 'small danger', 'Kill the running Claude session. The card is parked as "Stopped by you" so you can fix it by hand.');
      b.onclick = async () => { if (!confirm(`Stop card ${c.number}? Claude is killed; unfinished work stays in the repo.`)) return; b.disabled = true; await api.act(c.number, 'stop'); setTimeout(tick, 4000); };
      ac.append(b);
    }
    if (manual && c.state === 'Queued' && workable) {
      const b = btn(c.approved ? 'Cancel' : 'Work on this', 'small');
      b.onclick = async () => { b.disabled = true; await api.approve(c.number, !c.approved); setTimeout(tick, 1500); };
      ac.append(b);
    }
    if (c.state === 'Queued' && workable) {            // choose NOT to work on this card
      const b = btn("Don't work", 'small secondary', 'Skip this card; you can restore it later'); b.onclick = act('skip', b); ac.append(b);
    }
    if (c.state === 'Skipped' && c.reason === 'Skipped by user' && c.ado_state && c.workable !== false) {
      const b = btn('Restore', 'small secondary', 'Put it back in the queue'); b.onclick = act('retry', b); ac.append(b);
    }
    if (blocked(c) || (c.state === 'Skipped' && !tag && c.reason !== 'Skipped by user')) {
      for (const [kind, label] of [['remove', 'Remove'], ['skip', 'Skip']]) {
        const b = btn(label, 'small secondary', kind === 'remove' ? 'Remove this card from the list (nothing changes in Azure DevOps)' : 'Give up on this card but keep it listed');
        b.onclick = async () => { if (kind === 'remove' && !confirm(`Remove card ${c.number} from the list?`)) return; b.disabled = true; await api.act(c.number, kind); setTimeout(tick, 2500); };
        ac.append(b);
      }
    }
    if (blocked(c)) tr.classList.add('blocked');
    tr.append(n, el('td', '', c.type), st, t, dt, el('td', 'branch', c.branch || '', c.branch || ''), ac);
    return c.state === 'Running' ? [tr, pipelineRow(c, s)] : [tr];   // a running card always shows its progress
  }));
  updateMarks();
}

// Progress of a card that is being worked on: the pipeline steps, a spinner on the current one, and a live timer.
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
  if (s && !s.working) td.append(el('div', 'warnline', 'No active run was found. The Work Manager may have stopped; on restart it marks this card Failed and you can Retry it.'));
  tr.append(td);
  return tr;
}

/* ===================== detail panel (the selected card) ===================== */
function readyAnswers() {         // cards with a typed, unsent answer that can actually be continued
  if (!cur) return [];
  return cur.cards.filter((c) => blocked(c) && c.workable !== false && c.session_id && !c.answer_pending && (drafts.get(c.number) || '').trim());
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

function renderDetail(s, force) {
  const box = $('detail');
  const c = s.cards.find((x) => x.number === selected);
  const sig = JSON.stringify([c, s.adoUrl, s.working, s.mode]);
  if (!force && sig === detailSig) return;
  if (!force && document.activeElement && document.activeElement.tagName === 'TEXTAREA' && box.contains(document.activeElement)) return;   // never redraw under a half-typed answer
  detailSig = sig;
  box.replaceChildren();
  const head = el('div', 'section-head'); head.append(el('h3', '', 'Work item details'), chip(c ? 'Selected' : 'None', 'blue'));
  box.append(head);
  if (!c) { box.append(el('div', 'empty', 'No card selected.')); return; }

  const link = s.adoUrl ? `${s.adoUrl}/_workitems/edit/${c.number}` : '';
  const idRow = el('div', 'section-head'); idRow.append(el('h3', '', '#' + c.number));
  const open = btn('↗ Open in Azure DevOps', 'small secondary', 'Open this work item in the browser', () => link && api.open(link)); open.disabled = !link;
  idRow.append(open);
  box.append(idRow, el('div', 'detail-title', c.title || ''));
  const chips = el('div'); chips.style.cssText = 'display:flex;gap:6px;flex-wrap:wrap';
  if (c.ado_state) chips.append(chip(c.ado_state, adoTone(c.ado_state)));
  chips.append(devChip(c, s));
  const tag = linkTag(c); if (tag) chips.append(chip(tag, 'green', c.links || c.reason || ''));
  if (c.type) chips.append(chip(c.type, 'gray'));
  box.append(chips, el('div', 'detail-sep'));

  const br = el('div'); br.append(el('div', 'eyebrow', 'Branch'), el('div', 'tiny', c.branch || 'Not created')); br.lastChild.style.cssText = 'margin-top:4px;word-break:break-word;color:var(--text)';
  box.append(br);
  if (c.session_id) {
    const se = el('div'); se.append(el('div', 'eyebrow', 'Claude session'));
    const r = btn('Copy resume command', 'small secondary', `Copy: claude --resume ${c.session_id}`); r.style.marginTop = '4px';
    r.onclick = () => copy(`claude --resume ${c.session_id}`, r);
    se.append(r); box.append(se);
  }
  box.append(el('div', 'detail-sep'), el('div', 'eyebrow', 'Progress so far'));
  const w = c.work;
  if (c.state === 'Running') {
    const idx = Math.max(0, PHASES.findIndex((p) => p.id === c.phase));
    const ol = el('ol', 'detail-list');
    PHASES.slice(0, idx + 1).forEach((p, i) => ol.append(el('li', '', i < idx ? `${p.name} (done)` : `${p.name}: ${p.hint}`)));
    box.append(ol);
    const since = Date.parse(c.run_at);
    if (Number.isFinite(since)) { const t = el('div', 'elapsed', '00:00:00', 'Time since this run started'); t.dataset.runAt = String(since); box.append(t); }
  } else if (w && w.commits && w.commits.length) {
    box.append(el('div', 'tiny', `${w.commits.length} commit(s) on ${c.branch} in ${w.repo}${w.pushed ? ' · pushed' : ' · not pushed yet'}` + (w.uncommitted ? ` · ${w.uncommitted} uncommitted file(s)` : '')));
    const ul = el('ol', 'detail-list'); for (const l of w.commits) ul.append(el('li', '', l)); box.append(ul);
    if (w.file_count) box.append(el('div', 'tiny', `${w.file_count} file(s) changed`), el('pre', 'files', w.files.join('\n') + (w.file_count > w.files.length ? `\n… and ${w.file_count - w.files.length} more` : '')));
  } else {
    box.append(el('div', 'tiny', w ? `No commits on ${c.branch} yet.` : c.state === 'Done' ? (c.summary || 'Finished.') : 'Nothing done on this card yet.'));
  }
  if (c.output) box.append(el('div', 'tiny', "Claude's last message"), el('pre', 'out', c.output));

  box.append(el('div', 'detail-sep'), el('div', 'eyebrow', 'Permission / intervention'));
  const perm = el('div', 'permission-box');
  if (blocked(c)) {
    perm.append(chip(c.state === 'Failed' ? (c.waiting_for || 'Failed') : (c.waiting_for || 'Needs you'), c.state === 'Failed' ? 'red' : 'amber'));
    if (c.action) perm.append(el('div', 'hint', c.action));
    const why = c.summary || c.reason || ''; if (why) perm.append(el('pre', 'why', why));
    const can = c.workable !== false && !!c.session_id && !c.answer_pending;
    if (c.answer_pending) perm.append(el('div', 'tiny', 'Answer sent. This card runs next, one card at a time.'));
    else if (!c.session_id) perm.append(el('div', 'tiny', 'There is no Claude session to continue (it failed before starting). Use Retry to run it again.'));
    else if (c.workable === false) perm.append(el('div', 'tiny', 'This card is no longer open for you in Azure DevOps.'));
    const ta = el('textarea', 'field'); ta.placeholder = 'Type your answer or instruction. Claude resumes this same session with it.';
    ta.value = drafts.get(c.number) || ''; ta.disabled = !can; ta.rows = 4;
    ta.oninput = () => { drafts.set(c.number, ta.value); refreshMulti(); };
    const send = btn('Send & continue', 'small primary', 'Resumes the Claude session with your answer, then checks and pushes the branch as usual'); send.disabled = !can;
    send.onclick = async () => { if (await sendAnswer(c, send)) setTimeout(tick, 2500); };
    const retry = btn('Retry from scratch', 'small secondary', 'Put the card back in the queue as new work');
    retry.onclick = async () => { retry.disabled = true; await api.act(c.number, 'retry'); setTimeout(tick, 2500); };
    const row = el('div', 'arow'); row.append(send, retry);
    perm.append(ta, row);
  } else {
    const d = dev(c, s);
    perm.append(chip(c.state === 'Running' ? 'Working' : 'No intervention required', c.state === 'Running' ? 'blue' : 'green'));
    perm.append(el('div', '', c.state === 'Running' ? 'Claude is working on this card. You will be asked here if it needs you.' : (d[2] || d[0])));
    perm.lastChild.style.marginTop = '7px';
  }
  box.append(perm);
}

/* ===================== collage: compact work panel ===================== */
function renderCompact(s, force) {
  const sig = JSON.stringify([s.cards.slice(0, 40).map((c) => [c.number, c.title, c.state, c.ado_state]), selected, s.running, s.on, s.working, s.pollPending, s.configured, s.adoUrl, s.counts]);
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
  mk('NEXT POLL', 'c_next', 'countdown'); mk('LAST POLL', 'c_last');
  const it = el('div', 'metric'); it.style.cssText = 'padding:0;border:0;min-width:90px'; it.append(el('div', 'eyebrow', 'MY WORK ITEMS'), el('strong', '', $('itemCount').textContent)); m.append(it);
  box.append(m);
  const bar = el('div'); bar.style.cssText = 'display:flex;gap:7px;margin-top:10px';
  const poll = btn(s.pollPending ? 'Polling…' : '↻ Poll', 'small', '', async () => { poll.disabled = true; await api.pollNow(); tick(); }); poll.disabled = !s.running || s.pollPending;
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
    const o = btn('Open details ›', 'small ghost', 'Show this card in the Work Manager view', () => { prefs.service = 'work'; setPref('view', 'focus'); window.uiPrefs.set('service', 'work'); });
    line.append(o); box.append(line);
  }
  clocks();
}

/* ===================== clocks, header and refresh ===================== */
function clocks() {
  const s = cur; if (!s) return;
  for (const e of document.querySelectorAll('[data-run-at]')) e.textContent = hms(Date.now() - Number(e.dataset.runAt));
  const since = Date.now() - seenAt;               // time since the snapshot arrived
  let nextText, nextTitle;
  if (!s.running || !s.on || !s.nextPoll) { nextText = '--:--:--'; nextTitle = !s.running ? 'Work Manager is not running' : !s.on ? 'Paused: the Work Manager is off' : 'Starting'; }
  else { nextText = hms(s.nextPoll - (s.now + since)); nextTitle = 'Time until the next automatic poll'; }
  const lp = s.lastPoll;
  let lastText = '--:--:--', lastTitle = 'No poll yet', bad = false;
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
function render(s) {
  cur = s; seenAt = Date.now();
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
  $('pollNow').textContent = s.pollPending ? '↻ Polling…' : '↻ Poll latest';
  $('board').disabled = !s.adoUrl;
  renderStats(s);
  renderTable(s);
  renderDetail(s);
  renderCompact(s);
  refreshMulti();
}

async function tick() {
  try { render(await api.get()); } catch { /* window closing */ }
  loadMusic();
}
$('ncOpen').onclick = () => api.openSettings('workManager');
api.onRefresh(() => tick());
$('pollNow').onclick = async () => { $('pollNow').disabled = true; await api.pollNow(); tick(); };
$('board').onclick = () => { if (cur && cur.adoUrl) api.open(`${cur.adoUrl}/_boards`); };
$('sendAll').onclick = async () => {
  $('sendAll').disabled = true;
  for (const c of readyAnswers()) await sendAnswer(c, null);
  setTimeout(tick, 2500);
};

/* ===================== music ===================== */
const mus = { tracks: [], state: { playing: false, title: '', count: 0 }, volume: 0.7, youtubeSet: false, q: '', lang: '', results: [], msg: '', msgCls: '', busy: false, added: new Set() };
let musSig = '';
const fmtDur = (s) => (s > 0 ? ` ${Math.floor(s / 60)}:${pad(Math.floor(s % 60))}` : '');
const IDS = (c) => (c ? 'c_' : '');
function trackRow(t, handlers, now) {
  const row = el('div', 'track-row' + (now ? ' now' : ''));
  const main = el('div', 'track-main'); main.append(el('strong', '', t.title), el('span', '', t.sub || ''));
  row.append(el('div', 'track-art', '♫'), main, ...handlers);
  return row;
}
function drawMusic(force) {
  const sig = JSON.stringify([mus.tracks, mus.state, mus.results, mus.msg, mus.busy, [...mus.added], mus.youtubeSet, prefs.view]);
  if (!force && sig === musSig) return;
  musSig = sig;
  const nowT = mus.state.title;
  const label = `${mus.tracks.length} song${mus.tracks.length === 1 ? '' : 's'}`;
  $('mCount').textContent = label; $('cCount').textContent = label;
  const nowText = mus.state.title ? `${mus.state.playing ? '▶' : '⏸'} ${mus.state.title}` : 'Nothing playing';
  $('now').textContent = nowText; $('c_now').textContent = nowText;
  $('count').textContent = `${mus.tracks.length} song${mus.tracks.length === 1 ? '' : 's'} in your playlist`;
  for (const p of ['mPlay', 'c_mPlay']) $(p).textContent = mus.state.playing ? '⏸' : '▶';
  for (const b of ['mPrev', 'mPlay', 'mNext', 'c_mPrev', 'c_mPlay', 'c_mNext']) $(b).disabled = !mus.tracks.length;
  $('clearAll').disabled = !mus.tracks.length;
  if (document.activeElement !== $('vol')) $('vol').value = mus.volume;
  $('jamHint').hidden = mus.youtubeSet;
  for (const id of ['mmsg', 'c_mmsg']) { $(id).textContent = mus.msg; $(id).className = 'tiny' + (mus.msgCls === 'err' ? ' err' : ''); }
  for (const id of ['msearch', 'c_msearch']) $(id).disabled = mus.busy;

  for (const compact of [false, true]) {
    const p = IDS(compact);
    // results
    const rbox = $(p + 'mresults'); rbox.replaceChildren();
    const results = compact ? mus.results.slice(0, 4) : mus.results;
    if (!results.length && !compact) rbox.append(el('div', 'empty', 'Search for a song, artist or mix, or press Trending.'));
    for (const t of results) {
      const play = btn(compact ? '▶' : '▶ Play', 'small', 'Add and play now');
      const add = btn(added(t) ? '✓' : '＋', 'small secondary', 'Add to your playlist'); add.disabled = added(t);
      const done = (res) => { if (!res.ok) { mus.msg = res.error; mus.msgCls = 'err'; } else mus.added.add(t.rid); drawMusic(true); loadMusic(); };
      play.onclick = async () => done(await api.music.add(t.rid, true));
      add.onclick = async () => done(await api.music.add(t.rid, false));
      const sub = (t.artist || '') + fmtDur(t.duration);
      if (compact) { const r = el('div', 'mini-track'); r.append(el('span', '', `${t.title}${t.artist ? ' · ' + t.artist : ''}`), play); rbox.append(r); }
      else rbox.append(trackRow({ title: t.title, sub }, [play, add]));
    }
    // playlist
    const pbox = $(p + 'tracks'); pbox.replaceChildren();
    const tracks = compact ? mus.tracks.slice(0, 4) : mus.tracks;
    if (!tracks.length) pbox.append(el('div', 'empty', 'No songs yet. Search and press ＋ to add some.'));
    for (const t of tracks) {
      const isNow = nowT === t.title && mus.state.playing;
      const play = btn('▶', 'small', 'Play this song', () => api.music.play(t.id));
      const rm = btn('✕', 'small secondary', 'Remove from playlist (nothing is deleted)', () => api.music.remove(t.id));
      if (compact) { const r = el('div', 'mini-track' + (isNow ? ' now' : '')); r.append(el('span', '', `${t.title}${t.artist ? ' · ' + t.artist : ''}`), play); pbox.append(r); }
      else pbox.append(trackRow({ title: t.title, sub: t.artist || '' }, [play, rm], isNow));
    }
  }
}
const added = (t) => mus.added.has(t.rid);

async function loadMusic() {
  try {
    const m = await api.music.get();
    if (!m) return;
    mus.tracks = m.tracks; mus.state = m.state; mus.volume = m.volume; mus.youtubeSet = !!m.youtubeSet;
    drawMusic();
  } catch { /* window closing */ }
}

async function doSearch() {
  const q = mus.q.trim();
  if (q.length < 2 && !mus.lang) { mus.msg = 'Type at least 2 characters'; mus.msgCls = 'err'; drawMusic(true); return; }
  mus.msg = 'Searching…'; mus.msgCls = ''; mus.busy = true; drawMusic(true);
  const r = await api.music.search('youtube', q, mus.lang);
  mus.busy = false;
  if (!r.ok) { mus.results = []; mus.msg = r.error; mus.msgCls = 'err'; drawMusic(true); return; }
  mus.results = r.results; mus.added = new Set();
  mus.msg = r.results.length ? `${r.results.length} found${r.cached ? ' (saved search, no quota used)' : ''}` : 'Nothing found. Try another word.'; mus.msgCls = r.results.length ? '' : 'err';
  drawMusic(true);
}
for (const p of ['', 'c_']) {
  $(p + 'mq').oninput = (e) => { mus.q = e.target.value; const o = $((p ? '' : 'c_') + 'mq'); if (o.value !== mus.q) o.value = mus.q; };
  $(p + 'mq').onkeydown = (e) => { if (e.key === 'Enter') doSearch(); };
  $(p + 'mlang').onchange = (e) => { mus.lang = e.target.value; $((p ? '' : 'c_') + 'mlang').value = mus.lang; doSearch(); };
  $(p + 'msearch').onclick = () => doSearch();
  $(p + 'mPrev').onclick = () => api.music.cmd('prev');
  $(p + 'mPlay').onclick = () => api.music.cmd('toggle');
  $(p + 'mNext').onclick = () => api.music.cmd('next');
}
$('clearAll').onclick = () => { if (confirm('Remove every song from the playlist? Your files are not deleted.')) { api.music.clear(); setTimeout(loadMusic, 300); } };
$('vol').oninput = () => api.music.volume(Number($('vol').value));
$('jamOpen').onclick = () => api.openSettings('music');
api.music.languages().then((ls) => {
  for (const id of ['mlang', 'c_mlang']) for (const l of ls) { const o = document.createElement('option'); o.value = l.id; o.textContent = l.label; $(id).append(o); }
});

/* ===================== start ===================== */
buildHead();
applyLayout();
tick();
setInterval(tick, 3000);
setInterval(clocks, 1000);
