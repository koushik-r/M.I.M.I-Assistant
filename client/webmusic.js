// Finding songs on YouTube, through the official YouTube Data API (free key from Google Cloud, about 100 searches a day).
// Only the video id, title and channel are kept; songs play in YouTube's own embedded player, so YouTube's ads can appear.
// No audio is extracted. Only the search text and the API key leave the machine.
const net = require('net');

const MAX_RESULTS = 25;
const YT = 'https://www.googleapis.com/youtube/v3';
const YT_KEY = /^[A-Za-z0-9_-]{20,80}$/;
// Languages offered in the Music tab: label, the word added to the YouTube search.
const LANGUAGES = {
  english: ['English', 'english'], hindi: ['Hindi', 'hindi'], tamil: ['Tamil', 'tamil'], telugu: ['Telugu', 'telugu'],
  malayalam: ['Malayalam', 'malayalam'], kannada: ['Kannada', 'kannada'], punjabi: ['Punjabi', 'punjabi'], bengali: ['Bengali', 'bengali'],
  marathi: ['Marathi', 'marathi'], spanish: ['Spanish', 'spanish'], french: ['French', 'french'], korean: ['Korean', 'kpop'],
  japanese: ['Japanese', 'japanese'], arabic: ['Arabic', 'arabic'], instrumental: ['Instrumental (no words)', 'instrumental'],
};
const languageList = () => Object.entries(LANGUAGES).map(([id, v]) => ({ id, label: v[0] }));

function isPrivateHost(host) {
  const h = String(host).toLowerCase().replace(/^\[|\]$/g, '');
  if (h === 'localhost' || /\.(localhost|local|internal|lan|home)$/.test(h)) return true;
  if (net.isIPv4(h)) {
    const [a, b] = h.split('.').map(Number);
    return a === 0 || a === 10 || a === 127 || (a === 169 && b === 254) || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168) || (a === 100 && b >= 64 && b <= 127) || a >= 224;
  }
  if (net.isIPv6(h)) return h === '::' || h === '::1' || /^(fc|fd|fe[89ab]|::ffff:)/.test(h);
  return false;
}

// A stream address we are willing to fetch: http(s), a public host, no credentials in the URL. Returns the URL string or null.
function safeStreamUrl(value) {
  try {
    const u = new URL(String(value));
    if (!['http:', 'https:'].includes(u.protocol) || u.username || u.password || isPrivateHost(u.hostname)) return null;
    return u.href;
  } catch { return null; }
}

const decode = (t) => String(t || '').replace(/&(amp|lt|gt|quot|#39);/g, (m, k) => ({ amp: '&', lt: '<', gt: '>', quot: '"', '#39': "'" }[k]));
const isoSeconds = (d) => { const m = /^PT(?:(\d+)H)?(?:(\d+)M)?(?:(\d+)S)?$/.exec(d || ''); return m ? (+m[1] || 0) * 3600 + (+m[2] || 0) * 60 + (+m[3] || 0) : 0; };

// YouTube Data API v3: search (100 quota units) then videos.list (1 unit) for length and whether embedding is allowed.
async function ytGet(path, params, key, fetchFn) {
  const ctl = new AbortController(), timer = setTimeout(() => ctl.abort(), 10000);
  try {
    const r = await fetchFn(`${YT}/${path}?${new URLSearchParams({ ...params, key })}`, { signal: ctl.signal, headers: { accept: 'application/json' } });
    const d = await r.json().catch(() => ({}));
    if (!r.ok) {
      const reason = d?.error?.errors?.[0]?.reason || '';
      if (reason === 'quotaExceeded' || reason === 'rateLimitExceeded') throw new Error('YouTube: the free daily search limit is used up. It resets at midnight Pacific time; cached searches still work.');
      if (r.status === 400 || r.status === 403) throw new Error(`YouTube rejected the API key (${reason || 'HTTP ' + r.status}). Check it in Settings > Music and that "YouTube Data API v3" is enabled.`);
      throw new Error(`YouTube answered HTTP ${r.status}`);
    }
    return d;
  } catch (e) {
    throw new Error(e.name === 'AbortError' ? 'YouTube did not answer in 10 seconds' : e.message.startsWith('YouTube') ? e.message : 'YouTube could not be reached');
  } finally { clearTimeout(timer); }
}
async function searchYouTube(query, key, fetchFn) {
  if (!YT_KEY.test(key || '')) throw new Error('YouTube needs a free API key. Create one in Google Cloud Console (enable "YouTube Data API v3") and enter it in Settings > Music.');
  const s = await ytGet('search', { part: 'snippet', type: 'video', videoCategoryId: '10', videoEmbeddable: 'true', maxResults: String(MAX_RESULTS), q: query }, key, fetchFn);
  const ids = (s?.items || []).map((i) => i?.id?.videoId).filter((id) => /^[A-Za-z0-9_-]{11}$/.test(String(id)));
  if (!ids.length) return [];
  const v = await ytGet('videos', { part: 'contentDetails,status', id: ids.join(',') }, key, fetchFn);
  const info = new Map((v?.items || []).map((i) => [i.id, i]));
  const out = [];
  for (const it of s.items) {
    const id = it?.id?.videoId, extra = info.get(id);
    if (!extra || extra.status?.embeddable === false) continue;
    out.push({ title: decode(it.snippet?.title || 'Video').trim().slice(0, 120), artist: decode(it.snippet?.channelTitle || '').replace(/ - Topic$/, '').slice(0, 120),
      source: 'youtube', duration: isoSeconds(extra.contentDetails?.duration), videoId: id });
  }
  return out;
}

// Returns [{ title, artist, source: 'youtube', duration, videoId }]. language: a key of LANGUAGES or ''.
async function search(source, query, { youtubeKey = '', language = '', fetch: fetchFn = globalThis.fetch } = {}) {
  const q = String(query ?? '').trim();
  if (q.length > 80) throw new Error('That search is too long');
  const lang = language ? LANGUAGES[language] : null;
  if (language && !lang) throw new Error('Unknown language');
  if (source !== 'youtube') throw new Error('Unknown source');
  if (q.length < 2 && !lang) throw new Error('Type at least 2 characters to search');
  return searchYouTube(lang ? `${q} ${lang[1]} songs`.trim() : q, youtubeKey, fetchFn);
}

module.exports = { languageList, search, safeStreamUrl, isPrivateHost, isoSeconds };
