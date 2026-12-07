// The playlist: songs the user picked from web search results (see webmusic.js), kept in a plain text file (music.txt),
// the same idea as the Work Manager's summary.txt: no database, easy to read, back up or edit by hand.
// The renderer never sees the stream address; it plays `mimi-music://t/<id>` and main resolves the id.
//
//   ######## MIMI MUSIC (one [song] block per song; you may add a YouTube link on its own line) ########
//   next_id: 3
//   [song]
//   id: 1
//   title: Some song
//   artist: Some artist
//   source: youtube
//   video: dQw4w9WgXcQ
//   [/song]
//   ######## END MIMI MUSIC ########
const fs = require('fs');

const MAX_TRACKS = 500;
const BEGIN = '######## MIMI MUSIC (one [song] block per song; you may add a YouTube link on its own line) ########';
const END = '######## END MIMI MUSIC ########';
const VIDEO = /^[A-Za-z0-9_-]{11}$/;
const YT_LINK = /^https?:\/\/(?:www\.|m\.|music\.)?(?:youtube\.com\/watch\?(?:[^\s#]*&)?v=|youtu\.be\/)([A-Za-z0-9_-]{11})(?![A-Za-z0-9_-])/i;

const esc = (s) => String(s).replace(/\\/g, '\\\\').replace(/\n/g, '\\n').replace(/\r/g, '\\r');
const unesc = (s) => s.replace(/\\([\\nr])/g, (_, c) => (c === 'n' ? '\n' : c === 'r' ? '\r' : '\\'));

function parse(text) {
  const out = { tracks: [], nextId: 1, links: [] };
  let cur = null;
  for (const raw of String(text).split(/\r?\n/)) {
    const line = raw.trim();
    if (!line || line.startsWith('########')) continue;
    if (line === '[song]') { cur = {}; continue; }
    if (line === '[/song]') {
      if (cur && Number.isInteger(cur.id) && cur.id > 0 && VIDEO.test(cur.videoId || '')) out.tracks.push(cur);
      cur = null; continue;
    }
    const m = /^([a-z_]+):\s?(.*)$/.exec(raw.trim());
    if (cur) {
      if (!m) continue;
      const v = unesc(m[2]);
      if (m[1] === 'id') cur.id = Number(v);
      else if (m[1] === 'title') cur.title = v.slice(0, 200);
      else if (m[1] === 'artist') cur.artist = v.slice(0, 200);
      else if (m[1] === 'source') cur.source = v;
      else if (m[1] === 'video') cur.videoId = v;
      else if (m[1] === 'url') cur.url = v;
    } else if (m && m[1] === 'next_id') {
      const n = Number(m[2]); if (Number.isInteger(n) && n > 0) out.nextId = n;
    } else {
      const y = YT_LINK.exec(line);
      if (y) out.links.push(y[1]);
    }
  }
  const top = out.tracks.reduce((a, t) => Math.max(a, t.id), 0);
  if (out.nextId <= top) out.nextId = top + 1;
  return out;
}

function render({ tracks, nextId }) {
  const blocks = tracks.map((t) => ['[song]', `id: ${t.id}`, `title: ${esc(t.title || '')}`, `artist: ${esc(t.artist || '')}`,
    `source: ${esc(t.source || '')}`, `video: ${t.videoId}`, ...(t.url ? [`url: ${esc(t.url)}`] : []), '[/song]'].join('\n'));
  return `${BEGIN}\nnext_id: ${nextId}\n\n${blocks.join('\n\n')}${blocks.length ? '\n\n' : ''}${END}\n`;
}

// Library over `file`. `legacy` (optional) is the old state store: songs saved there before music.txt existed are moved over once.
function createLibrary(file, legacy) {
  let data = null, stamp = null;
  const write = () => {
    try { fs.writeFileSync(file + '.tmp', render(data)); fs.renameSync(file + '.tmp', file); stamp = fs.statSync(file).mtimeMs; }
    catch (e) { console.error('Could not save music.txt:', e.message); }
  };
  const load = () => {
    let mtime = null;
    try { mtime = fs.statSync(file).mtimeMs; } catch { /* no file yet */ }
    if (data && mtime === stamp) return data;
    if (mtime === null) {
      data = { tracks: [], nextId: 1 };
      const old = legacy?.state?.music;
      if (old && Array.isArray(old.tracks)) {
        data.tracks = old.tracks.filter((t) => VIDEO.test(t.videoId || '')).map((t) => ({ id: t.id, title: t.title, artist: t.artist, source: t.source, videoId: t.videoId }));
        data.nextId = Math.max(Number(old.nextId) || 1, data.tracks.reduce((a, t) => Math.max(a, t.id), 0) + 1);
        delete legacy.state.music; legacy.save();
      }
      write();
      return data;
    }
    const p = parse(fs.readFileSync(file, 'utf8'));
    data = { tracks: p.tracks, nextId: p.nextId };
    let changed = false;
    for (const v of p.links) {   // a link pasted into the file becomes a song; its title is filled in when it is first searched or edited
      if (data.tracks.length >= MAX_TRACKS || data.tracks.some((t) => t.videoId === v)) continue;
      data.tracks.push({ id: data.nextId++, title: `YouTube ${v}`, artist: '', source: 'youtube', videoId: v });
      changed = true;
    }
    stamp = mtime;
    if (changed) write();
    return data;
  };
  return {
    tracks: () => load().tracks.map(({ id, title, artist, source, videoId }) => ({ id, title: title || '', artist: artist || '', source: source || '', videoId })),
    urlOf: (id) => load().tracks.find((t) => t.id === id)?.url || null,
    // Adds a result (already validated by webmusic.js). Returns the new track's id, or the existing one if it is there already.
    add({ title, artist, source, url, videoId }) {
      if (videoId && !VIDEO.test(videoId)) throw new Error('Not a valid video');
      const m = load(), have = m.tracks.find((t) => (url && t.url === url) || (videoId && t.videoId === videoId));
      if (have) return have.id;
      if (!videoId) throw new Error('Not a valid video');
      if (m.tracks.length >= MAX_TRACKS) throw new Error(`The playlist is full (${MAX_TRACKS} songs). Remove some first.`);
      const t = { id: m.nextId++, title: String(title).slice(0, 200), artist: String(artist || '').slice(0, 200), source: String(source || ''), videoId };
      m.tracks.push(t);
      write();
      return t.id;
    },
    remove(id) { const m = load(); const n = m.tracks.length; m.tracks = m.tracks.filter((t) => t.id !== id); if (m.tracks.length !== n) write(); },
    clear() { load().tracks = []; write(); },
    file,
  };
}

module.exports = { createLibrary, MAX_TRACKS, parse, render };
