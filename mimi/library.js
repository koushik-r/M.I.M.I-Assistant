// The playlist: songs the user picked from web search results (see webmusic.js). Only the title, artist and stream
// address are kept. The renderer never sees the address; it plays `mimi-music://t/<id>` and main resolves the id.
const MAX_TRACKS = 500;

// Library over a store's `state.music = { tracks: [{ id, title, artist, source, url }], nextId }`.
function createLibrary(store) {
  const data = () => {
    const m = store.state.music;
    if (!m || !Array.isArray(m.tracks)) store.state.music = { tracks: [], nextId: 1 };
    // an older build kept local files here; those are no longer supported, so drop them
    store.state.music.tracks = store.state.music.tracks.filter((t) => typeof t.url === 'string');
    return store.state.music;
  };
  return {
    tracks: () => data().tracks.map(({ id, title, artist, source }) => ({ id, title, artist: artist || '', source: source || '' })),
    urlOf: (id) => data().tracks.find((t) => t.id === id)?.url || null,
    // Adds a result (already validated by webmusic.js). Returns the new track's id, or the existing one if it is there already.
    add({ title, artist, source, url }) {
      const m = data(), have = m.tracks.find((t) => t.url === url);
      if (have) return have.id;
      if (m.tracks.length >= MAX_TRACKS) throw new Error(`The playlist is full (${MAX_TRACKS} songs). Remove some first.`);
      const t = { id: m.nextId++, title: String(title).slice(0, 200), artist: String(artist || '').slice(0, 200), source: String(source || ''), url };
      m.tracks.push(t);
      store.save();
      return t.id;
    },
    remove(id) { const m = data(); const n = m.tracks.length; m.tracks = m.tracks.filter((t) => t.id !== id); if (m.tracks.length !== n) store.save(); },
    clear() { data().tracks = []; store.save(); },
  };
}

module.exports = { createLibrary, MAX_TRACKS };
