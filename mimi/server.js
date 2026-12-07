// Local-only endpoint. Browser pages are rejected so a website cannot poke the companion.
const http = require('http');

const FIELDS = ['status', 'type', 'card', 'environment', 'branch', 'summary'];

function clean(body) {
  const out = {};
  for (const f of FIELDS) if (body?.[f] !== undefined && body[f] !== null) out[f] = String(body[f]).slice(0, 600);
  return out.status ? out : null;
}

// A page with YouTube's IFrame Player API. The companion embeds it and talks to it with postMessage ({yt:'cmd'} in, {yt:'state'} out).
const ytPage = (id) => `<!doctype html><meta charset="utf-8"><body style="margin:0;background:#000"><div id="p"></div><script>
var player, ready = false, pending = [], vol = 0.7;
function send(m) { parent.postMessage(m, '*'); }
function run(m) { if (m.c === 'play') player.playVideo(); else if (m.c === 'pause') player.pauseVideo(); else if (m.c === 'volume') { vol = m.v; player.setVolume(Math.round(m.v * 100)); } }
var tag = document.createElement('script'); tag.src = 'https://www.youtube.com/iframe_api'; document.head.appendChild(tag);
window.onYouTubeIframeAPIReady = function () {
  player = new YT.Player('p', { width: '100%', height: '100%', videoId: '${id}', playerVars: { autoplay: 1, playsinline: 1, rel: 0, origin: location.origin },
    events: { onReady: function () { ready = true; send({ yt: 'ready' }); pending.forEach(run); pending = []; },
      onStateChange: function (e) { send({ yt: 'state', s: e.data }); }, onError: function (e) { send({ yt: 'error', c: e.data }); } } });
};
addEventListener('message', function (e) { var m = e.data; if (e.source !== parent || !m || m.yt !== 'cmd') return; if (ready) run(m); else pending.push(m); });
</script>`;

const MUSIC_ACTIONS = ['play', 'pause', 'toggle', 'next', 'prev'];

function createServer({ port, onAlert, onPower, onQuit, onMusic, status }) {
  const server = http.createServer((req, res) => {
    const reply = (code, data) => { res.writeHead(code, { 'content-type': 'application/json' }); res.end(JSON.stringify(data)); };
    if (req.headers.origin || !/^(127\.0\.0\.1|localhost)(:\d+)?$/.test(req.headers.host || '')) return reply(403, { error: 'local callers only' });
    if (req.method === 'GET' && req.url === '/status') return reply(200, status());
    if (req.method === 'GET' && req.url.startsWith('/yt?')) {          // the page that hosts YouTube's embedded player for the companion's player
      const v = new URL(req.url, 'http://127.0.0.1').searchParams.get('v') || '';
      if (!/^[A-Za-z0-9_-]{11}$/.test(v)) return reply(400, { error: 'bad video id' });
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8', 'cache-control': 'no-store',
        'content-security-policy': "default-src 'none'; script-src 'unsafe-inline' https://www.youtube.com https://s.ytimg.com; frame-src https://www.youtube.com https://www.youtube-nocookie.com; style-src 'unsafe-inline'; img-src https:" });
      return res.end(ytPage(v));
    }
    if (req.method !== 'POST') return reply(404, { error: 'not found' });
    if (!/^application\/json/.test(req.headers['content-type'] || '')) return reply(415, { error: 'send application/json' });
    let raw = '';
    req.on('data', (c) => { raw += c; if (raw.length > 20000) req.destroy(); });
    req.on('end', () => {
      let body;
      try { body = JSON.parse(raw || '{}'); } catch { return reply(400, { error: 'invalid JSON' }); }
      if (req.url === '/notify') {
        const alert = clean(body);
        if (!alert) return reply(400, { error: 'status is required' });
        onAlert(alert);
        return reply(200, { ok: true });
      }
      if (req.url === '/power' && typeof body.on === 'boolean') { onPower(body.on); return reply(200, status()); }
      if (req.url === '/music' && MUSIC_ACTIONS.includes(body.action)) { onMusic(body.action); return reply(200, status()); }
      if (req.url === '/quit') { reply(200, { ok: true }); return onQuit(); }
      return reply(404, { error: 'not found' });
    });
  });
  server.on('error', (e) => console.error('Notify endpoint unavailable:', e.message));
  server.listen(port, '127.0.0.1');
  return server;
}

module.exports = { createServer, clean };
