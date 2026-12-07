// Reads and toggles the card Work Manager through the files it keeps next to the events file.
// The toggle is the Work Manager's own offline switch (offline.flag present = OFF), so
// `mimi-work-manager switch on|off` and this menu always agree. Turning it off never interrupts a card.
const fs = require('fs');
const path = require('path');

function alive(pid) {
  if (!Number.isInteger(pid) || pid <= 0) return false;
  try { process.kill(pid, 0); return true; } catch (e) { return e.code === 'EPERM'; }
}

function readPid(file) {
  try { return parseInt(fs.readFileSync(file, 'utf8').trim(), 10); } catch { return NaN; }
}

function readJson(file) { try { return JSON.parse(fs.readFileSync(file, 'utf8')); } catch { return null; } }

function createWorkManager(eventsFile) {
  if (!eventsFile) return null;
  const dir = path.dirname(eventsFile);
  const flag = path.join(dir, 'offline.flag');

  function state() {
    const running = alive(readPid(path.join(dir, 'loop.pid')));
    let nextPoll = null;
    try { nextPoll = JSON.parse(fs.readFileSync(path.join(dir, 'loop_state.json'), 'utf8')).next_poll * 1000; } catch { /* none yet */ }
    return {
      running,
      on: !fs.existsSync(flag),
      working: alive(readPid(path.join(dir, 'claude.lock'))),
      nextPoll: Number.isFinite(nextPoll) ? nextPoll : null,
    };
  }

  function setOn(on) {
    if (on) fs.rmSync(flag, { force: true });
    else fs.writeFileSync(flag, 'off\n');
  }

  // auto = every queued card is worked on; manual = only cards approved here (or with `queue approve`).
  function getMode() {
    try {
      const v = fs.readFileSync(path.join(dir, 'mode.txt'), 'utf8').trim();
      if (v === 'auto' || v === 'manual') return v;
    } catch { /* no override file */ }
    const snap = readJson(path.join(dir, 'queue_state.json'));
    return snap && snap.mode === 'manual' ? 'manual' : 'auto';
  }

  function setMode(mode) {
    if (mode !== 'auto' && mode !== 'manual') return;
    fs.writeFileSync(path.join(dir, 'mode.txt'), mode + '\n');
  }

  // The loop picks these files up on its next tick, applies them and deletes them.
  function approve(number, on = true) {
    const n = Number(number);
    if (!Number.isInteger(n) || n <= 0) return;
    const d = path.join(dir, 'approve');
    fs.mkdirSync(d, { recursive: true });
    fs.writeFileSync(path.join(d, on ? String(n) : `${n}.off`), '');
  }

  // Retry / skip a card that is waiting on you. The loop applies the request on its next tick.
  function act(number, kind) {
    const n = Number(number);
    if (!Number.isInteger(n) || n <= 0 || (kind !== 'retry' && kind !== 'skip' && kind !== 'stop' && kind !== 'remove')) return;
    const d = path.join(dir, 'actions');
    fs.mkdirSync(d, { recursive: true });
    fs.writeFileSync(path.join(d, `${n}.${kind}`), '');
  }

  // Your typed answer for a card that is waiting on you. It is staged first and moved into place in one step, so the loop
  // never reads half a file. The loop resumes the card's Claude session with it on its next tick.
  function answer(number, text) {
    const n = Number(number);
    if (!Number.isInteger(n) || n <= 0 || typeof text !== 'string' || !text.trim() || text.length > 4000) return false;
    const stage = path.join(dir, 'answers_tmp');
    const d = path.join(dir, 'actions');
    fs.mkdirSync(stage, { recursive: true });
    fs.mkdirSync(d, { recursive: true });
    const tmp = path.join(stage, `${n}.answer`);
    fs.writeFileSync(tmp, text, 'utf8');
    fs.renameSync(tmp, path.join(d, `${n}.answer`));
    return true;
  }

  // Ask the loop to poll Azure DevOps right now (works even while the Work Manager switch is off).
  function pollNow() { fs.writeFileSync(path.join(dir, 'poll_now'), ''); }

  // Poll interval in minutes, picked up by the loop on its next tick (1 minute to 24 hours).
  function setPollMinutes(m) {
    const n = Number(m);
    if (!Number.isInteger(n) || n < 1 || n > 1440) return false;
    fs.writeFileSync(path.join(dir, 'poll_minutes.txt'), n + '\n');
    return true;
  }

  return { state, setOn, getMode, setMode, approve, act, answer, pollNow, setPollMinutes, dir };
}

function countdown(ms) {
  if (ms <= 0) return 'now';
  const m = Math.ceil(ms / 60000);
  const h = Math.floor(m / 60);
  return h ? `${h}h ${String(m % 60).padStart(2, '0')}m` : `${m}m`;
}

// The menu entry (or null when the app is not wired to a Work Manager).
function menuItem(d, toggle, now = Date.now()) {
  if (!d) return null;
  const s = d.state();
  if (!s.running) return { label: 'Work Manager: not running (open Mimi.exe)', enabled: false };
  let label = 'Work Manager';
  if (!s.on) label += ' (off)';
  else if (s.working) label += ' (working on a card)';
  else if (s.nextPoll) label += s.nextPoll <= now ? ' (polling now)' : ` (next poll in ${countdown(s.nextPoll - now)})`;
  else label += ' (starting)';
  return { label, type: 'checkbox', checked: s.on, click: () => toggle(!s.on) };
}

module.exports = { createWorkManager, menuItem, countdown };

// Everything the status dialog shows, from the files the Work Manager keeps.
function details(d) {
  if (!d) return null;
  const s = d.state();
  const loop = readJson(path.join(d.dir, 'loop_state.json')) || {};
  const q = readJson(path.join(d.dir, 'queue_state.json')) || { cards: [], halted_at: null };
  const cards = q.cards || [];
  // A card with a PR/branch already linked is left alone: it is counted on its own, not as Queued/Skipped.
  const handled = (c) => (c.state === 'Queued' && !!c.links) || (c.state === 'Skipped' && /^Already has/.test(c.reason || ''));
  const count = (st) => cards.filter((c) => c.state === st && !handled(c)).length;
  const adoCounts = {};
  for (const st of (q.fetch_states || [])) adoCounts[st] = 0;
  for (const c of cards) if (c.ado_state) adoCounts[c.ado_state] = (adoCounts[c.ado_state] || 0) + 1;
  return {
    ...s,
    now: Date.now(),
    lastPoll: loop.last_poll ? { ...loop.last_poll, at: loop.last_poll.at * 1000 } : null,
    haltedAt: q.halted_at,
    mode: d.getMode(),
    current: cards.find((c) => c.state === 'Running') || null,
    counts: { queued: count('Queued'), running: count('Running'), done: count('Done'), failed: count('Failed'),
              needsInput: count('NeedsInput'), skipped: count('Skipped'), linked: cards.filter(handled).length,
              total: cards.length },
    adoUrl: q.ado_url || '',
    pollMinutes: q.poll_interval_minutes || null,
    workStates: q.work_states || [],
    fetchStates: q.fetch_states || [],
    onBlock: q.on_block || '',
    pollPending: fs.existsSync(path.join(d.dir, 'poll_now')),
    adoCounts: adoCounts,
    services: q.services || [],
    servicesNote: q.services_note || '',
    cards: cards.slice().sort((a, b) => String(b.updated_at).localeCompare(String(a.updated_at))).slice(0, 300),
  };
}

module.exports.details = details;
