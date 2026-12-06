// The user's own music: a playlist of local files they picked. Nothing is downloaded or streamed from anywhere.
// The renderer never sees file paths; it plays `mimi-music://t/<id>` and main resolves the id (see main.js).
const fs = require('fs');
const path = require('path');

const AUDIO = /\.(mp3|m4a|aac|wav|flac|ogg|oga|opus|weba|webm)$/i;
const EXTENSIONS = ['mp3', 'm4a', 'aac', 'wav', 'flac', 'ogg', 'oga', 'opus', 'weba', 'webm'];
const MAX_TRACKS = 2000;

const titleOf = (file) => path.basename(file).replace(/\.[^.]+$/, '').replace(/_+/g, ' ').trim() || path.basename(file);

// Audio files under a folder (recursive, no symlinks), sorted by path.
function scan(dir, limit = MAX_TRACKS) {
  const out = [], stack = [dir];
  while (stack.length && out.length < limit) {
    const d = stack.pop();
    let entries;
    try { entries = fs.readdirSync(d, { withFileTypes: true }); } catch { continue; }
    for (const e of entries) {
      const full = path.join(d, e.name);
      if (e.isDirectory()) stack.push(full);
      else if (e.isFile() && AUDIO.test(e.name)) out.push(full);
    }
  }
  return out.sort((a, b) => a.localeCompare(b, undefined, { numeric: true })).slice(0, limit);
}

// Library over a store's `state.music = { tracks: [{ id, file, title }], nextId }`.
function createLibrary(store) {
  const data = () => {
    const m = store.state.music;
    if (!m || !Array.isArray(m.tracks)) store.state.music = { tracks: [], nextId: 1 };
    return store.state.music;
  };
  return {
    tracks: () => data().tracks.map(({ id, title }) => ({ id, title })),
    fileOf: (id) => data().tracks.find((t) => t.id === id)?.file || null,
    add(files) {
      const m = data(), have = new Set(m.tracks.map((t) => t.file.toLowerCase()));
      let added = 0;
      for (const f of files) {
        if (typeof f !== 'string' || !AUDIO.test(f) || have.has(f.toLowerCase()) || m.tracks.length >= MAX_TRACKS) continue;
        have.add(f.toLowerCase());
        m.tracks.push({ id: m.nextId++, file: f, title: titleOf(f) });
        added++;
      }
      if (added) store.save();
      return added;
    },
    remove(id) { const m = data(); const n = m.tracks.length; m.tracks = m.tracks.filter((t) => t.id !== id); if (m.tracks.length !== n) store.save(); },
    clear() { data().tracks = []; store.save(); },
  };
}

module.exports = { createLibrary, scan, titleOf, EXTENSIONS, AUDIO };
