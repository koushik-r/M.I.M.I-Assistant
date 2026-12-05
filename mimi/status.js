const $ = (id) => document.getElementById(id);
const cd = (ms) => { if (ms <= 0) return 'now'; const m = Math.ceil(ms / 60000), h = Math.floor(m / 60); return h ? `${h}h ${String(m % 60).padStart(2, '0')}m` : `${m}m`; };
const ago = (ms) => { const m = Math.floor(ms / 60000); return m < 1 ? 'just now' : m < 60 ? `${m}m ago` : `${Math.floor(m / 60)}h ${m % 60}m ago`; };
let cur = null;
const expanded = new Set();   // card numbers whose detail panel is open
const drafts = new Map();     // card number -> answer typed but not sent yet (survives the 3-second refresh)
let lastSig = '';             // what the table was last drawn from; unchanged data is not redrawn, so spinners keep turning
// The steps a running card goes through. `id` matches the dispatcher's phase.
const PHASES = [
  { id: 'preparing', name: 'Preparing', hint: 'Fetching the repos and checking they are clean' },
  { id: 'claude', name: 'Claude working', hint: 'Reading the card, changing code and committing on the branch. This is the long step' },
  { id: 'checking', name: 'Checking', hint: 'Code verifies the branch, its base and the protected branches' },
  { id: 'pushing', name: 'Pushing', hint: 'Pushing only this card\'s branch' },
];
const phaseName = (id) => (PHASES.find((p) => p.id === id) || {}).name || '';
const PRESETS = [5, 15, 30, 60, 120, 180, 300, 480, 720, 1440];
const presetLabel = (m) => (m < 60 ? `${m} minutes` : m === 60 ? '1 hour' : `${m / 60} hours`);
$('pollSel').replaceChildren(...PRESETS.map((m) => { const o = document.createElement('option'); o.value = m; o.textContent = presetLabel(m); return o; }),
  Object.assign(document.createElement('option'), { value: '', textContent: 'Custom' }));

function el(tag, cls, text, title) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined && text !== null) e.textContent = text;
  if (title) e.title = title;
  return e;
}

async function copy(text, btn) {
  const ok = await window.dispatcher.copy(text);
  if (btn) { const was = btn.dataset.label || btn.textContent; btn.dataset.label = was; btn.textContent = ok ? 'Copied' : 'Could not copy'; setTimeout(() => { btn.textContent = was; }, 1500); }
}

const adoClass = (s) => ({ 'New': 'c-new', 'Dev Queue': 'c-queue', 'Dev Doing': 'c-doing', 'Dev Testing': 'c-test' }[s] || 'd-ado');

// Why a card is not being worked on: a PR/branch is linked in Azure DevOps, or a branch with its number exists.
function linkTag(c) {
  if (c.links) {
    const pr = /Pull Request/.test(c.links), br = /Branch/.test(c.links);
    return pr && br ? 'PR + branch linked' : pr ? 'PR linked' : 'Branch linked';
  }
  if (c.state === 'Skipped' && /^Already has/.test(c.reason || '')) return /Pull Request/.test(c.reason) ? 'PR linked' : 'Branch exists';
  return '';
}

// One development-status chip per card: what the dispatcher has done / will do with it.
function dev(c, s) {
  const tag = linkTag(c);
  if (c.ado_state && c.workable === false && c.state !== 'Done') {
    const gone = c.ado_state === 'Not on board' || !(s.fetchStates || []).includes(c.ado_state);
    return gone ? ['Closed / moved in ADO', 'd-ado', `No longer open for you in Azure DevOps (${c.ado_state}); it will not be worked on.`]
                : ['In progress in ADO', 'd-ado', 'Someone is working on it in Azure DevOps; the dispatcher never touches it.'];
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

function stat(parent, label, n, cls) { const b = el('div', 'box' + (cls ? ' ' + cls : '')); b.append(el('b', '', n), el('span', '', label)); parent.append(b); }

function renderStats(s) {
  const a = $('adoStats'); a.replaceChildren();
  const states = s.fetchStates && s.fetchStates.length ? s.fetchStates : Object.keys(s.adoCounts || {});
  for (const st of states) {
    const worked = (s.workStates || []).includes(st);
    const b = el('div', 'box' + (worked ? '' : ' dim'));
    b.append(el('b', '', (s.adoCounts || {})[st] || 0), el('span', '', st), el('i', '', worked ? 'worked on' : 'view only'));
    a.append(b);
  }
  const k = s.counts, d = $('devStats'); d.replaceChildren();
  stat(d, 'Queued', k.queued); stat(d, 'Running', k.running); stat(d, 'Done', k.done);
  stat(d, 'Needs you', k.failed + k.needsInput, k.failed + k.needsInput ? 'warnb' : '');
  stat(d, 'Left alone (PR / branch)', k.linked, 'dim');
}

function renderTable(s) {
  const q = $('q').value.trim().toLowerCase(), f = $('f').value;
  const sig = JSON.stringify([s.cards, s.mode, s.running, s.working, [...expanded], q, f, s.adoUrl, s.fetchStates]);
  if (sig === lastSig) return;     // nothing changed: keep the DOM (and its animations) as it is
  lastSig = sig;
  const rows = s.cards.filter((c) => {
    if (q && !(String(c.number).includes(q) || (c.title || '').toLowerCase().includes(q))) return false;
    if (f === 'ado') return c.workable !== false;
    if (f === 'needs') return ['NeedsInput', 'Failed'].includes(c.state);
    if (f === 'done') return c.state === 'Done';
    return true;
  });
  // Cards that need something from you come first; closed / left-alone / finished ones sink to the bottom.
  const rank = (c) => (c.state === 'Running' ? 0 : ['NeedsInput', 'Failed'].includes(c.state) && c.workable !== false ? 1
    : c.state === 'Queued' && c.workable !== false && !linkTag(c) ? 2 : c.state === 'Queued' || c.state === 'Skipped' ? 3 : 4);
  rows.sort((x, y) => rank(x) - rank(y));
  const manual = s.mode === 'manual';
  $('empty').hidden = rows.length > 0;
  $('rows').replaceChildren(...rows.flatMap((c) => {
    const tr = document.createElement('tr');
    const link = s.adoUrl ? `${s.adoUrl}/_workitems/edit/${c.number}` : '';
    const open = () => link && window.dispatcher.open(link);
    const n = el('td'); const nb = el('span', 'num', c.number, link ? 'Open in Azure DevOps' : ''); nb.onclick = open; n.append(nb);
    const t = el('td', 't', '', c.title); const ta = el('a', '', c.title || ''); ta.onclick = open; t.append(ta);
    const st = el('td'); if (c.ado_state) st.append(el('span', 'chip ' + adoClass(c.ado_state), c.ado_state)); else st.append(el('span', 'sub', '-', 'Not refreshed from Azure DevOps yet'));
    const dv = dev(c, s); const dt = el('td'); dt.append(el('span', 'chip ' + dv[1], dv[0], dv[2]));
    const tag = linkTag(c);
    if (tag) dt.append(el('span', 'tag', tag, c.links || c.reason));
    if (['NeedsInput', 'Failed'].includes(c.state)) dt.append(el('span', 'tag halt', 'Halted', c.reason || c.summary || ''));
    const sc = el('td');
    if (c.session_id) {
      const r = el('button', 'small ghost', 'Resume', `Copy: claude --resume ${c.session_id}`);
      r.onclick = () => copy(`claude --resume ${c.session_id}`, r);
      sc.append(r);
    }
    const ac = el('td');
    const workable = c.workable !== false && !tag;
    if (c.state === 'Running') {
      const b = el('button', 'small danger', 'Stop', 'Kill the running Claude session. The card is parked as "Stopped by you" so you can fix it by hand.');
      b.onclick = async () => { if (!confirm(`Stop card ${c.number}? Claude is killed; unfinished work stays in the repo.`)) return; b.disabled = true; await window.dispatcher.act(c.number, 'stop'); setTimeout(tick, 4000); };
      ac.append(b);
    }
    if (manual && c.state === 'Queued' && workable) {
      const b = el('button', 'small', c.approved ? 'Cancel' : 'Work on this');
      b.onclick = async () => { b.disabled = true; await window.dispatcher.approve(c.number, !c.approved); setTimeout(tick, 1500); };
      ac.append(b);
    }
    if (c.state === 'Queued' && workable) {            // choose NOT to work on this card
      const b = el('button', 'small ghost', "Don't work", 'Skip this card; you can restore it later');
      b.onclick = async () => { b.disabled = true; await window.dispatcher.act(c.number, 'skip'); setTimeout(tick, 2500); };
      ac.append(b);
    }
    if (c.state === 'Skipped' && c.reason === 'Skipped by user' && c.ado_state && c.workable !== false) {
      const b = el('button', 'small ghost', 'Restore', 'Put it back in the queue');
      b.onclick = async () => { b.disabled = true; await window.dispatcher.act(c.number, 'retry'); setTimeout(tick, 2500); };
      ac.append(b);
    }
    if (['NeedsInput', 'Failed'].includes(c.state) || (c.state === 'Skipped' && !tag && c.reason !== 'Skipped by user')) {
      for (const [kind, label] of (c.workable === false ? [['remove', 'Remove'], ['skip', 'Skip']] : [['remove', 'Remove'], ['skip', 'Skip']])) {
        const b = el('button', 'small ghost', label, kind === 'remove' ? 'Remove this card from the list (nothing changes in Azure DevOps)' : 'Give up on this card but keep it listed');
        b.onclick = async () => { if (kind === 'remove' && !confirm(`Remove card ${c.number} from the list?`)) return; b.disabled = true; await window.dispatcher.act(c.number, kind); setTimeout(tick, 2500); };
        ac.append(b);
      }
    }
    if (['NeedsInput', 'Failed'].includes(c.state)) {   // a card that waits on you can be opened to see why and answer it right here
      const b = el('button', 'small', expanded.has(c.number) ? 'Hide' : 'Details', 'What is done so far, what it needs, and a box to answer it');
      b.onclick = () => toggleOpen(c.number);
      ac.prepend(b);
      tr.classList.add('blocked');
      tr.onclick = (ev) => { if (!ev.target.closest('button, a, .num')) toggleOpen(c.number); };
    }
    tr.append(n, el('td', '', c.type), st, t, dt, el('td', '', c.branch || '', c.branch || ''), sc, ac);
    if (c.state === 'Running') return [tr, pipelineRow(c, s)];   // a running card always shows its progress
    return expanded.has(c.number) && ['NeedsInput', 'Failed'].includes(c.state) ? [tr, detailRow(c)] : [tr];
  }));
}

// Progress of a card that is being worked on: the pipeline steps, a spinner on the current one, and a live timer.
function pipelineRow(c, s) {
  const tr = el('tr', 'detail running'), td = el('td'); td.colSpan = 8;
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
  const t = el('span', 'elapsed', '0:00:00', 'Time since this run started');
  if (Number.isFinite(since)) t.dataset.runAt = String(since);
  head.append(el('b', '', `Card ${c.number} is being worked on`), t);
  td.append(head, pipe, el('div', 'sub', PHASES[idx].hint));
  if (s && !s.working) {
    td.append(el('div', 'warnline', 'No active run was found. The dispatcher may have stopped; on restart it marks this card Failed and you can Retry it.'));
  }
  tr.append(td);
  return tr;
}

function toggleOpen(number) {
  if (expanded.has(number)) expanded.delete(number); else expanded.add(number);
  if (cur) renderTable(cur);
}

// Cards with a typed, unsent answer that can actually be continued.
function readyAnswers() {
  if (!cur) return [];
  return cur.cards.filter((c) => ['NeedsInput', 'Failed'].includes(c.state) && c.workable !== false && c.session_id
    && !c.answer_pending && (drafts.get(c.number) || '').trim());
}

function refreshMulti() {
  const n = readyAnswers().length;
  $('multi').hidden = n < 2;
  $('sendAll').textContent = `Send ${n} answers`;
  $('sendAll').disabled = false;
}

async function sendAnswer(c, btn) {
  const text = (drafts.get(c.number) || '').trim();
  if (!text) return false;
  if (btn) btn.disabled = true;
  const ok = await window.dispatcher.answer(c.number, text);
  if (ok) { drafts.delete(c.number); expanded.delete(c.number); }
  else if (btn) { btn.textContent = 'Could not send'; btn.disabled = false; }
  return ok;
}

// The open panel under a card that waits on you: what is done, what it needs, and where to answer.
function detailRow(c) {
  const tr = el('tr', 'detail'), td = el('td'); td.colSpan = 8;
  const box = el('div', 'dbox');

  const done = el('div', 'dcol'); done.append(el('h3', '', 'Done so far'));
  const w = c.work;
  if (w && w.commits.length) {
    done.append(el('div', 'sub', `${w.commits.length} commit(s) on ${c.branch} in ${w.repo}${w.pushed ? ' · pushed' : ' · not pushed yet'}`
      + (w.uncommitted ? ` · ${w.uncommitted} uncommitted file(s)` : '')));
    const ul = el('ul'); for (const l of w.commits) ul.append(el('li', '', l)); done.append(ul);
    if (w.file_count) done.append(el('div', 'sub', `${w.file_count} file(s) changed`),
      el('pre', 'files', w.files.join('\n') + (w.file_count > w.files.length ? `\n… and ${w.file_count - w.files.length} more` : '')));
  } else {
    done.append(el('div', 'sub', w ? `No commits on ${c.branch} yet.` : 'No branch for this card was found in any repo yet.'));
  }
  if (c.output) done.append(el('div', 'sub', "Claude's last message"), el('pre', 'out', c.output));

  const need = el('div', 'dcol'); need.append(el('h3', '', 'What it needs'));
  need.append(el('span', 'chip ' + (c.state === 'Failed' ? 'd-failed' : 'd-needs'), c.waiting_for || c.state));
  if (c.action) need.append(el('div', 'hint', c.action));
  const why = c.summary || c.reason || ''; if (why) need.append(el('pre', 'why', why));

  const can = c.workable !== false && !!c.session_id && !c.answer_pending;
  const ans = el('div', 'dcol'); ans.append(el('h3', '', 'Your answer'));
  if (c.answer_pending) ans.append(el('div', 'sub', 'Answer sent. This card runs next, one card at a time.'));
  else if (!c.session_id) ans.append(el('div', 'sub', 'There is no Claude session to continue (it failed before starting). Use Retry to run it again.'));
  else if (c.workable === false) ans.append(el('div', 'sub', 'This card is no longer open for you in Azure DevOps.'));
  const ta = el('textarea'); ta.placeholder = 'Type your answer or instruction. Claude resumes this same session with it.';
  ta.value = drafts.get(c.number) || ''; ta.disabled = !can; ta.rows = 4;
  ta.oninput = () => { drafts.set(c.number, ta.value); refreshMulti(); };
  const send = el('button', '', 'Send & continue', 'Resumes the Claude session with your answer, then checks and pushes the branch as usual');
  send.disabled = !can;
  send.onclick = async () => { if (await sendAnswer(c, send)) setTimeout(tick, 2500); };
  const retry = el('button', 'ghost', 'Retry from scratch', 'Put the card back in the queue as new work');
  retry.onclick = async () => { retry.disabled = true; await window.dispatcher.act(c.number, 'retry'); setTimeout(tick, 2500); };
  const row = el('div', 'arow'); row.append(send, retry);
  ans.append(ta, row);

  box.append(done, need, ans); td.append(box); tr.append(td);
  return tr;
}

const hms = (ms) => { const t = Math.max(0, Math.floor(ms / 1000)); return `${Math.floor(t / 3600)}:${String(Math.floor(t / 60) % 60).padStart(2, '0')}:${String(t % 60).padStart(2, '0')}`; };
let seenAt = 0;
function clocks() {
  const s = cur; if (!s) return;
  for (const e of document.querySelectorAll('[data-run-at]')) e.textContent = hms(Date.now() - Number(e.dataset.runAt));
  const el1 = Date.now() - seenAt;               // time since the snapshot arrived
  const nx = $('next'), ls = $('last');
  if (!s.running || !s.on || !s.nextPoll) { nx.textContent = '--:--:--'; nx.title = !s.running ? 'Dispatcher is not running' : !s.on ? 'Paused: the dispatcher is off' : 'Starting'; }
  else { nx.textContent = hms(s.nextPoll - (s.now + el1)); nx.title = 'Time until the next automatic poll'; }
  const lp = s.lastPoll;
  if (!lp) { ls.textContent = '--:--:--'; ls.title = 'No poll yet'; ls.className = ''; }
  else { ls.textContent = hms(s.now + el1 - lp.at) + ' ago'; ls.className = lp.ok ? '' : 'err';
    ls.title = lp.ok ? 'Time since the last poll' : `Failed${lp.error ? ': ' + lp.error : ''}`; }
}
function render(s) {
  cur = s; seenAt = Date.now();
  const pill = $('pill');
  if (!s) { pill.textContent = 'not linked'; pill.className = 'pill bad'; return; }
  if (!s.running) { pill.textContent = 'not running'; pill.className = 'pill bad'; }
  else if (!s.on) { pill.textContent = 'dispatcher off'; pill.className = 'pill off'; }
  else { pill.textContent = s.working ? 'working' : 'on'; pill.className = 'pill on'; }

  clocks(); // next / last poll are drawn by the 1-second clock below
  if (s.pollMinutes && document.activeElement !== $('pollNum') && !$('pollSel').matches(':focus')) {
    $('pollNum').value = s.pollMinutes;
    $('pollSel').value = PRESETS.includes(s.pollMinutes) ? String(s.pollMinutes) : '';
  }
  $('pollNow').disabled = !s.running || s.pollPending;
  $('pollNow').textContent = s.pollPending ? 'Polling…' : 'Poll Azure DevOps now';
  $('board').disabled = !s.adoUrl;

  renderStats(s);
  // Do not rebuild the table under the cursor while you are typing an answer.
  if (!(document.activeElement && document.activeElement.tagName === 'TEXTAREA')) renderTable(s);
  refreshMulti();

  const manual = s.mode === 'manual';
  $('mAuto').className = manual ? '' : 'sel'; $('mManual').className = manual ? 'sel' : '';
  $('modeHelp').textContent = manual ? 'Manual: only cards you choose with "Work on this" are worked on.' : 'Auto: every queued card is worked on, Story first, then Bug, Defect, Issue.';
  $('swDisp').className = 'sw' + (s.on ? ' on' : ''); $('swDisp').disabled = !s.running;
  $('swComp').className = 'sw' + (s.companionOn ? ' on' : '');
  const info = $('info'); info.replaceChildren();
  for (const [k, v] of [['Azure DevOps project', s.adoUrl || '-'], ['Fetched states', (s.fetchStates || []).join(', ')],
    ['Worked on', (s.workStates || []).join(', ')], ['Poll interval', s.pollMinutes ? s.pollMinutes + ' minutes' : '-'],
    ['When a card needs you', s.onBlock === 'halt' ? 'stop the whole queue' : 'wait for you, others carry on']]) info.append(el('span', 'k', k), el('span', '', v));
}

async function tick() { try { render(await window.dispatcher.get()); } catch { /* window closing */ } }
function tab(name) {
  $('dash').hidden = name !== 'dash'; $('set').hidden = name !== 'set';
  $('tabDash').className = name === 'dash' ? 'sel' : ''; $('tabSet').className = name === 'set' ? 'sel' : '';
}
$('tabDash').onclick = () => tab('dash'); $('tabSet').onclick = () => tab('set');
$('mAuto').onclick = async () => { await window.dispatcher.setMode('auto'); tick(); };
$('mManual').onclick = async () => { await window.dispatcher.setMode('manual'); tick(); };
$('swDisp').onclick = async () => { if (cur) { await window.dispatcher.setOn(!cur.on); tick(); } };
$('swComp').onclick = async () => { if (cur) { await window.dispatcher.setCompanion(!cur.companionOn); setTimeout(tick, 300); } };
$('pollSel').onchange = () => { if ($('pollSel').value) $('pollNum').value = $('pollSel').value; };
$('pollSave').onclick = async () => {
  const ok = await window.dispatcher.setPollMinutes(Number($('pollNum').value));
  $('pollSave').textContent = ok ? 'Saved' : 'Enter 1-1440';
  setTimeout(() => { $('pollSave').textContent = 'Save'; tick(); }, 1500);
};
$('pollNow').onclick = async () => { $('pollNow').disabled = true; await window.dispatcher.pollNow(); tick(); };
$('board').onclick = () => { if (cur && cur.adoUrl) window.dispatcher.open(`${cur.adoUrl}/_boards`); };
$('q').oninput = () => cur && renderTable(cur);
$('f').onchange = () => cur && renderTable(cur);
$('sendAll').onclick = async () => {
  $('sendAll').disabled = true;
  for (const c of readyAnswers()) await sendAnswer(c, null);
  setTimeout(tick, 2500);
};
tick(); setInterval(tick, 3000); setInterval(clocks, 1000);
