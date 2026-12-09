export function createMusic({ onChange, getPort = () => 47800 }) {
  const audio = new Audio();
  audio.crossOrigin = 'anonymous';
  audio.preload = 'auto';
  audio.volume = 0.7;   // the saved volume arrives from main with the config

  let tracks = [], index = -1, failures = 0, vol = 0.7;
  let frame = null, ytPlaying = false;
  const blocked = new Map(), retried = new Set();   // track id -> YouTube error code (this session); ids already retried once
  let lastError = null;
  const isYt = () => !!current()?.videoId;
  const box = () => document.getElementById('ytbox');
  function unmount() { if (frame) { frame.remove(); frame = null; } ytPlaying = false; const b = box(); if (b) b.hidden = true; }
  function mount() {
    unmount();
    frame = document.createElement('iframe');
    frame.allow = 'autoplay; encrypted-media';
    frame.src = `http://127.0.0.1:${getPort()}/yt?v=${encodeURIComponent(current().videoId)}`;
    const b = box(); b.hidden = false; b.append(frame);
  }
  const cmd = (c, v) => { if (frame && frame.contentWindow) frame.contentWindow.postMessage({ yt: 'cmd', c, v }, '*'); };
  window.addEventListener('message', (e) => {
    if (!frame || e.source !== frame.contentWindow || !e.data || typeof e.data !== 'object') return;
    if (e.data.yt === 'ready') cmd('volume', vol);
    else if (e.data.yt === 'state') {
      const s = e.data.s;
      if (s === 1) { ytPlaying = true; failures = 0; if (current()) blocked.delete(current().id); changed(); }
      else if (s === 2) { ytPlaying = false; changed(); }
      else if (s === 0) { ytPlaying = false; load(index + 1); play(); }
    } else if (e.data.yt === 'error') {                 // not playable here (removed, or the owner blocks embedding): say why, then skip it
      const code = Number(e.data.c) || 0, t = current();
      if (code === 5 && t && !retried.has(t.id)) { retried.add(t.id); mount(); return; }   // 5 is often a hiccup in the player: try the same song once more
      if (t) { blocked.set(t.id, code); lastError = { id: t.id, title: t.title, code }; }
      if (++failures > tracks.length) { failures = 0; unmount(); changed(); return; }
      changed();
      load(index + 1); play();
    }
  });
  let ctx = null, analyser = null, bins = null;
  let avgBass = 0.15, level = 0, pulse = 0, lastBeat = -1, silent = 0, synth = 0, clock = 0;

  const current = () => tracks[index] || null;
  const state = () => ({ playing: index >= 0 && (isYt() ? ytPlaying : !audio.paused && !audio.ended), title: current()?.title || '', count: tracks.length, index, blocked: Object.fromEntries(blocked), lastError });
  const changed = () => onChange(state());

  function wire() {
    if (ctx) { if (ctx.state === 'suspended') ctx.resume(); return; }
    try {
      ctx = new AudioContext();
      const src = ctx.createMediaElementSource(audio);
      analyser = ctx.createAnalyser();
      analyser.fftSize = 1024;
      analyser.smoothingTimeConstant = 0.5;
      bins = new Uint8Array(analyser.frequencyBinCount);
      src.connect(analyser);
      analyser.connect(ctx.destination);
    } catch { ctx = analyser = null; }
  }

  function load(i) {
    unmount();
    audio.pause();
    if (!tracks.length) { index = -1; audio.removeAttribute('src'); audio.load(); changed(); return; }
    index = ((i % tracks.length) + tracks.length) % tracks.length;
    if (!isYt()) audio.src = `mimi-music://t/${tracks[index].id}`;
    else { audio.removeAttribute('src'); audio.load(); }
  }

  async function play() {
    if (!tracks.length) return false;
    if (index < 0) load(0);
    if (isYt()) { if (frame) cmd('play'); else mount(); return true; }
    wire();
    try { await audio.play(); return true; } catch { return false; }
  }

  audio.addEventListener('play', changed);
  audio.addEventListener('pause', changed);
  audio.addEventListener('playing', () => { failures = 0; });
  audio.addEventListener('ended', () => { load(index + 1); play(); });
  audio.addEventListener('error', () => {      // missing or unreadable file: skip it, but never loop forever
    if (++failures > tracks.length) { failures = 0; changed(); return; }
    load(index + 1); play();
  });

  return {
    state,
    setTracks(list) {
      const playingId = current()?.id;
      tracks = Array.isArray(list) ? list : [];
      const keep = tracks.findIndex((t) => t.id === playingId);
      if (keep >= 0) index = keep;
      else if (playingId !== undefined) { audio.pause(); unmount(); load(0); if (!tracks.length) return; }
      changed();
    },
    play,
    pause() { if (isYt()) cmd('pause'); else audio.pause(); },
    toggle() { if (state().playing) { if (isYt()) cmd('pause'); else audio.pause(); return true; } return play(); },
    next() { if (tracks.length) { load(index + 1); return play(); } },
    prev() {
      if (!tracks.length) return;
      if (!isYt() && audio.currentTime > 3) { audio.currentTime = 0; return; }
      load(index - 1); return play();
    },
    playId(id) { const i = tracks.findIndex((t) => t.id === id); if (i >= 0) { load(i); return play(); } },
    setVolume(v) { vol = Math.max(0, Math.min(1, v)); audio.volume = vol; cmd('volume', vol); },
    get volume() { return audio.volume; },
    get playing() { return state().playing; },
    get title() { return current()?.title || ''; },
    get currentId() { return current()?.id; },

    sample(dt) {
      clock += dt;
      const decay = Math.exp(-dt * 7);
      pulse *= decay;
      if (!state().playing) { level *= Math.exp(-dt * 3); return { energy: level, beat: pulse }; }
      let bass = 0, all = 0;
      if (analyser) {
        analyser.getByteFrequencyData(bins);
        for (let i = 1; i <= 6; i++) bass += bins[i];
        for (let i = 1; i <= 80; i++) all += bins[i];
        bass /= 6 * 255; all /= 80 * 255;
      }
      silent = all < 0.002 ? silent + dt : 0;
      if (silent > 1.2) {                       // analyser is blind (or the track is silent): fake a 120 bpm pulse
        synth += dt;
        if (synth >= 0.5) { synth = 0; pulse = 0.8; }
        level += (0.5 - level) * Math.min(1, dt * 3);
      } else {
        synth = 0;
        level += (Math.min(1, all * 3) - level) * Math.min(1, dt * 6);
        if (bass > 0.3 && bass > avgBass * 1.3 && clock - lastBeat > 0.2) { pulse = 1; lastBeat = clock; }
        avgBass += (bass - avgBass) * Math.min(1, dt * 1.5);
      }
      return { energy: level, beat: pulse };
    },
  };
}
