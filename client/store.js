// Small state file: on/off, preferences and alerts you have not seen yet.
const fs = require('fs');

function createStore(file) {
  const state = { on: true, size: 1, roam: 'floor', unread: [], nextId: 1 };
  try { Object.assign(state, JSON.parse(fs.readFileSync(file, 'utf8'))); } catch { /* first run */ }
  const save = () => {
    try { fs.writeFileSync(file + '.tmp', JSON.stringify(state)); fs.renameSync(file + '.tmp', file); }
    catch (e) { console.error('Could not save state:', e.message); }
  };
  return {
    state,
    save,
    add(alert) {
      const item = { ...alert, id: state.nextId++ };
      state.unread.push(item);
      state.unread = state.unread.slice(-100);
      save();
      return item;
    },
    pending: () => state.unread.slice(),
    markRead() { state.unread = []; save(); },
  };
}

module.exports = { createStore };
