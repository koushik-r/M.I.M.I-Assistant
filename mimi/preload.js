const { contextBridge, ipcRenderer } = require('electron');

const CHANNELS = ['config', 'cursor', 'alert', 'command', 'power', 'music', 'music-list'];

contextBridge.exposeInMainWorld('companion', {
  on: (channel, fn) => { if (CHANNELS.includes(channel)) ipcRenderer.on(channel, (_e, data) => fn(data)); },
  ready: () => ipcRenderer.invoke('ready'),
  ask: (payload) => ipcRenderer.invoke('ask', payload),
  interactive: (value) => ipcRenderer.send('interactive', value),
  focus: () => ipcRenderer.send('focus'),
  menu: () => ipcRenderer.send('menu'),
  markRead: () => ipcRenderer.send('read'),
  openSettings: (tab) => ipcRenderer.invoke('settings:open', tab),
  music: {
    list: () => ipcRenderer.invoke('music:list'),
    add: (kind) => ipcRenderer.invoke('music:add', kind),
    state: (s) => ipcRenderer.send('music:state', s),
    volume: (v) => ipcRenderer.send('music:volume', v),
  },
});
