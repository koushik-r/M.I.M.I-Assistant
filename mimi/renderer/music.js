// Playback and beat detection. The dance in app.js/avatar.js follows `sample()`.
// Audio comes from main's mimi-music:// protocol (the user's own files). It answers with CORS headers so the
// analyser can read it; if analysis ever returns silence, a steady synthetic beat keeps the dance going.
export function createMusic({ onChange }) {
  const audio = new Audio();
  audio.crossOrigin = 'anonymous';
  audio.preload = 'auto';
  audio.volume = 0.7;   // the saved volume arrives from main with the config

  let tracks = [], index = -1, failures = 0;
  let ctx = null, analyser = null, bins = null;
  let avgBass = 0.15, level = 0, pulse = 0, lastBeat = -1, silent = 0, synth = 0, clock = 0;

  const current = () => tracks[index] || null;
  const state = () => ({ playing: !audio.paused && !audio.ended && index >= 0, title: current()?.title || '', count: tracks.length, index });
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
    if (!tracks.length) { index = -1; audio.removeAttribute('src'); audio.load(); changed(); return; }
    index = ((i % tracks.length) + tracks.length) % tracks.length;
    audio.src = `mimi-music://t/${tracks[index].id}`;
  }

  async function play() {
    if (!tracks.length) return false;
    if (index < 0) load(0);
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
      else if (playingId !== undefined) { audio.pause(); load(0); if (!tracks.length) return; }
      changed();
    },
    play,
    pause() { audio.pause(); },
    toggle() { return audio.paused ? play() : (audio.pause(), true); },
    next() { if (tracks.length) { load(index + 1); return play(); } },
    prev() {
      if (!tracks.length) return;
      if (audio.currentTime > 3) { audio.currentTime = 0; return; }
      load(index - 1); return play();
    },
    playId(id) { const i = tracks.findIndex((t) => t.id === id); if (i >= 0) { load(i); return play(); } },
    setVolume(v) { audio.volume = Math.max(0, Math.min(1, v)); },
    get volume() { return audio.volume; },
    get playing() { return state().playing; },
    get title() { return current()?.title || ''; },
    get currentId() { return current()?.id; },

    // Call once per frame. energy 0..1 (smoothed loudness), beat 0..1 (jumps to 1 on a kick, then decays).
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
