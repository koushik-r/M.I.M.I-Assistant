// Finding songs on the web, to play on demand like a streaming app but with no ads. Two catalogs built for open apps,
// no scraping and no account needed for the first:
//  - Audius: artist-uploaded songs, remixes and mixes, searchable, plus a trending list. Open API, no key, no ads.
//  - Jamendo: independent artists under Creative Commons licences. Ad-free; needs a free client ID from developer.jamendo.com.
// (Spotify and YouTube Music cannot be played ad-free by another app: that is what their paid plans are for, and their
// streams are not available to third-party apps.)
// Only the search text (and the Jamendo client ID) leaves the machine. Stream addresses come back from these services
// and are checked here before anything fetches them.
const net = require('net');

const AUDIUS = 'https://api.audius.co/v1';
const APP_NAME = 'Mimi';
const JAMENDO = 'https://api.jamendo.com/v3.0/tracks/';
const MAX_RESULTS = 25;
// Languages offered in Settings: label, the word searched on Audius (it has no language filter, so the word is matched
// against titles, tags and artists), and Jamendo's lyrics-language code.
const LANGUAGES = {
  english: ['English', 'english', 'en'], hindi: ['Hindi', 'hindi', 'hi'], tamil: ['Tamil', 'tamil', 'ta'], telugu: ['Telugu', 'telugu', 'te'],
  malayalam: ['Malayalam', 'malayalam', 'ml'], kannada: ['Kannada', 'kannada', 'kn'], punjabi: ['Punjabi', 'punjabi', 'pa'], bengali: ['Bengali', 'bengali', 'bn'],
  marathi: ['Marathi', 'marathi', 'mr'], spanish: ['Spanish', 'spanish', 'es'], french: ['French', 'french', 'fr'], korean: ['Korean', 'kpop', 'ko'],
  japanese: ['Japanese', 'japanese', 'ja'], arabic: ['Arabic', 'arabic', 'ar'], instrumental: ['Instrumental (no words)', 'instrumental', ''],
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

async function getJson(url, fetchFn, label) {
  const ctl = new AbortController(), timer = setTimeout(() => ctl.abort(), 10000);
  try {
    const r = await fetchFn(url, { signal: ctl.signal, headers: { accept: 'application/json', 'user-agent': 'Mimi-companion' } });
    if (!r.ok) throw new Error(`${label} answered HTTP ${r.status}`);
    return await r.json();
  } catch (e) {
    throw new Error(e.name === 'AbortError' ? `${label} did not answer in 10 seconds` : e.message.startsWith(label) ? e.message : `${label} could not be reached (${e.message})`);
  } finally { clearTimeout(timer); }
}

// query '' = what is trending right now.
async function searchAudius(query, fetchFn) {
  const url = query
    ? `${AUDIUS}/tracks/search?query=${encodeURIComponent(query)}&limit=${MAX_RESULTS}&app_name=${APP_NAME}`
    : `${AUDIUS}/tracks/trending?limit=${MAX_RESULTS}&app_name=${APP_NAME}`;
  const d = await getJson(url, fetchFn, 'Audius');
  const out = [];
  for (const t of d?.data || []) {
    if (t.is_streamable === false || t.is_delete || !/^[A-Za-z0-9]{1,24}$/.test(String(t.id))) continue;
    out.push({ title: String(t.title || 'Track').trim().slice(0, 120), artist: String(t.user?.name || '').slice(0, 120), source: 'audius',
      duration: Number.isFinite(t.duration) ? t.duration : 0, url: `${AUDIUS}/tracks/${t.id}/stream?app_name=${APP_NAME}` });
  }
  return out;
}

async function searchJamendo(query, clientId, fetchFn, lang) {
  if (!/^[A-Za-z0-9]{4,64}$/.test(clientId || '')) throw new Error('Jamendo needs a free client ID: get one at developer.jamendo.com and enter it above.');
  const url = `${JAMENDO}?client_id=${encodeURIComponent(clientId)}&format=json&limit=${MAX_RESULTS}&audioformat=mp32&order=popularity_total&search=${encodeURIComponent(query)}${lang ? `&lang=${lang}` : ''}`;
  const d = await getJson(url, fetchFn, 'Jamendo');
  if (d?.headers?.status && d.headers.status !== 'success') throw new Error(`Jamendo: ${String(d.headers.error_message || 'request failed').slice(0, 160)}`);
  const out = [];
  for (const t of d?.results || []) {
    const u = safeStreamUrl(t.audio);
    if (u) out.push({ title: String(t.name || 'Track').slice(0, 120), artist: String(t.artist_name || '').slice(0, 120), source: 'jamendo', duration: Number(t.duration) || 0, url: u });
  }
  return out;
}

// source: 'audius' | 'jamendo'; language: a key of LANGUAGES or ''. Returns [{ title, artist, source, duration, url }].
async function search(source, query, { clientId = '', language = '', fetch: fetchFn = globalThis.fetch } = {}) {
  let q = String(query ?? '').trim();
  if (q.length > 80) throw new Error('That search is too long');
  const lang = language ? LANGUAGES[language] : null;
  if (language && !lang) throw new Error('Unknown language');
  if (source === 'audius') {
    if (q.length === 1) throw new Error('Type at least 2 characters, or leave it empty for what is trending');
    if (lang) q = `${q} ${lang[1]}`.trim();   // no text but a language: songs in that language
    return searchAudius(q, fetchFn);
  }
  if (source === 'jamendo') {
    if (q.length < 2) throw new Error('Type at least 2 characters to search');
    return searchJamendo(q, clientId, fetchFn, lang && lang[2]);
  }
  throw new Error('Unknown source');
}

module.exports = { languageList, search, safeStreamUrl, isPrivateHost };
