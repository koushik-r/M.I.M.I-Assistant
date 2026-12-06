const { contextBridge, ipcRenderer } = require('electron');
contextBridge.exposeInMainWorld('dispatcher', {
  get: () => ipcRenderer.invoke('dispatcher:get'),
  setOn: (on) => ipcRenderer.invoke('dispatcher:set', on),
  setMode: (mode) => ipcRenderer.invoke('dispatcher:mode', mode),
  copy: (text) => ipcRenderer.invoke('dispatcher:copy', text),
  act: (number, kind) => ipcRenderer.invoke('dispatcher:act', number, kind),
  setPollMinutes: (m) => ipcRenderer.invoke('dispatcher:pollminutes', m),
  pollNow: () => ipcRenderer.invoke('dispatcher:pollnow'),
  setCompanion: (on) => ipcRenderer.invoke('dispatcher:companion', on),
  open: (url) => ipcRenderer.invoke('dispatcher:open', url),
  onRefresh: (fn) => ipcRenderer.on('refresh', () => fn()),
  openSettings: (tab) => ipcRenderer.invoke('settings:open', tab),
  approve: (number, on) => ipcRenderer.invoke('dispatcher:approve', number, on),
  answer: (number, text) => ipcRenderer.invoke('dispatcher:answer', number, text),
});
