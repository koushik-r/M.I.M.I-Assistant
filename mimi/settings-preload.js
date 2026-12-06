const { contextBridge, ipcRenderer } = require('electron');

contextBridge.exposeInMainWorld('settings', {
  get: () => ipcRenderer.invoke('settings:get'),
  save: (config) => ipcRenderer.invoke('settings:save', config),
  pref: (key, value) => ipcRenderer.invoke('settings:pref', key, value),
  onChange: (fn) => ipcRenderer.on('changed', () => fn()),
  onTab: (fn) => ipcRenderer.on('tab', (_e, t) => fn(t)),
  services: {
    pick: () => ipcRenderer.invoke('services:pick'),
    save: (rows) => ipcRenderer.invoke('services:save', rows),
  },
  music: {
    add: (kind) => ipcRenderer.invoke('music:add', kind),
    remove: (id) => ipcRenderer.invoke('music:remove', id),
    clear: () => ipcRenderer.invoke('music:clear'),
    play: (id) => ipcRenderer.invoke('music:play', id),
    cmd: (action) => ipcRenderer.invoke('music:cmd', action),
  },
  dispatcher: {
    setOn: (on) => ipcRenderer.invoke('dispatcher:set', on),
    setMode: (mode) => ipcRenderer.invoke('dispatcher:mode', mode),
    setPollMinutes: (m) => ipcRenderer.invoke('dispatcher:pollminutes', m),
    setCompanion: (on) => ipcRenderer.invoke('dispatcher:companion', on),
  },
});
