const cmd = process.argv[2];
const port = Number(process.env.COMPANION_PORT) || 47800;
const base = `http://127.0.0.1:${port}`;
const post = (url, body) => fetch(base + url, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) });

const run = {
  on: () => post('/power', { on: true }),
  off: () => post('/power', { on: false }),
  status: () => fetch(base + '/status'),
  quit: () => post('/quit', {}),
}[cmd];

if (!run) { console.log('Usage: node cli.js on|off|status|quit'); process.exit(1); }
run().then((r) => r.text()).then(console.log).catch(() => { console.error('Work Management is not running.'); process.exit(1); });
