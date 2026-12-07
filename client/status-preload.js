const { contextBridge, ipcRenderer } = require('electron');
contextBridge.exposeInMainWorld('workManager', {
  get: () => ipcRenderer.invoke('workManager:get'),
  setOn: (on) => ipcRenderer.invoke('workManager:set', on),
  setMode: (mode) => ipcRenderer.invoke('workManager:mode', mode),
  copy: (text) => ipcRenderer.invoke('workManager:copy', text),
  act: (number, kind) => ipcRenderer.invoke('workManager:act', number, kind),
  setPollMinutes: (m) => ipcRenderer.invoke('workManager:pollminutes', m),
  pollNow: () => ipcRenderer.invoke('workManager:pollnow'),
  setCompanion: (on) => ipcRenderer.invoke('workManager:companion', on),
  open: (url) => ipcRenderer.invoke('workManager:open', url),
  onRefresh: (fn) => ipcRenderer.on('refresh', () => fn()),
  openSettings: (tab) => ipcRenderer.invoke('settings:open', tab),
  approve: (number, on) => ipcRenderer.invoke('workManager:approve', number, on),
  answer: (number, text) => ipcRenderer.invoke('workManager:answer', number, text),
  music: {
    get: () => ipcRenderer.invoke('music:get'),
    languages: () => ipcRenderer.invoke('music:languages'),
    search: (source, query, language) => ipcRenderer.invoke('music:search', source, query, language),
    add: (rid, play) => ipcRenderer.invoke('music:add', rid, play),
    remove: (id) => ipcRenderer.invoke('music:remove', id),
    clear: () => ipcRenderer.invoke('music:clear'),
    play: (id) => ipcRenderer.invoke('music:play', id),
    cmd: (action) => ipcRenderer.invoke('music:cmd', action),
    volume: (v) => ipcRenderer.invoke('music:setvolume', v),
  },
});
// Theme and layout preferences (kept by the main process, shared by every window).
contextBridge.exposeInMainWorld('uiPrefs', {
  get: () => ipcRenderer.invoke('ui:get'),
  set: (key, value) => ipcRenderer.invoke('ui:set', key, value),
  onChange: (fn) => ipcRenderer.on('ui', (_e, p) => fn(p)),
});
