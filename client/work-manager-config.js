// The Work Manager's per-user settings (Settings > Work Manager), stored as %APPDATA%\Mimi\work-manager.json in the same
// shape as config.yaml so the Work Manager reads it directly.
// Secrets are never stored here: the PAT lives in the user's Windows environment (see azure.js).
const fs = require('fs');
const os = require('os');
const path = require('path');

const PAT_VAR = 'MIMI_ADO_PAT';
const DEFAULTS = {
  orgUrl: '', project: '', auth: 'pat', environmentField: 'Custom.AffectedEnvironment',
  workItemTypes: ['User Story', 'Story', 'Defect', 'Bug', 'Issue'],
  states: ['New', 'Dev Queue', 'Dev Doing', 'Dev Testing'],
  workStates: ['New', 'Dev Queue'],
  reposDir: '', dataDir: '', onBlock: 'continue', pollMinutes: 300, cardTimeout: 45,
};

const defaultDataDir = () => path.join(process.env.LOCALAPPDATA || path.join(os.homedir(), 'AppData', 'Local'), 'Mimi', 'data');

function list(v, what, { min = 1 } = {}) {
  const items = (Array.isArray(v) ? v : String(v ?? '').split(',')).map((x) => String(x).trim()).filter(Boolean);
  if (items.length < min) throw new Error(`${what}: enter at least one value`);
  if (items.length > 30 || items.some((x) => x.length > 60 || /[\u0000-\u001f]/.test(x))) throw new Error(`${what}: invalid list`);
  return items;
}
const intIn = (v, what, lo, hi) => { const n = Number(v); if (!Number.isInteger(n) || n < lo || n > hi) throw new Error(`${what} must be a whole number from ${lo} to ${hi}`); return n; };
const folder = (v, what) => {
  const s = String(v ?? '').trim();
  if (s && (s.length > 500 || !path.isAbsolute(s))) throw new Error(`${what} must be a full folder path`);
  return s;
};

function validate(v) {
  const out = {};
  out.orgUrl = String(v.orgUrl ?? '').trim().replace(/\/+$/, '');
  if (out.orgUrl && (out.orgUrl.length > 200 || !/^https:\/\/[^\s/]+(\/[^\s/]+)?$/i.test(out.orgUrl))) throw new Error('Organization URL must look like https://dev.azure.com/your-org');
  out.project = String(v.project ?? '').trim();
  if (out.project.length > 100 || /[\\/\u0000-\u001f]/.test(out.project)) throw new Error('Project name is not valid');
  if (!['pat', 'az'].includes(v.auth)) throw new Error('Sign-in must be a token or Azure sign-in');
  out.auth = v.auth;
  out.environmentField = String(v.environmentField ?? '').trim();
  if (out.environmentField && !/^[\w.\-]{1,100}$/.test(out.environmentField)) throw new Error('Environment field may only use letters, digits, . _ -');
  out.workItemTypes = list(v.workItemTypes, 'Work item types');
  out.states = list(v.states, 'Fetched states');
  out.workStates = list(v.workStates, 'Worked-on states');
  out.reposDir = folder(v.reposDir, 'Repos folder');
  out.dataDir = folder(v.dataDir, 'Data folder');
  if (!['continue', 'halt'].includes(v.onBlock)) throw new Error('When a card needs you must be continue or halt');
  out.onBlock = v.onBlock;
  out.pollMinutes = intIn(v.pollMinutes, 'Poll interval', 1, 1440);
  out.cardTimeout = intIn(v.cardTimeout, 'Card timeout', 1, 1440);
  return out;
}

const toFile = (c) => ({
  azure_devops: { org_url: c.orgUrl, project: c.project, auth: c.auth, pat_env_var: PAT_VAR, environment_field: c.environmentField,
    wiql: { work_item_types: c.workItemTypes, states: c.states, work_states: c.workStates } },
  paths: { data_dir: c.dataDir || defaultDataDir(), claude_project_dir: c.reposDir },
  queue: { on_block: c.onBlock, poll_interval_minutes: c.pollMinutes, card_timeout_minutes: c.cardTimeout },
});
const fromFile = (j) => {
  const a = j?.azure_devops || {}, w = a.wiql || {}, p = j?.paths || {}, q = j?.queue || {};
  const pick = (v, d) => (v === undefined || v === null || v === '' ? d : v);
  return {
    orgUrl: pick(a.org_url, DEFAULTS.orgUrl), project: pick(a.project, DEFAULTS.project), auth: a.auth === 'az' ? 'az' : 'pat',
    environmentField: pick(a.environment_field, DEFAULTS.environmentField),
    workItemTypes: pick(w.work_item_types, DEFAULTS.workItemTypes), states: pick(w.states, DEFAULTS.states), workStates: pick(w.work_states, DEFAULTS.workStates),
    reposDir: pick(p.claude_project_dir, ''), dataDir: pick(p.data_dir, ''),
    onBlock: q.on_block === 'halt' ? 'halt' : 'continue', pollMinutes: pick(q.poll_interval_minutes, DEFAULTS.pollMinutes), cardTimeout: pick(q.card_timeout_minutes, DEFAULTS.cardTimeout),
  };
};

function createWorkManagerConfig(userDir) {
  const file = path.join(userDir, 'work-manager.json');
  const oldFile = path.join(userDir, 'dispatcher.json');   // settings saved before the rename are still read
  const raw = () => {
    for (const f of [file, oldFile]) { try { return JSON.parse(fs.readFileSync(f, 'utf8')); } catch { /* try next */ } }
    return null;
  };
  return {
    file,
    read: () => fromFile(raw()),
    dataDir() { const d = fromFile(raw()).dataDir; return d || defaultDataDir(); },
    // What still has to be filled in before the Work Manager can run (patSet comes from the caller: it is not in the file).
    missing(patSet) {
      const c = fromFile(raw()), m = [];
      if (!c.orgUrl) m.push('Organization URL');
      if (!c.project) m.push('Project');
      if (!c.environmentField) m.push('Environment field');
      if (!c.reposDir) m.push('Repos folder');
      if (c.auth === 'pat' && !patSet) m.push('Personal access token');
      return m;
    },
    save(values) {
      const c = validate(values || {});
      const existing = raw() || {};
      const next = toFile(c);
      // keep anything in the file this window does not manage (e.g. paths.summary_file, claude.*)
      const merged = { ...existing, ...next, azure_devops: { ...(existing.azure_devops || {}), ...next.azure_devops, wiql: { ...(existing.azure_devops?.wiql || {}), ...next.azure_devops.wiql } },
        paths: { ...(existing.paths || {}), ...next.paths }, queue: { ...(existing.queue || {}), ...next.queue } };
      fs.mkdirSync(userDir, { recursive: true });
      const tmp = file + '.tmp';
      fs.writeFileSync(tmp, JSON.stringify(merged, null, 2));
      fs.renameSync(tmp, file);
      return c;
    },
  };
}

module.exports = { createWorkManagerConfig, validate, defaultDataDir, DEFAULTS, PAT_VAR };
