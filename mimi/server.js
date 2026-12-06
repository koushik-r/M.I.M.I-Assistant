// Local-only endpoint. Browser pages are rejected so a website cannot poke the companion.
const http = require('http');

const FIELDS = ['status', 'type', 'card', 'environment', 'branch', 'summary'];

function clean(body) {
  const out = {};
  for (const f of FIELDS) if (body?.[f] !== undefined && body[f] !== null) out[f] = String(body[f]).slice(0, 600);
  return out.status ? out : null;
}

const MUSIC_ACTIONS = ['play', 'pause', 'toggle', 'next', 'prev'];

function createServer({ port, onAlert, onPower, onQuit, onMusic, status }) {
  const server = http.createServer((req, res) => {
    const reply = (code, data) => { res.writeHead(code, { 'content-type': 'application/json' }); res.end(JSON.stringify(data)); };
    if (req.headers.origin || !/^(127\.0\.0\.1|localhost)(:\d+)?$/.test(req.headers.host || '')) return reply(403, { error: 'local callers only' });
    if (req.method === 'GET' && req.url === '/status') return reply(200, status());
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
