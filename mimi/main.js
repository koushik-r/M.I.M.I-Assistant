const { app, BrowserWindow, Tray, Menu, nativeImage, ipcMain, screen, powerMonitor, globalShortcut, clipboard, shell } = require('electron');
const fs = require('fs');
const path = require('path');
const brain = require('./brain');
const { createServer } = require('./server');
const { createStore } = require('./store');
const { createDispatcher, menuItem, details } = require('./dispatcher');

const defaults = require('./config.example.json');
let win, tray, config, store, dispatcher, cursorTimer, rendererReady = false;

function loadConfig() {
  const file = path.join(app.getPath('userData'), 'config.json');
  try {
    if (!fs.existsSync(file)) fs.writeFileSync(file, JSON.stringify(defaults, null, 2));
    return { ...defaults, ...JSON.parse(fs.readFileSync(file, 'utf8')), file };
  } catch (err) {
    console.error('Bad config.json, using defaults:', err.message);
    return { ...defaults, file };
  }
}

const send = (channel, data) => { if (rendererReady && !win.isDestroyed()) win.webContents.send(channel, data); };
const prefs = () => ({ name: config.name, size: store.state.size, roam: store.state.roam });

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
}

function template() {
  const roam = [['floor', 'Walk along the bottom'], ['anywhere', 'Roam the whole screen'], ['follow', 'Follow my mouse'], ['stay', 'Stay put']];
  const disp = dispatcher;
  return [
    { label: store.state.on ? 'Turn off' : 'Turn on', click: () => setPower(!store.state.on) },
    ...(disp ? [{ label: 'Dispatcher status…', click: openStatus }] : []),
    { type: 'separator' },
    { label: 'Throw a ball', click: () => command('ball') },
    { label: 'Give a cookie', click: () => command('cookie') },
    { label: 'Dance', click: () => command('dance') },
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
    width: 1180, height: 760, title: 'Dispatcher', autoHideMenuBar: true, backgroundColor: '#fffaf8',
    webPreferences: { preload: path.join(__dirname, 'status-preload.js'), contextIsolation: true, nodeIntegration: false, sandbox: true },
  });
  statusWin.setMenuBarVisibility(false);
  statusWin.webContents.on('will-navigate', (e) => e.preventDefault());
  statusWin.webContents.setWindowOpenHandler(() => ({ action: 'deny' }));
  statusWin.loadFile(path.join(__dirname, 'status.html'));
}
const fromStatus = (e) => statusWin && !statusWin.isDestroyed() && e.sender === statusWin.webContents;
ipcMain.handle('dispatcher:get', (e) => {
  if (!fromStatus(e)) return null;
  const d = details(dispatcher);
  return d ? { ...d, companionOn: !!store.state.on } : null;
});
ipcMain.handle('dispatcher:pollminutes', (e, m) => (fromStatus(e) && dispatcher ? dispatcher.setPollMinutes(m) : false));
ipcMain.handle('dispatcher:pollnow', (e) => { if (fromStatus(e) && dispatcher) dispatcher.pollNow(); });
ipcMain.handle('dispatcher:companion', (e, on) => { if (fromStatus(e) && typeof on === 'boolean') setPower(on); });
// Open the Azure DevOps board / a work item in the browser. Only https links to Azure DevOps are allowed.
ipcMain.handle('dispatcher:open', (e, url) => {
  if (!fromStatus(e) || typeof url !== 'string') return false;
  try {
    const u = new URL(url);
    if (u.protocol !== 'https:' || !/(^|\.)(dev\.azure\.com|visualstudio\.com)$/.test(u.hostname)) return false;
    shell.openExternal(u.href); return true;
  } catch { return false; }
});
ipcMain.handle('dispatcher:set', (e, on) => { if (fromStatus(e) && dispatcher && typeof on === 'boolean') { dispatcher.setOn(on); buildTray(); } });
ipcMain.handle('dispatcher:mode', (e, mode) => { if (fromStatus(e) && dispatcher) dispatcher.setMode(mode); });
// Copy a card's Claude session id (or the command that resumes it). Nothing else may be put on the clipboard.
const COPYABLE = /^(claude --resume )?[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
ipcMain.handle('dispatcher:copy', (e, text) => {
  if (!fromStatus(e) || typeof text !== 'string' || !COPYABLE.test(text)) return false;
  clipboard.writeText(text);
  return true;
});
ipcMain.handle('dispatcher:act', (e, number, kind) => { if (fromStatus(e) && dispatcher) dispatcher.act(number, kind); });
ipcMain.handle('dispatcher:approve', (e, number, on) => { if (fromStatus(e) && dispatcher) dispatcher.approve(number, on !== false); });
ipcMain.handle('dispatcher:answer', (e, number, text) => (fromStatus(e) && dispatcher ? dispatcher.answer(number, text) : false));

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

if (!app.requestSingleInstanceLock()) {
  app.quit();
} else {
  app.whenReady().then(() => {
    config = loadConfig();
    store = createStore(path.join(app.getPath('userData'), 'state.json'));
    if (config.startState === 'on') store.state.on = true;
    if (config.startState === 'off') store.state.on = false;
    dispatcher = createDispatcher(config.eventsFile);
    createWindow();
    buildTray();
    if (dispatcher) {   // keeps the tray's countdown fresh (the pet's menu is built on open)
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
      status: () => ({ on: store.state.on, unread: store.pending().length }),
    });
    if (config.eventsFile) require('./watch').watchEvents(config.eventsFile, onAlert);
  });
  app.on('will-quit', () => globalShortcut.unregisterAll());
  app.on('window-all-closed', () => app.quit());
}
