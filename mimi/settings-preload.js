const { contextBridge, ipcRenderer } = require('electron');

contextBridge.exposeInMainWorld('settings', {
  close: () => ipcRenderer.invoke('settings:close'),
  get: () => ipcRenderer.invoke('settings:get'),
  save: (config) => ipcRenderer.invoke('settings:save', config),
  pref: (key, value) => ipcRenderer.invoke('settings:pref', key, value),
  onChange: (fn) => ipcRenderer.on('changed', () => fn()),
  onTab: (fn) => ipcRenderer.on('tab', (_e, t) => fn(t)),
  folder: (title) => ipcRenderer.invoke('settings:folder', title),
  dispatcherConfig: {
    save: (values) => ipcRenderer.invoke('disp:save', values),
    setPat: (token) => ipcRenderer.invoke('disp:pat', token),
    start: () => ipcRenderer.invoke('disp:start'),
    stop: () => ipcRenderer.invoke('disp:stop'),
    restart: () => ipcRenderer.invoke('disp:restart'),
    azLogin: () => ipcRenderer.invoke('az:login'),
    azStatus: () => ipcRenderer.invoke('az:status'),
  },
  services: {
    pick: () => ipcRenderer.invoke('services:pick'),
    scan: () => ipcRenderer.invoke('repos:scan'),
    save: (rows) => ipcRenderer.invoke('services:save', rows),
  },
  music: {
    languages: () => ipcRenderer.invoke('music:languages'),
    search: (source, query, language) => ipcRenderer.invoke('music:search', source, query, language),
    add: (rid, play) => ipcRenderer.invoke('music:add', rid, play),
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
// Theme and layout preferences (kept by the main process, shared by every window).
contextBridge.exposeInMainWorld('uiPrefs', {
  get: () => ipcRenderer.invoke('ui:get'),
  set: (key, value) => ipcRenderer.invoke('ui:set', key, value),
  onChange: (fn) => ipcRenderer.on('ui', (_e, p) => fn(p)),
});
