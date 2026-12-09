import { createStage } from './stage.js';
import { createProceduralAdapter } from './adapters/procedural.js';
import { createMusic } from './music.js';

const api = window.companion;
const $ = (id) => document.getElementById(id);
const stageEl = $('pet'), bubble = $('bubble'), chat = $('chat'), panel = $('panel'), fx = $('fx');
const stage = createStage($('canvas'));
stage.setAvatar(createProceduralAdapter());
window.mimiSkeleton = (on) => stage.showSkeleton(on);          // devtools: mimiSkeleton() toggles the bone overlay
if (new URLSearchParams(location.search).has('skeleton')) stage.showSkeleton(true);

/* ---------- music player: her dance follows the beat ---------- */
const player = $('player');
let playerOpen = false, lastTitle = '', dancePhase = 0, danceBeat = 0;
const music = createMusic({ getPort: () => cfg.port || 47800, onChange: (st) => {
  api.music.state(st);
  $('pPlay').textContent = st.playing ? '⏸' : '▶';
  $('now').textContent = st.title ? `♪ ${st.title}` : st.count ? 'Pick a song' : 'No songs yet';
  if (st.index >= 0) $('pList').value = String(music.currentId ?? '');
  if (st.playing && st.title !== lastTitle && cfg.musicEnabled) { playerOpen = true; say(`♪ ${st.title}`, { typing: false, hold: 2500 }); }
  lastTitle = st.title;
} });
function fillList(list) {
  music.setTracks(list);
  const sel = $('pList');
  sel.textContent = '';
  for (const t of list) { const o = document.createElement('option'); o.value = t.id; o.textContent = t.title; sel.append(o); }
  if (music.title) sel.value = String(list.find((t) => t.title === music.title)?.id ?? '');
}
$('pFind').onclick = () => api.openSettings('music');
$('pGear').onclick = () => api.openSettings('music');
$('pPrev').onclick = () => music.prev();
$('pNext').onclick = () => music.next();
$('pPlay').onclick = () => music.toggle();
$('pClose').onclick = () => { playerOpen = false; player.hidden = true; };
$('pList').onchange = (e) => music.playId(Number(e.target.value));
$('pVol').value = music.volume;
$('pVol').oninput = (e) => { music.setVolume(Number(e.target.value)); api.music.volume(Number(e.target.value)); };

const BASE = { w: 270, h: 310 };
const cfg = { name: 'Mimi', size: 1, roam: 'floor', musicEnabled: true, cardsEnabled: true, updatesEnabled: true, chatEnabled: true };
let W = BASE.w, H = BASE.h;
const pet = { x: innerWidth * 0.7, y: innerHeight, vx: 0, vy: 0, yaw: 0 };   // x,y = feet in screen px
const mood = { emotion: 'neutral', until: 0, gesture: null, gStart: 0, gUntil: 0, energy: 1 };
const cursor = { x: -999, y: -999 };
let mode = 'idle', modeUntil = 3, target = null, now = 0, running = true, idleSeconds = 0;
let lastAttention = 0, lastInteractive = false, hoverSince = 0, drag = null, throws = [];
let toy = null, talking = false;
const history = [], alerts = [], unread = new Set();
let raf = 0;

function resize(size) {
  cfg.size = size;
  W = Math.round(BASE.w * size); H = Math.round(BASE.h * size);
  stageEl.style.width = W + 'px'; stageEl.style.height = H + 'px';
  stage.resize(W, H);
}
const pxPerUnit = () => H / 5.1;
const floor = () => innerHeight - 4;
const feel = (emotion, seconds = 4) => { mood.emotion = emotion; mood.until = now + seconds; };
const act = (gesture, seconds = 2) => { mood.gesture = gesture; mood.gStart = now; mood.gUntil = now + seconds; };
const setMode = (m, seconds = 4) => { mode = m; modeUntil = now + seconds; };
function attention() {
  lastAttention = now;
  if (mode === 'sleep') { setMode('idle', 3); feel('surprised', 1.2); mood.energy = Math.max(mood.energy, 0.6); }
}

/* ---------- speech bubble with typing ---------- */
let typer = null, hideBubble = null;
function say(text, { typing = true, hold } = {}) {
  clearInterval(typer); clearTimeout(hideBubble);
  bubble.hidden = false;
  const done = () => {
    talking = false;
    hideBubble = setTimeout(() => { bubble.hidden = true; }, hold ?? Math.min(2500 + text.length * 55, 15000));
  };
  if (!typing) { bubble.textContent = text; done(); return; }
  const chars = Array.from(text);
  let i = 0;
  bubble.textContent = '';
  talking = true;
  typer = setInterval(() => {
    i += 2;
    bubble.textContent = chars.slice(0, i).join('');
    bubble.scrollTop = bubble.scrollHeight;
    if (i >= chars.length) { clearInterval(typer); done(); }
  }, 45);
}

/* ---------- chat ---------- */
let attached = null;
function toggleChat(open = chat.hidden) {
  if (open && !cfg.chatEnabled) return;
  chat.hidden = !open;
  if (open) panel.hidden = true;           // only one of chat / card updates at a time
  if (open) { api.focus(); $('text').focus(); attention(); }
}
$('file').addEventListener('change', (e) => {
  const f = e.target.files[0];
  if (!f) return;
  if (f.size > 5e6) { say('That picture is too big (5 MB max).'); return; }
  const r = new FileReader();
  r.onload = () => { attached = r.result; $('clip').classList.add('on'); };
  r.readAsDataURL(f);
});
chat.addEventListener('submit', async (e) => {
  e.preventDefault();
  const message = $('text').value.trim();
  if (!message && !attached) return;
  const image = attached;
  $('text').value = ''; $('file').value = ''; attached = null; $('clip').classList.remove('on');
  attention();
  feel('curious', 60); setMode('idle', 60);
  say('…', { typing: false, hold: 60000 });
  const reply = await api.ask({ message, image, history: history.slice(-20) });
  history.push({ role: 'user', content: message }, { role: 'assistant', content: reply.response });
  const secs = Math.min(3 + reply.response.length / 18, 14);
  feel(reply.emotion, secs); setMode('idle', secs);
  if (reply.gesture) act(reply.gesture, 2.4);
  say(reply.response, { typing: reply.typing });
});
$('text').addEventListener('keydown', (e) => { if (e.key === 'Escape') toggleChat(false); });

/* ---------- alerts from the automation ---------- */
const KIND = {
  done: { label: 'is done', emotion: 'happy', gesture: 'jump' },
  completed: { label: 'is done', emotion: 'happy', gesture: 'jump' },
  needsinput: { label: 'needs your input', emotion: 'surprised', gesture: 'wave' },
  needsyourinput: { label: 'needs your input', emotion: 'surprised', gesture: 'wave' },
  question: { label: 'needs your input', emotion: 'curious', gesture: 'wave' },
  failed: { label: 'failed', emotion: 'cry' },
  skipped: { label: 'was skipped', emotion: 'sad', gesture: 'shake' },
  queued: { label: 'is waiting', emotion: 'neutral', gesture: 'nod' },
  running: { label: 'is running', emotion: 'curious', gesture: 'nod' },
};
const kindOf = (a) => KIND[String(a.status || '').toLowerCase().replace(/[^a-z]/g, '')] || { label: String(a.status || 'updated'), emotion: 'curious' };
const alertQueue = [];
let nextAlertAt = 0;
function receive(a) {
  if (a.type === 'Work Management' ? !cfg.updatesEnabled : !cfg.cardsEnabled) return;
  if (!alerts.some((x) => x.id === a.id)) { alerts.unshift(a); alerts.length = Math.min(alerts.length, 50); }
  if (!alertQueue.some((x) => x.id === a.id)) alertQueue.push(a);
  unread.add(a.id); badge();
  renderPanel();
}
function announce(a) {
  const k = kindOf(a);
  if (mode === 'sleep' || mode === 'sit') mode = 'idle';
  lastAttention = now;
  setMode('idle', 6); feel(k.emotion, 6);
  if (k.gesture) act(k.gesture, 2.4);
  say(`Card ${a.card ?? '?'} ${k.label}.`, { hold: 4000 });
  if (!panel.hidden) markRead();
}
function badge() { $('badge').hidden = unread.size === 0; $('badge').textContent = unread.size; }
function markRead() { unread.clear(); badge(); api.markRead(); }
function renderPanel() {
  const list = $('cards');
  list.textContent = '';
  if (!alerts.length) { list.textContent = 'No card updates yet.'; return; }
  for (const a of alerts) {
    const div = document.createElement('div');
    div.className = 'card';
    const row = (cls, text) => { const el = document.createElement('div'); el.className = cls; el.textContent = text; div.append(el); };
    row('head', `${a.type || 'Card'} ${a.card ?? ''} · ${kindOf(a).label}`);
    if (a.environment) row('meta', `Environment: ${a.environment}`);
    if (a.branch) row('meta', `Branch: ${a.branch}`);
    if (a.summary) row('sum', a.summary);
    list.append(div);
  }
}
function togglePanel(open = panel.hidden) {
  if (open && !cfg.cardsEnabled) return;
  panel.hidden = !open;
  if (open) { chat.hidden = true; renderPanel(); markRead(); }
}
$('closePanel').onclick = () => togglePanel(false);

/* ---------- toys ---------- */
function spawn(kind) {
  if (toy) toy.el.remove();
  const el = document.createElement('div');
  el.className = 'toy ' + kind;
  fx.append(el);
  toy = { el, kind, x: pet.x < innerWidth / 2 ? pet.x + 260 : pet.x - 260, y: floor() - 220, vx: 0, vy: 0, held: false, kicks: 0 };
  toy.x = Math.max(40, Math.min(innerWidth - 40, toy.x));
  el.addEventListener('pointerdown', (e) => {
    toy.held = true; el.setPointerCapture(e.pointerId); attention();
    toy.last = { x: e.clientX, y: e.clientY, t: performance.now() };
  });
  el.addEventListener('pointermove', (e) => {
    if (!toy?.held) return;
    const t = performance.now(), dt = Math.max((t - toy.last.t) / 1000, 0.008);
    toy.vx = (e.clientX - toy.last.x) / dt; toy.vy = (e.clientY - toy.last.y) / dt;
    toy.x = e.clientX; toy.y = e.clientY; toy.last = { x: e.clientX, y: e.clientY, t };
  });
  const release = () => { if (toy) toy.held = false; };
  el.addEventListener('pointerup', release);
  el.addEventListener('pointercancel', release);
  attention(); feel('surprised', 1);
}
function stepToy(dt) {
  if (!toy) return;
  if (!toy.held) {
    toy.vy += 1600 * dt; toy.x += toy.vx * dt; toy.y += toy.vy * dt;
    const bottom = floor() - 18;
    if (toy.y > bottom) { toy.y = bottom; toy.vy *= toy.kind === 'ball' ? -0.65 : -0.25; toy.vx *= 0.97; }
    if (toy.x < 18 || toy.x > innerWidth - 18) { toy.x = Math.max(18, Math.min(innerWidth - 18, toy.x)); toy.vx *= -0.8; }
    toy.vx *= 1 - dt * 0.7;
  }
  toy.el.style.transform = `translate(${toy.x - 18}px, ${toy.y - 18}px) rotate(${toy.x * 2}deg)`;
}

/* ---------- little effects ---------- */
let fxAt = 0;
const pick = (list) => list[Math.floor(Math.random() * list.length)];
function particle(char, cls, color) {
  const el = document.createElement('div');
  el.className = 'particle ' + cls;
  el.textContent = char;
  if (color) el.style.color = color;
  const low = mode === 'sleep' ? 0.62 : 0.74;
  el.style.left = pet.x + (Math.random() * 0.3 + 0.12) * W * (cls === 'z' ? 1 : Math.random() < 0.5 ? -1.4 : 1) + 'px';
  el.style.top = pet.y - H * low + 'px';
  el.addEventListener('animationend', () => el.remove());
  fx.append(el);
}

/* ---------- pointer: drag, drop, pet, click ---------- */
function overPet(x, y) {
  const u = pxPerUnit();
  const dx = (x - pet.x) / (1.35 * u), dy = (y - (pet.y - 2.1 * u)) / (2.1 * u);
  return dx * dx + dy * dy < 1;
}
const hit = $('hit');
hit.addEventListener('pointerdown', (e) => {
  if (e.button !== 0) return;
  hit.setPointerCapture(e.pointerId);
  attention();
  drag = { ox: pet.x - e.clientX, oy: pet.y - e.clientY, sx: e.clientX, sy: e.clientY, moved: false, lx: e.clientX, ly: e.clientY, lt: performance.now() };
});
hit.addEventListener('pointermove', (e) => {
  if (!drag) return;
  if (Math.hypot(e.clientX - drag.sx, e.clientY - drag.sy) > 6) drag.moved = true;
  if (!drag.moved) return;
  const t = performance.now(), dt = Math.max((t - drag.lt) / 1000, 0.008);
  pet.vx = (e.clientX - drag.lx) / dt; pet.vy = (e.clientY - drag.ly) / dt;
  drag.lx = e.clientX; drag.ly = e.clientY; drag.lt = t;
  pet.x = e.clientX + drag.ox; pet.y = e.clientY + drag.oy;
  mode = 'held'; feel('surprised', 0.5);
});
let lastTap = 0, chatBeforeTap = false;
function release() {
  if (!drag) return;
  if (!drag.moved) {
    if (performance.now() - lastTap > 450) chatBeforeTap = !chat.hidden;   // state before a possible double-click
    lastTap = performance.now();
    togglePanel(unread.size > 0 ? true : panel.hidden);
    feel('happy', 2.5); setMode('idle', 3);
  } else {
    if (performance.now() - drag.lt > 120) pet.vx = pet.vy = 0;
    pet.vx = Math.max(-1400, Math.min(1400, pet.vx));
    pet.vy = Math.max(-1400, Math.min(1400, pet.vy));
    mode = 'fall';
    throws = throws.filter((x) => now - x < 20).concat(now);
  }
  drag = null;
}
hit.addEventListener('pointerup', release);
hit.addEventListener('pointercancel', release);
hit.addEventListener('dblclick', () => { togglePanel(false); toggleChat(!chatBeforeTap); });
addEventListener('contextmenu', (e) => { e.preventDefault(); if (overPet(e.clientX, e.clientY)) api.menu(); });

/* ---------- behaviour ---------- */
function choose() {
  if (cfg.roam === 'follow') { setMode('idle', 0.5); return; }
  const r = Math.random();
  if (mood.energy < 0.25) { setMode('sleep', 45); return; }
  if (cfg.roam !== 'stay' && r < 0.55) {
    const margin = W * 0.5;
    target = {
      x: margin + Math.random() * (innerWidth - 2 * margin),
      y: cfg.roam === 'anywhere' ? H + Math.random() * Math.max(floor() - H, 0) : floor(),
    };
    setMode('walk', 20);
  } else if (r < 0.68) setMode('sit', 6 + Math.random() * 6);
  else if (r < 0.74) { setMode('idle', 3); act('wave', 1.8); feel('happy', 2); }
  else if (r < 0.8) { setMode('idle', 3); feel('curious', 3); }
  else setMode('idle', 3 + Math.random() * 4);
}

function walkTo(tx, ty, speed, dt) {
  const dx = tx - pet.x, dy = ty - pet.y, d = Math.hypot(dx, dy);
  if (d < 6) return true;
  const step = Math.min(d, speed * cfg.size * dt);
  pet.x += (dx / d) * step; pet.y += (dy / d) * step;
  pet.yaw = Math.abs(dx) > 8 ? Math.sign(dx) * 0.95 : 0;
  return false;
}

function think(dt) {
  mood.energy = Math.max(0, Math.min(1, mood.energy + dt * (mode === 'sleep' ? 1 / 60 : -1 / 900)));
  if (mode === 'held') return;
  if (mode === 'fall') {
    pet.vy += 2200 * dt; pet.x += pet.vx * dt; pet.y += pet.vy * dt;
    if (pet.x < 40 || pet.x > innerWidth - 40) { pet.x = Math.max(40, Math.min(innerWidth - 40, pet.x)); pet.vx *= -0.6; }
    pet.y = Math.max(pet.y, H * 0.6);
    const floats = (cfg.roam === 'anywhere' || cfg.roam === 'stay') && Math.hypot(pet.vx, pet.vy) < 300;
    if (floats || pet.y >= floor()) {
      const hard = pet.vy > 1100;
      if (pet.y > floor()) pet.y = floor();
      pet.vx = pet.vy = 0;
      setMode('idle', 5);
      if (throws.length >= 3) { feel('angry', 6); say('Stop throwing me!', { hold: 2500 }); throws = []; }
      else if (hard) { feel('cry', 6); say('Owww…', { hold: 2500 }); }
      else feel('neutral', 0);
    }
    return;
  }

  if (music.playing) {
    if (mode !== 'idle') setMode('idle', 1);
    mood.energy = Math.max(mood.energy, 0.6); lastAttention = now;
    if (now >= mood.until) feel('happy', 1);
    return;
  }

  if (idleSeconds > 180 && mode !== 'sleep' && !alertQueue.length) setMode('sleep', 1e9);
  if (mode === 'sleep') {
    if (modeUntil > now + 1e6 && idleSeconds < 5) { setMode('idle', 4); feel('happy', 3); act('wave', 2); lastAttention = now; }
    else if (now > modeUntil) setMode('idle', 3);
    return;
  }

  if (now - lastAttention > 720 && idleSeconds < 60) {
    setMode('idle', 12); feel('cry', 12); lastAttention = now - 420;
    say("You've been ignoring me…", { hold: 5000 });
  }

  if (toy && !toy.held) {
    const dx = toy.x - pet.x;
    pet.y += (floor() - pet.y) * Math.min(1, dt * 6);
    if (Math.abs(dx) > 55 * cfg.size) { mode = 'walk'; target = null; walkTo(toy.x, pet.y, 230, dt); return; }
    if (toy.kind === 'cookie') {
      toy.el.remove(); toy = null; mood.energy = 1; lastAttention = now;
      setMode('idle', 4); feel('happy', 4); act('eat', 2.2); say('Nom nom. Yummy!', { hold: 2000 });
    } else if (toy.y > floor() - 80) {
      toy.vx = (dx >= 0 ? 1 : -1) * 520; toy.vy = -520; lastAttention = now;
      feel('happy', 3); act('jump', 0.6);
      if (++toy.kicks >= 6) { toy.el.remove(); toy = null; setMode('idle', 4); say('That was fun!', { hold: 2000 }); }
    }
    return;
  }

  if (now < mood.until && mood.emotion !== 'neutral') { if (mode === 'walk') mode = 'idle'; return; }
  if (!chat.hidden || !panel.hidden) { if (mode === 'walk' || mode === 'sit') setMode('idle', 2); return; }

  if (cfg.roam === 'follow') {
    const tx = cursor.x - 90 * cfg.size * Math.sign(cursor.x - pet.x);
    if (cursor.x > -900 && Math.abs(cursor.x - pet.x) > 130 * cfg.size) { mode = 'walk'; walkTo(tx, floor(), 190, dt); }
    else mode = 'idle';
    return;
  }

  if (mode === 'walk') {
    if (!target || walkTo(target.x, target.y, 80, dt) || now > modeUntil) setMode('idle', 2 + Math.random() * 3);
  } else if (now > modeUntil) choose();
  else if (cfg.roam === 'floor' && pet.y < floor() - 2) { mode = 'fall'; pet.vx = 0; }
}

/* ---------- frame loop ---------- */
let prev = performance.now(), lastDraw = 0;
function frame(ts) {
  if (!running) return;
  if (mode === 'sleep' && !drag && ts - lastDraw < 66) { raf = requestAnimationFrame(frame); return; }
  lastDraw = ts;
  const dt = Math.min((ts - prev) / 1000, 0.05);
  prev = ts; now += dt;

  if (alertQueue.length && now >= nextAlertAt && mode !== 'held' && mode !== 'fall') {
    announce(alertQueue.shift()); nextAlertAt = now + 6;
  }

  const hovering = !drag && overPet(cursor.x, cursor.y);
  if (hovering && mode !== 'walk') {
    hoverSince = hoverSince || now;
    if (now - hoverSince > 1.5) { attention(); feel('love', 1.5); }
  } else hoverSince = 0;

  const m = music.sample(dt);
  dancePhase += dt * (4.5 + m.energy * 3.5); danceBeat = m.beat;
  think(dt);
  stepToy(dt);

  const emotion0 = now < mood.until ? mood.emotion : 'neutral';
  const pose = mode === 'idle' ? 'stand' : mode;
  const emotion = mode === 'sleep' ? 'asleep' : emotion0 === 'neutral' && mood.energy < 0.3 ? 'sleepy' : emotion0;
  const dancing = music.playing && mode === 'idle';
  const gesture = now < mood.gUntil ? mood.gesture : dancing ? 'dance' : null;
  const u = pxPerUnit();
  const lookable = cursor.x > -900 && mode !== 'sleep';
  const gaze = lookable
    ? { x: Math.max(-1, Math.min(1, (cursor.x - pet.x) / 500)), y: Math.max(-1, Math.min(1, (pet.y - 2.2 * u - cursor.y) / 400)) }
    : { x: 0, y: 0 };
  stage.update({
    t: now, dt, pose, emotion, gesture, gestureT: now - mood.gStart, talking, dancePhase, beat: danceBeat, energy: m.energy,
    yaw: mode === 'walk' ? pet.yaw : 0, gaze: mode === 'walk' ? { x: 0, y: 0 } : gaze,
    swing: mode === 'held' ? Math.max(-0.5, Math.min(0.5, -pet.vx / 1500)) : 0,
  });
  if (mode === 'held') pet.vx *= 1 - Math.min(1, dt * 8);
  stage.render();

  if (now > fxAt) {
    if (mode === 'sleep') { particle('Z', 'z'); fxAt = now + 1.1; }
    else if (dancing) { particle(Math.random() < 0.5 ? '♪' : '♫', 'spark'); fxAt = now + 0.5 - m.energy * 0.25; }
    else if (emotion === 'love') { particle('♥', 'heart'); fxAt = now + 0.4; }
    else if (emotion === 'happy') { particle(pick(['✦', '✧', '★', '❀']), 'spark', pick(['#f2b36b', '#f6a5b0', '#ffd98a', '#b9c6ec'])); fxAt = now + 0.45; }   // pastel stars, sparkles and petals
    else if (emotion === 'angry') { particle('💢', 'anger'); fxAt = now + 0.9; }
  }

  const feetInCanvas = H * 0.958;
  stageEl.style.transform = `translate(${pet.x - W / 2}px, ${pet.y - feetInCanvas}px)`;
  const bnd = stage.avatar.bounds;
  Object.assign(hit.style, { width: bnd.hitW * u + 'px', height: bnd.hitH * u + 'px', transform: `translate(${pet.x - bnd.hitW / 2 * u}px, ${pet.y - bnd.hitH * u}px)` });
  const place = (el, y) => {
    if (el.hidden) return;
    const x = Math.max(8, Math.min(innerWidth - el.offsetWidth - 8, pet.x - el.offsetWidth / 2));
    el.style.transform = `translate(${x}px, ${Math.max(8, Math.min(innerHeight - el.offsetHeight - 8, y))}px)`;
  };
  place(bubble, pet.y - 4.35 * u - bubble.offsetHeight);
  place(chat, pet.y - 0.55 * u);
  if (!panel.hidden) {
    const side = pet.x > innerWidth / 2 ? pet.x - 1.5 * u - panel.offsetWidth : pet.x + 1.5 * u;
    panel.style.transform = `translate(${side}px, ${Math.max(8, Math.min(innerHeight - panel.offsetHeight - 8, pet.y - panel.offsetHeight))}px)`;
  }
  player.hidden = !playerOpen;
  if (playerOpen) {
    const side = pet.x > innerWidth / 2 ? pet.x - 1.5 * u - player.offsetWidth : pet.x + 1.5 * u;
    player.style.transform = `translate(${Math.max(8, Math.min(innerWidth - player.offsetWidth - 8, side))}px, ${Math.max(8, Math.min(innerHeight - player.offsetHeight - 8, pet.y - player.offsetHeight - 20))}px)`;
  }
  $('badge').style.transform = `translate(${pet.x + 0.8 * u}px, ${pet.y - 3.7 * u}px)`;

  const el = cursor.x > -900 ? document.elementFromPoint(cursor.x, cursor.y) : null;
  const interactive = Boolean(drag || toy?.held || (el && el.closest('#hit, #chat, #panel, #player, .toy, #bubble')));
  if (interactive !== lastInteractive) { lastInteractive = interactive; api.interactive(interactive); }

  raf = requestAnimationFrame(frame);
}

/* ---------- messages from the main process ---------- */
api.on('config', (c) => {
  Object.assign(cfg, c);
  if (c.theme && window.applyTheme) window.applyTheme(c.theme);
  if (typeof c.volume === 'number') { music.setVolume(c.volume); $('pVol').value = c.volume; }
  resize(cfg.size || 1);
  $('text').placeholder = `Talk to ${cfg.name}…`;
});
api.on('cursor', (c) => {            // the shell reports physical pixels; the page lays out in CSS pixels
  const k = window.devicePixelRatio || 1;
  cursor.x = c.x / k; cursor.y = c.y / k; idleSeconds = c.idle;
});
api.on('alert', receive);

/* ---------- worn companion: the built-in Mimi, or an imported VRM model (loaded only when one is chosen) ---------- */
let wearSeq = 0;
api.on('companion', async (c) => {
  const seq = ++wearSeq;
  const useMimi = () => { if (stage.avatar?.kind !== 'procedural') stage.setAvatar(createProceduralAdapter()); };
  if (!c || !c.id || !api.companion) { useMimi(); return; }
  try {
    const [{ createVrmAdapter }, bytes] = await Promise.all([import('./adapters/vrm.js'), api.companion.read(c.id)]);
    const next = await createVrmAdapter(bytes, { scale: c.scale, offsetY: c.offsetY });
    if (seq !== wearSeq) { next.dispose(); return; }   // a newer choice arrived while this one loaded
    stage.setAvatar(next);
  } catch (err) {
    if (seq !== wearSeq) return;
    useMimi();
    say(`I couldn't wear that companion: ${err.message}`, { hold: 4000 });
  }
});
api.on('music-list', (list) => { if (!cfg.musicEnabled) return; fillList(list); playerOpen = true; });
api.on('music', ({ action, id }) => {
  if (!cfg.musicEnabled) return;
  if (action === 'play') music.play();
  else if (action === 'pause') music.pause();
  else if (action === 'toggle') music.toggle();
  else if (action === 'next') music.next();
  else if (action === 'prev') music.prev();
  else if (action === 'play-id') music.playId(id);
});
api.on('command', (cmd) => {
  attention();
  if (cmd === 'chat') toggleChat(true);
  else if (cmd === 'tasks') togglePanel(true);
  else if (cmd === 'ball' || cmd === 'cookie') spawn(cmd);
  else if (cmd === 'sleep') { toy?.el.remove(); toy = null; setMode('sleep', 90); }
  else if (cmd === 'dance') { setMode('idle', 4); feel('happy', 4); act('dance', 3.5); }
  else if (cmd === 'player') { if (!cfg.musicEnabled) return; playerOpen = !playerOpen; if (playerOpen) api.music.list().then(fillList); }
  else if (cmd === 'reset') { pet.x = innerWidth * 0.7; pet.y = floor(); setMode('idle', 3); }
});
api.on('power', (on) => {
  if (on === running) return;
  running = on;
  lastInteractive = false;
  cancelAnimationFrame(raf);
  if (on) { prev = performance.now(); lastAttention = now; raf = requestAnimationFrame(frame); }
});

resize(1);
pet.y = floor();
raf = requestAnimationFrame(frame);
api.music.list().then(fillList);
api.ready().then(() => say(`Hi, I'm ${cfg.name}! Click me for card updates, double-click to chat.`, { hold: 4000 }));
