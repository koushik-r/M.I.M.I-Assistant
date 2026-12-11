(() => {
  // Keep casual poking out of the pages: no right-click menu (except to paste in text boxes), no F12 / inspect / view-source shortcuts.
  // The developer can still copy text normally. This is a speed bump; the real checks run in the Rust code.
  addEventListener('contextmenu', (e) => { if (!/^(INPUT|TEXTAREA)$/.test(e.target.tagName)) e.preventDefault(); });
  addEventListener('keydown', (e) => {
    const k = (e.key || '').toLowerCase();
    if (k === 'f12' || (e.ctrlKey && e.shiftKey && 'ijc'.includes(k)) || (e.ctrlKey && k === 'u')) e.preventDefault();
  }, true);
  const T = window.__TAURI__;
  if (!T) return;
  const { invoke } = T.core, { listen } = T.event;
  const on = (channel, fn) => { listen(channel, (e) => fn(e.payload)); };
  const call = (name, args) => () => invoke(name, args);

  window.companion = {
    on,
    ready: () => invoke('ready'),
    ask: (payload) => invoke('ask', { payload }),
    interactive: (v) => invoke('set_interactive', { on: !!v }),
    focus: () => invoke('focus_overlay'),
    menu: () => invoke('menu'),
    markRead: () => invoke('read'),
    openSettings: (tab) => invoke('settings_open', { tab }),
    music: {
      list: () => invoke('music_list'),
      state: (s) => invoke('music_state', { s }),
      volume: (v) => invoke('music_volume', { v }),
    },
    companion: { read: (id) => invoke('companion_read', { id }) },
  };
  window.companions = {
    list: () => invoke('companions_list'),
    import: (file) => file.arrayBuffer().then((buf) => invoke('companion_import', buf, { headers: { 'x-file-name': encodeURIComponent(file.name) } })),
    select: (id) => invoke('companion_select', { id }),
    remove: (id) => invoke('companion_remove', { id }),
    tune: (id, scale, offsetY) => invoke('companion_tune', { id, scale, offsetY }),
    on,
  };

  const music = {
    get: () => invoke('music_get'),
    languages: () => invoke('music_languages'),
    search: (source, query, language) => invoke('music_search', { source, query, language }),
    add: (rid, play) => invoke('music_add', { rid, play }),
    remove: (id) => invoke('music_remove', { id }),
    clear: () => invoke('music_clear'),
    play: (id) => invoke('music_play', { id }),
    ytView: (x, y, width, height, active, show, url) => invoke('yt_view', { x, y, width, height, active, show, url }),
    ytStatus: () => invoke('yt_status'),
    ytClose: () => invoke('yt_close'),
    cmd: (action) => invoke('music_cmd', { action }),
    volume: (v) => invoke('music_setvolume', { v }),
  };
  const setOn = (on) => invoke('work_manager_set', { on });
  const setMode = (mode) => invoke('work_manager_mode', { mode });
  const setPollMinutes = (m) => invoke('work_manager_pollminutes', { m });
  const setIdleMinutes = (m) => invoke('work_manager_idleminutes', { m });
  const graph = { get: () => invoke('graph_get'), save: (g) => invoke('graph_save', { g }), now: () => invoke('graph_now'), branches: (path) => invoke('repo_branches', { path }) };
  const setCompanion = (on) => invoke('work_manager_companion', { on });

  window.workManager = {
    get: call('work_manager_get'),
    setOn, setMode, setPollMinutes, setIdleMinutes, setCompanion, graph, music,
    copy: (text) => invoke('work_manager_copy', { text }),
    act: (number, kind) => invoke('work_manager_act', { number, kind }),
    pollNow: call('work_manager_pollnow'),
    open: (url) => invoke('work_manager_open', { url }),
    onRefresh: (fn) => { listen('refresh', () => fn()); },
    openSettings: (tab) => invoke('settings_open', { tab }),
    approve: (number, on) => invoke('work_manager_approve', { number, on }),
    answer: (number, text) => invoke('work_manager_answer', { number, text }),
  };

  window.settings = {
    close: call('settings_close'),
    get: call('settings_get'),
    save: (c) => invoke('settings_save', { c }),
    pref: (key, value) => invoke('settings_pref', { key, value }),
    onChange: (fn) => { listen('changed', () => fn()); },
    onOpen: (fn) => { listen('settings-open', (e) => fn(e.payload)); },
    onClose: (fn) => { listen('settings-close', () => fn()); },
    deleteData: (workData) => invoke('app_data_delete', { workData: !!workData }),
    update: { check: call('update_check'), install: call('update_install') },
    folder: (title) => invoke('settings_folder', { title }),
    session: { get: call('session_get'), signIn: (id, password) => invoke('sign_in', { id, password }), createAccount: (name, password) => invoke('create_account', { name, password }), signOut: () => invoke('sign_out'), saveUser: (name, password) => invoke('user_save', { name, password }) },
    net: { online: call('net_online') },
    lock: {
      status: call('lock_status'),
      unlock: (key) => invoke('lock_unlock', { key }),
      devGenerate: (id, password) => invoke('lock_dev_generate', { id, password }),
    },
    workManagerConfig: {
      save: (values) => invoke('wm_save', { values }),
      setPat: (token) => invoke('wm_pat', { token }),
      fetchStates: (types) => invoke('wm_states_fetch', { types }),
      fetchTypes: () => invoke('wm_types_fetch'),
      start: call('wm_start'), stop: call('wm_stop'), restart: call('wm_restart'),
      azLogin: call('az_login'), azStatus: call('az_status'),
    },
    services: {
      pick: call('services_pick'),
      scan: call('repos_scan'),
      save: (rows) => invoke('services_save', { rows }),
    },
    music: { languages: music.languages, search: music.search, add: music.add, remove: music.remove, clear: music.clear, play: music.play, cmd: music.cmd },
    workManager: { setOn, setMode, setPollMinutes, setIdleMinutes, setCompanion, graph },
  };

  window.programmer = {
    info: call('code_info'),
    run: (id, lang, code) => invoke('code_run', { id, lang, code }),
  };

  window.uiPrefs = {
    get: call('ui_get'),
    set: (key, value) => invoke('ui_set', { key, value }),
    onChange: (fn) => { listen('ui', (e) => fn(e.payload)); },
  };
})();
