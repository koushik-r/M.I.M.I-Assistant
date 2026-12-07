const { app, BrowserWindow, WebContentsView, Tray, Menu, nativeImage, ipcMain, screen, powerMonitor, globalShortcut, clipboard, shell, dialog, protocol, net } = require('electron');
const crypto = require('crypto');
const fs = require('fs');
const path = require('path');
const brain = require('./brain');
const { createServer } = require('./server');
const { createStore } = require('./store');
const { createWorkManager, menuItem, details } = require('./work-manager');
const { createLibrary } = require('./library');
const { createYtCache } = require('./ytcache');
const webmusic = require('./webmusic');
const { createWorkManagerConfig } = require('./work-manager-config');
const { createAzure } = require('./azure');
const { createRunner } = require('./runner');

// Music is played from mimi-music://t/<id>; main maps ids to the stream addresses of songs the user added and nothing else.
protocol.registerSchemesAsPrivileged([{ scheme: 'mimi-music', privileges: { standard: true, secure: true, stream: true, supportFetchAPI: true, corsEnabled: true } }]);

const defaults = require('./config.example.json');
let ytcache, win, tray, config, store, workManager, cursorTimer, library, wmConfig, azure, runner, rendererReady = false;
let musicState = { playing: false, title: '', count: 0 };
let eventsFile = '';

function loadConfig() {
  const file = path.join(app.getPath('userData'), 'config.json');
  try {
    if (!fs.existsSync(file)) fs.writeFileSync(file, JSON.stringify(defaults, null, 2));
    const saved = JSON.parse(fs.readFileSync(file, 'utf8'));
    if (saved.autoStartDispatcher !== undefined && saved.autoStartWorkManager === undefined) saved.autoStartWorkManager = saved.autoStartDispatcher;
    return { ...defaults, ...saved, file };
  } catch (err) {
    console.error('Bad config.json, using defaults:', err.message);
    return { ...defaults, file };
  }
}

const send = (channel, data) => { if (rendererReady && !win.isDestroyed()) win.webContents.send(channel, data); };
const prefs = () => ({ name: config.name, size: store.state.size, roam: store.state.roam, volume: store.state.volume ?? 0.7, theme: uiPrefs().theme, port: config.port });

// ---------- Work Manager look: theme and layout, shared by every window and remembered in state.json ----------
const THEME_IDS = ['graphite', 'arctic', 'forest', 'plum'];
const THEME_BG = { graphite: '#101719', arctic: '#eef3f5', forest: '#101a15', plum: '#17131f' };   // window colour before the page paints
const uiPrefs = () => {
  const st = store ? store.state : {};
  const w = Number(st.workWidth);
  return {
    theme: THEME_IDS.includes(st.theme) ? st.theme : 'graphite',
    view: st.view === 'collage' ? 'collage' : 'focus',
    service: st.service === 'music' ? 'music' : 'work',
    position: st.position === 'right' ? 'right' : 'left',
    workWidth: Number.isInteger(w) && w >= 35 && w <= 65 ? w : 55,
  };
};
const pushUi = () => {
  const p = uiPrefs();
  if (statusWin && !statusWin.isDestroyed()) statusWin.webContents.send('ui', p);
  if (settingsView && !settingsView.webContents.isDestroyed()) settingsView.webContents.send('ui', p);
};
function paintWindows() {
  const bg = THEME_BG[uiPrefs().theme];
  if (statusWin && !statusWin.isDestroyed()) statusWin.setBackgroundColor(bg);
  if (settingsView && !settingsView.webContents.isDestroyed()) settingsView.setBackgroundColor(bg);
}

function startCursor() {
  clearInterval(cursorTimer);
  cursorTimer = setInterval(() => {
    if (!win || win.isDestroyed()) { clearInterval(cursorTimer); return; }   // window gone (quitting): stop ticking
    const p = screen.getCursorScreenPoint(), b = win.getContentBounds();
    send('cursor', { x: p.x - b.x, y: p.y - b.y, idle: powerMonitor.getSystemIdleTime() });
  }, 50);
}

// Unread alerts are replayed one after another when she is switched back on.
function flush() {
  if (!rendererReady || !store.state.on) return;
  for (const a of store.pending()) send('alert', a);
}

function setPower(on) {
  if (!win || win.isDestroyed()) return;   // quitting
  store.state.on = on;
  store.save();
  if (on) {
    win.showInactive();
    win.setIgnoreMouseEvents(true);
    send('power', true);
    startCursor();
    flush();
  } else {
    send('power', false);
    win.setIgnoreMouseEvents(true);
    clearInterval(cursorTimer);
    win.hide();
  }
  buildTray();
}

function onAlert(alert) {
  const stored = store.add(alert);
  if (store.state.on) send('alert', stored);
}

const command = (c) => { if (!store.state.on) setPower(true); send('command', c); };
function setPref(key, value) {
  store.state[key] = value;
  store.save();
  send('config', prefs());
  buildTray();
  pushSettings();
  pushUi();
}

function template() {
  const roam = [['floor', 'Walk along the bottom'], ['anywhere', 'Roam the whole screen'], ['follow', 'Follow my mouse'], ['stay', 'Stay put']];
  return [
    { label: store.state.on ? 'Turn off' : 'Turn on', click: () => setPower(!store.state.on) },
    { label: 'Work Manager…', click: openStatus },   // shows the cards, or "configure" when not set up; its ⚙ (top right) opens Settings
    { type: 'separator' },
    { label: 'Throw a ball', click: () => command('ball') },
    { label: 'Give a cookie', click: () => command('cookie') },
    { label: 'Dance', click: () => command('dance') },
    { label: 'Music', submenu: [
      { label: musicState.playing ? 'Pause' : 'Play', click: () => musicCommand('toggle') },
      { label: 'Previous', click: () => musicCommand('prev') },
      { label: 'Next', click: () => musicCommand('next') },
      { type: 'separator' },
      { label: 'Find music…', click: showMusic },
      { label: 'Show player', click: () => command('player') },
      { label: 'Clear playlist', click: () => { library.clear(); sendMusicList(); } },
    ] },
    { label: 'Nap', click: () => command('sleep') },
    { type: 'separator' },
    { label: 'Movement', submenu: roam.map(([id, label]) => ({ label, type: 'radio', checked: store.state.roam === id, click: () => setPref('roam', id) })) },
    { label: 'Size', submenu: [[0.7, 'Small'], [1, 'Medium'], [1.35, 'Large']].map(([v, label]) => ({ label, type: 'radio', checked: store.state.size === v, click: () => setPref('size', v) })) },
    { type: 'separator' },
    { label: 'Quit', click: () => app.quit() },
  ];
}

let statusWin;
function openStatus() {
  if (statusWin && !statusWin.isDestroyed()) { statusWin.show(); statusWin.focus(); return; }
  statusWin = new BrowserWindow({
    width: 1360, height: 860, minWidth: 880, minHeight: 600, title: 'Work Manager', autoHideMenuBar: true, backgroundColor: THEME_BG[uiPrefs().theme],
    webPreferences: { preload: path.join(__dirname, 'status-preload.js'), contextIsolation: true, nodeIntegration: false, sandbox: true },
  });
  statusWin.setMenuBarVisibility(false);
  statusWin.webContents.on('will-navigate', (e) => e.preventDefault());
  statusWin.webContents.setWindowOpenHandler(() => ({ action: 'deny' }));
  statusWin.on('resize', fitSettings);
  statusWin.on('closed', () => { settingsView = null; });
  statusWin.loadFile(path.join(__dirname, 'status.html'));
}
// ---------- settings: shown inside the Work Manager window (a view over it), opened from its ⚙ or the tray ----------
let settingsView;
const live = (w) => w && !w.isDestroyed();
const viewLive = () => settingsView && !settingsView.webContents.isDestroyed();
const fromSettings = (e) => viewLive() && e.sender === settingsView.webContents;
const pushSettings = () => { if (viewLive()) settingsView.webContents.send('changed'); };
const pushStatus = () => { if (live(statusWin)) statusWin.webContents.send('refresh'); };
function showMusic() {          // the Music service lives in the workManager window
  closeSettings();
  openStatus();
  if (uiPrefs().view !== 'collage') setPref('service', 'music');
}
const fitSettings = () => { if (viewLive() && live(statusWin)) { const b = statusWin.getContentBounds(); settingsView.setBounds({ x: 0, y: 0, width: b.width, height: b.height }); } };
function closeSettings() {
  if (!viewLive()) return;
  if (live(statusWin)) statusWin.contentView.removeChildView(settingsView);
  settingsView.webContents.close();
  settingsView = null;
  if (live(statusWin)) statusWin.webContents.send('refresh');
}
function openSettings(tab) {
  openStatus();
  if (viewLive()) { if (tab) settingsView.webContents.send('tab', tab); return; }
  settingsView = new WebContentsView({ webPreferences: { preload: path.join(__dirname, 'settings-preload.js'), contextIsolation: true, nodeIntegration: false, sandbox: true } });
  settingsView.setBackgroundColor(THEME_BG[uiPrefs().theme]);
  statusWin.contentView.addChildView(settingsView);
  fitSettings();
  settingsView.webContents.on('will-navigate', (e) => e.preventDefault());
  settingsView.webContents.setWindowOpenHandler(() => ({ action: 'deny' }));
  settingsView.webContents.loadFile(path.join(__dirname, 'settings.html'), tab ? { query: { tab } } : undefined);
}
const fromStatus = (e) => (live(statusWin) && e.sender === statusWin.webContents) || fromSettings(e);
ipcMain.handle('settings:close', (e) => { if (fromSettings(e)) closeSettings(); });
ipcMain.handle('settings:open', (e, tab) => {
  const ok = ['general', 'workManager', 'music'].includes(tab) ? tab : undefined;
  if (fromStatus(e)) openSettings(ok);                                   // from the workManager window: the settings screen itself
  else if (fromWindow(e)) { if (tab === 'music') showMusic(); else openSettings(ok); }   // from the pet: "find music" opens the Music service
});

// Per-user config.json (in %APPDATA%\Mimi). Most fields apply at once; port and eventsFile need a restart.
const CONFIG_KEYS = ['name', 'hotkey', 'port', 'startState', 'backendUrl', 'backendTokenEnv', 'eventsFile', 'youtubeApiKey', 'autoStartWorkManager'];
const publicConfig = () => Object.fromEntries(CONFIG_KEYS.map((k) => [k, config[k] ?? defaults[k] ?? '']));
function validate(c) {
  const out = {}, str = (k, max) => { if (typeof c[k] !== 'string' || c[k].length > max) throw new Error(`${k} is not valid`); return c[k].trim(); };
  out.name = str('name', 40); if (!out.name) throw new Error('Name cannot be empty');
  out.hotkey = str('hotkey', 40);
  out.port = Number(c.port); if (!Number.isInteger(out.port) || out.port < 1024 || out.port > 65535) throw new Error('Port must be 1024-65535');
  if (!['last', 'on', 'off'].includes(c.startState)) throw new Error('Start state must be last, on or off');
  out.startState = c.startState;
  out.backendUrl = str('backendUrl', 500);
  if (out.backendUrl && !/^https?:\/\//i.test(out.backendUrl)) throw new Error('Backend URL must start with http:// or https://');
  out.backendTokenEnv = str('backendTokenEnv', 100);
  if (out.backendTokenEnv && !/^[A-Za-z_][A-Za-z0-9_]*$/.test(out.backendTokenEnv)) throw new Error('Token variable name may only use letters, digits and _');
  out.eventsFile = str('eventsFile', 500);
  out.youtubeApiKey = typeof c.youtubeApiKey === 'string' ? c.youtubeApiKey.trim() : '';
  if (!/^[A-Za-z0-9_-]{0,80}$/.test(out.youtubeApiKey)) throw new Error('YouTube API key may only use letters, digits, - and _');
  out.autoStartWorkManager = c.autoStartWorkManager !== false;
  return out;
}
function applyHotkey(next) {
  if (next === config.hotkey) return;
  const old = config.hotkey;
  if (old) globalShortcut.unregister(old);
  let ok = true;
  try { ok = !next || globalShortcut.register(next, () => setPower(!store.state.on)); } catch { ok = false; }
  if (!ok) {
    if (old) { try { globalShortcut.register(old, () => setPower(!store.state.on)); } catch { /* keep going */ } }
    throw new Error(`Hotkey ${next} is not valid or is already taken`);
  }
}
// ---------- services: the repos the Work Manager works in. Written to <data dir>/services.json, which the Work Manager
// merges over config.yaml's `repos:` and re-reads every tick (see server/src/services.rs). ----------
const SERVICE_NAME = /^[A-Za-z0-9][\w.\-]{0,79}$/;
const SERVICE_KINDS = ['backend', 'ui'];
const servicesFile = () => (workManager ? path.join(workManager.dir, 'services.json') : null);
function readOverrides() {
  try {
    const j = JSON.parse(fs.readFileSync(servicesFile(), 'utf8'));
    return j && j.services && typeof j.services === 'object' && !Array.isArray(j.services) ? j.services : {};
  } catch { return {}; }
}
const isGit = (p) => { try { return !!p && fs.existsSync(path.join(p, '.git')); } catch { return false; } };
function serviceRows() {
  const d = details(workManager), ov = readOverrides();
  const base = new Map(((d && d.services) || []).filter((s) => s.yaml).map((s) => [s.name, s.yaml]));
  return [...new Set([...base.keys(), ...Object.keys(ov)])].sort((a, b) => a.localeCompare(b)).map((name) => {
    const y = base.get(name) || null, o = ov[name] && typeof ov[name] === 'object' ? ov[name] : {};
    const row = { name, kind: String(o.kind ?? y?.kind ?? 'backend'), path: String(o.path ?? y?.path ?? ''), enabled: o.enabled !== false,
      yaml: y, source: y ? (Object.keys(o).length ? 'config.yaml+settings' : 'config.yaml') : 'settings' };
    row.problem = !SERVICE_NAME.test(name) ? 'name may only use letters, digits, . _ -' : !SERVICE_KINDS.includes(row.kind) ? 'kind must be backend or ui'
      : !row.path ? 'no path set' : row.source !== 'config.yaml' && !isGit(row.path) ? 'path is not a git work tree' : '';
    return row;
  });
}
ipcMain.handle('services:pick', async (e) => {
  if (!fromSettings(e)) return null;
  const r = await dialog.showOpenDialog({ title: 'Pick the service folder (a git repo)', properties: ['openDirectory'] });
  if (r.canceled || !r.filePaths[0]) return null;
  const dir = r.filePaths[0];
  return { path: dir, name: path.basename(dir).replace(/[^\w.\-]/g, '_').slice(0, 80), kind: guessKind(dir), git: isGit(dir) };
});
ipcMain.handle('services:save', (e, rows) => {
  if (!fromSettings(e) || !workManager) return { ok: false, error: 'the app is not linked to a Work Manager' };
  try {
    if (!Array.isArray(rows) || rows.length > 200) throw new Error('invalid list');
    const base = new Map(serviceRows().filter((r) => r.yaml).map((r) => [r.name, r.yaml])), out = {}, seen = new Set();
    for (const r of rows) {
      const name = String(r?.name ?? '').trim(), kind = String(r?.kind ?? ''), p = String(r?.path ?? '').trim();
      if (!SERVICE_NAME.test(name)) throw new Error(`"${name}" is not a valid service name (letters, digits, . _ -)`);
      if (seen.has(name.toLowerCase())) throw new Error(`"${name}" is listed twice`);
      seen.add(name.toLowerCase());
      if (!SERVICE_KINDS.includes(kind)) throw new Error(`${name}: kind must be backend or ui`);
      if (!p || p.length > 500) throw new Error(`${name}: path is required`);
      const y = base.get(name), enabled = r.enabled !== false;
      if (y) {   // a config.yaml service: store only what differs from it
        const o = {};
        if (kind !== y.kind) o.kind = kind;
        if (p !== y.path) o.path = p;
        if (!enabled) o.enabled = false;
        if (Object.keys(o).length) out[name] = o;
      } else out[name] = { kind, path: p, enabled };
    }
    const file = servicesFile(), tmp = file + '.tmp';
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(tmp, JSON.stringify({ version: 1, services: out }, null, 2));
    fs.renameSync(tmp, file);
    pushSettings();
    return { ok: true, skipped: serviceRows().filter((r) => r.enabled && r.problem && r.source !== 'config.yaml').map((r) => `${r.name}: ${r.problem}`) };
  } catch (err) { return { ok: false, error: err.message }; }
});

ipcMain.handle('wm:save', (e, values) => {
  if (!fromSettings(e)) return { ok: false, error: 'not allowed' };
  try {
    const before = JSON.stringify(wmConfig.read());
    wmConfig.save(values);
    pushSettings();
    return { ok: true, changed: before !== JSON.stringify(wmConfig.read()), restartApp: (config.eventsFile || path.join(wmConfig.dataDir(), 'events.jsonl')) !== eventsFile };
  } catch (err) { return { ok: false, error: err.message }; }
});
// The token only ever travels renderer -> here -> PowerShell's stdin. It is never stored in a file or sent back.
ipcMain.handle('wm:pat', async (e, token) => {
  if (!fromSettings(e)) return { ok: false, error: 'not allowed' };
  try { if (token === null) await azure.clearPat(); else await azure.setPat(token); pushSettings(); return { ok: true }; }
  catch (err) { return { ok: false, error: err.message }; }
});
for (const action of ['start', 'stop', 'restart']) {
  ipcMain.handle(`wm:${action}`, async (e) => {
    if (!fromSettings(e)) return { ok: false, message: 'not allowed' };
    const r = await runner[action]();
    pushSettings();
    return r;
  });
}
ipcMain.handle('az:login', (e) => { if (fromSettings(e)) azure.azLogin(); return !!fromSettings(e); });
ipcMain.handle('az:status', (e) => (fromSettings(e) ? azure.azStatus() : null));
ipcMain.handle('ui:get', (e) => (fromStatus(e) ? uiPrefs() : null));
ipcMain.handle('ui:set', (e, key, value) => {
  if (!fromStatus(e)) return false;
  const ok = (key === 'theme' && THEME_IDS.includes(value)) || (key === 'view' && ['focus', 'collage'].includes(value))
    || (key === 'service' && ['work', 'music'].includes(value)) || (key === 'position' && ['left', 'right'].includes(value))
    || (key === 'workWidth' && Number.isInteger(value) && value >= 35 && value <= 65 && value % 5 === 0);
  if (!ok) return false;
  setPref(key, value);
  if (key === 'theme') paintWindows();
  return true;
});
ipcMain.handle('settings:folder', async (e, title) => {
  if (!fromSettings(e)) return null;
  const r = await dialog.showOpenDialog({ title: String(title || 'Pick a folder').slice(0, 80), properties: ['openDirectory', 'createDirectory'] });
  return r.canceled || !r.filePaths[0] ? null : r.filePaths[0];
});
// Git repos inside a folder the user points at (the folder itself, or up to two levels down).
function findRepos(root, limit = 100) {
  const out = [], walk = (dir, depth) => {
    if (out.length >= limit) return;
    if (isGit(dir)) { out.push(dir); return; }
    if (depth === 0) return;
    let names = []; try { names = fs.readdirSync(dir, { withFileTypes: true }).filter((d) => d.isDirectory() && !/^(\.|node_modules$)/.test(d.name)).map((d) => d.name); } catch { return; }
    for (const n of names.sort((a, b) => a.localeCompare(b))) walk(path.join(dir, n), depth - 1);
  };
  walk(root, 2);
  return out;
}
const guessKind = (dir) => {
  let names = []; try { names = fs.readdirSync(dir); } catch { /* unreadable: guess backend */ }
  return names.includes('package.json') && !names.some((n) => /\.(sln|csproj)$/i.test(n)) ? 'ui' : 'backend';
};
ipcMain.handle('repos:scan', async (e) => {
  if (!fromSettings(e)) return null;
  const r = await dialog.showOpenDialog({ title: 'Pick the folder that holds your repos', properties: ['openDirectory'] });
  if (r.canceled || !r.filePaths[0]) return null;
  const root = r.filePaths[0];
  return { folder: root, repos: findRepos(root).map((dir) => ({ name: path.basename(dir).replace(/[^\w.\-]/g, '_').slice(0, 80), path: dir, kind: guessKind(dir) })) };
});

ipcMain.handle('settings:get', async (e) => {
  if (!fromSettings(e)) return null;
  const prog = await runner.program();
  const d = details(workManager);
  return {
    config: publicConfig(), configFile: config.file, prefs: prefs(),
    workManager: d ? { ...d, companionOn: !!store.state.on } : null,
    music: { tracks: library.tracks(), state: musicState },
    wmRun: { program: prog ? prog.version : null, running: runner.running() },
    wmConfig: { values: wmConfig.read(), missing: wmConfig.missing(azure.cachedPatSet()), patSet: !!azure.cachedPatSet(), file: wmConfig.file, dataDir: wmConfig.dataDir(), eventsFile },
    services: { linked: !!workManager, file: servicesFile(), note: d?.servicesNote || '', rows: workManager ? serviceRows() : [] },
  };
});
ipcMain.handle('settings:save', (e, c) => {
  if (!fromSettings(e)) return { ok: false, error: 'not allowed' };
  try {
    const v = validate(c || {});
    applyHotkey(v.hotkey);
    let disk = {};
    try { disk = JSON.parse(fs.readFileSync(config.file, 'utf8')); } catch { /* new file */ }
    const restart = ['port', 'eventsFile'].filter((k) => String(config[k] ?? '') !== String(v[k]));
    fs.writeFileSync(config.file, JSON.stringify({ ...disk, ...v }, null, 2));
    Object.assign(config, v);
    send('config', prefs());
    buildTray();
    return { ok: true, restart };
  } catch (err) { return { ok: false, error: err.message }; }
});
ipcMain.handle('settings:pref', (e, key, value) => {
  if (!fromSettings(e)) return false;
  if (key === 'size' && [0.7, 1, 1.35].includes(value)) setPref('size', value);
  else if (key === 'roam' && ['floor', 'anywhere', 'follow', 'stay'].includes(value)) setPref('roam', value);
  else if (key === 'volume' && typeof value === 'number' && value >= 0 && value <= 1) setPref('volume', value);
  else return false;
  return true;
});
ipcMain.handle('workManager:get', (e) => {
  if (!fromStatus(e)) return null;
  const d = details(workManager);
  const missing = wmConfig.missing(azure.cachedPatSet());
  return d ? { ...d, companionOn: !!store.state.on, configured: missing.length === 0, missing } : null;
});
ipcMain.handle('workManager:pollminutes', (e, m) => (fromStatus(e) && workManager ? workManager.setPollMinutes(m) : false));
ipcMain.handle('workManager:pollnow', (e) => { if (fromStatus(e) && workManager) workManager.pollNow(); });
ipcMain.handle('workManager:companion', (e, on) => { if (fromStatus(e) && typeof on === 'boolean') setPower(on); });
// Open the Azure DevOps board / a work item in the browser. Only https links to Azure DevOps are allowed.
ipcMain.handle('workManager:open', (e, url) => {
  if (!fromStatus(e) || typeof url !== 'string') return false;
  try {
    const u = new URL(url);
    if (u.protocol !== 'https:' || !/(^|\.)(dev\.azure\.com|visualstudio\.com)$/.test(u.hostname)) return false;
    shell.openExternal(u.href); return true;
  } catch { return false; }
});
ipcMain.handle('workManager:set', (e, on) => { if (fromStatus(e) && workManager && typeof on === 'boolean') { workManager.setOn(on); buildTray(); } });
ipcMain.handle('workManager:mode', (e, mode) => { if (fromStatus(e) && workManager) workManager.setMode(mode); });
// Copy a card's Claude session id (or the command that resumes it). Nothing else may be put on the clipboard.
const COPYABLE = /^(claude --resume )?[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
ipcMain.handle('workManager:copy', (e, text) => {
  if (!fromStatus(e) || typeof text !== 'string' || !COPYABLE.test(text)) return false;
  clipboard.writeText(text);
  return true;
});
ipcMain.handle('workManager:act', (e, number, kind) => { if (fromStatus(e) && workManager) workManager.act(number, kind); });
ipcMain.handle('workManager:approve', (e, number, on) => { if (fromStatus(e) && workManager) workManager.approve(number, on !== false); });
ipcMain.handle('workManager:answer', (e, number, text) => (fromStatus(e) && workManager ? workManager.answer(number, text) : false));

// ---------- music (the user's own files) ----------
const sendMusicList = () => { send('music-list', library.tracks()); pushSettings(); pushStatus(); };
function musicCommand(action, id) {
  if (!store.state.on) { if (!['play', 'toggle', 'play-id'].includes(action)) return; setPower(true); }
  send('music', { action, id });
}
function buildTray() {
  if (!tray) {
    tray = new Tray(nativeImage.createFromPath(path.join(__dirname, 'assets', 'tray.png')));
    tray.on('click', () => setPower(!store.state.on));
  }
  tray.setToolTip(`${config.name} (${store.state.on ? 'on' : 'off'})`);
  tray.setContextMenu(Menu.buildFromTemplate(template()));
}

function createWindow() {
  const area = screen.getPrimaryDisplay().workArea;
  win = new BrowserWindow({
    ...area, show: false, frame: false, transparent: true, resizable: false, movable: false,
    skipTaskbar: true, hasShadow: false, fullscreenable: false,
    webPreferences: { preload: path.join(__dirname, 'preload.js'), contextIsolation: true, nodeIntegration: false, sandbox: true },
  });
  win.setAlwaysOnTop(true, 'screen-saver');
  win.setIgnoreMouseEvents(true);
  win.webContents.on('will-navigate', (e) => e.preventDefault());
  win.webContents.setWindowOpenHandler(() => ({ action: 'deny' }));
  win.loadFile(path.join(__dirname, 'renderer', 'index.html'));
  screen.on('display-metrics-changed', () => { if (!win.isDestroyed()) win.setBounds(screen.getPrimaryDisplay().workArea); });
}

const fromWindow = (e) => e.sender === win.webContents;
ipcMain.handle('ready', (e) => {
  if (!fromWindow(e)) return;
  rendererReady = true;
  send('config', prefs());
  setPower(store.state.on);
});
ipcMain.handle('ask', (e, payload) => (fromWindow(e) ? brain.ask(payload, config) : null));
ipcMain.on('interactive', (e, v) => { if (fromWindow(e)) win.setIgnoreMouseEvents(!v); });
ipcMain.on('focus', (e) => { if (fromWindow(e)) { win.setIgnoreMouseEvents(false); win.focus(); } });
ipcMain.on('menu', (e) => { if (fromWindow(e)) Menu.buildFromTemplate(template()).popup({ window: win }); });
ipcMain.on('read', (e) => { if (fromWindow(e)) store.markRead(); });
ipcMain.handle('music:list', (e) => (fromWindow(e) ? library.tracks() : []));
// Web search results wait here under a random id, so the window can only add what a search really returned.
const found = new Map();
ipcMain.handle('music:get', (e) => (fromStatus(e) ? { tracks: library.tracks(), state: musicState, volume: store.state.volume ?? 0.7, youtubeSet: !!(config.youtubeApiKey || process.env.YOUTUBE_API_KEY) } : null));
ipcMain.handle('music:setvolume', (e, v) => { if (fromStatus(e) && typeof v === 'number' && v >= 0 && v <= 1) setPref('volume', v); });
ipcMain.handle('music:languages', (e) => (fromStatus(e) ? webmusic.languageList() : []));
ipcMain.handle('music:search', async (e, source, query, language) => {
  if (!fromStatus(e)) return { ok: false, error: 'not allowed' };
  try {
    const lang = typeof language === 'string' ? language : '';
    let results = source === 'youtube' ? ytcache.get(query, lang) : null, cached = !!results;   // cache first: no quota used for a repeat search
    if (!results) {
      results = await webmusic.search(source, query, { youtubeKey: config.youtubeApiKey || process.env.YOUTUBE_API_KEY || '', language: lang });
      if (source === 'youtube') ytcache.set(query, lang, results);
    }
    found.clear();
    return { ok: true, cached, results: results.map((r) => { const rid = crypto.randomUUID(); found.set(rid, r); return { rid, title: r.title, artist: r.artist, source: r.source, duration: r.duration || 0 }; }) };
  } catch (err) { return { ok: false, error: err.message }; }
});
ipcMain.handle('music:add', (e, rid, play) => {
  if (!fromStatus(e)) return { ok: false, error: 'not allowed' };
  const r = found.get(rid);
  if (!r) return { ok: false, error: 'That result expired. Search again.' };
  try {
    const id = library.add(r);
    sendMusicList();
    if (play) musicCommand('play-id', id); else if (library.tracks().length === 1) musicCommand('play');
    return { ok: true, id };
  } catch (err) { return { ok: false, error: err.message }; }
});
ipcMain.on('music:state', (e, s) => {
  if (!fromWindow(e) || !s) return;
  musicState = { playing: !!s.playing, title: String(s.title || '').slice(0, 200), count: Number(s.count) || 0 };
  buildTray();
  pushSettings();
  pushStatus();
});
ipcMain.handle('music:remove', (e, id) => { if (fromStatus(e)) { library.remove(Number(id)); sendMusicList(); } });
ipcMain.handle('music:clear', (e) => { if (fromStatus(e)) { library.clear(); sendMusicList(); } });
ipcMain.handle('music:play', (e, id) => { if (fromStatus(e)) musicCommand('play-id', Number(id)); });
ipcMain.handle('music:cmd', (e, action) => { if (fromStatus(e) && ['toggle', 'prev', 'next'].includes(action)) musicCommand(action); });
ipcMain.on('music:volume', (e, v) => { if (fromWindow(e) && typeof v === 'number' && v >= 0 && v <= 1) setPref('volume', v); });

if (!app.requestSingleInstanceLock()) {
  app.quit();
} else {
  app.whenReady().then(() => {
    config = loadConfig();
    store = createStore(path.join(app.getPath('userData'), 'state.json'));
    if (config.startState === 'on') store.state.on = true;
    if (config.startState === 'off') store.state.on = false;
    library = createLibrary(path.join(app.getPath('userData'), 'music.txt'), store);
    ytcache = createYtCache(path.join(app.getPath('userData'), 'youtube-cache.json'));
    protocol.handle('mimi-music', async (req) => {
      const url = webmusic.safeStreamUrl(library.urlOf(Number(new URL(req.url).pathname.slice(1))));
      if (!url) return new Response('not found', { status: 404 });
      try {
        const range = req.headers.get('range');
        // A stream host may redirect. Electron's manual-redirect mode does not
        // give us the Location header, so follow it and refuse to pass anything on if it ended up somewhere unsafe.
        const res = await net.fetch(url, range ? { headers: { range } } : undefined);
        if (!webmusic.safeStreamUrl(res.url || url)) { try { await res.body?.cancel(); } catch { /* closing anyway */ } return new Response('blocked redirect', { status: 502 }); }
        const headers = Object.fromEntries(res.headers);
        headers['access-control-allow-origin'] = '*';   // lets the page's analyser read the audio for the dance
        return new Response(res.body, { status: res.status, headers });
      } catch { return new Response('unreachable', { status: 502 }); }
    });
    wmConfig = createWorkManagerConfig(app.getPath('userData'));
    azure = createAzure(require('./work-manager-config').PAT_VAR);
    // the native Work Manager ships in the app; it is copied to a stable folder and run from there
    const local = process.env.LOCALAPPDATA || path.join(require('os').homedir(), 'AppData', 'Local');
    runner = createRunner({
      sourceDir: app.isPackaged ? process.resourcesPath : path.join(__dirname, '..'),
      programDir: path.join(local, 'Mimi', 'program'),
      dataDir: () => wmConfig.dataDir(), userDir: app.getPath('userData'),
    });
    azure.patStatus().then(() => {
      pushSettings();
      if (config.autoStartWorkManager !== false && !wmConfig.missing(azure.cachedPatSet()).length && !runner.running()) runner.start().then(pushSettings);
    });
    // the companion and the Work Manager meet in the Work Manager's data folder, so no path has to be typed in
    eventsFile = config.eventsFile || path.join(wmConfig.dataDir(), 'events.jsonl');
    workManager = createWorkManager(eventsFile);
    createWindow();
    buildTray();
    if (workManager) {   // keeps the tray's countdown fresh (the pet's menu is built on open)
      const t = setInterval(() => { if (tray && !tray.isDestroyed()) buildTray(); }, 15000);
      app.on('before-quit', () => { clearInterval(t); clearInterval(cursorTimer); });
    }
    if (config.hotkey && !globalShortcut.register(config.hotkey, () => setPower(!store.state.on))) {
      console.error(`Hotkey ${config.hotkey} is already taken.`);
    }
    createServer({
      port: config.port,
      onAlert,
      onPower: setPower,
      onQuit: () => app.quit(),
      onMusic: musicCommand,
      status: () => ({ on: store.state.on, unread: store.pending().length, music: musicState }),
    });
    require('./watch').watchEvents(eventsFile, onAlert);
  });
  app.on('will-quit', () => globalShortcut.unregisterAll());
  app.on('window-all-closed', () => app.quit());
}
