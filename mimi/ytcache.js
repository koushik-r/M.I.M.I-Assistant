// Cache-first search results for YouTube, so repeat searches cost no quota (the free key allows about 100 searches a day).
// Kept in a JSON file next to config.json. Entries expire after 7 days; the newest 200 are kept.
const fs = require('fs');
const TTL = 7 * 24 * 3600 * 1000, MAX = 200;

function createYtCache(file, now = () => Date.now()) {
  let data = {};
  try { data = JSON.parse(fs.readFileSync(file, 'utf8')) || {}; } catch { /* first run */ }
  const key = (q, lang) => `${String(q).trim().toLowerCase()}|${lang || ''}`;
  const save = () => {
    const keep = Object.entries(data).sort((a, b) => b[1].at - a[1].at).slice(0, MAX);
    data = Object.fromEntries(keep);
    try { fs.writeFileSync(file + '.tmp', JSON.stringify(data)); fs.renameSync(file + '.tmp', file); } catch (e) { console.error('Could not save search cache:', e.message); }
  };
  return {
    get(q, lang) { const e = data[key(q, lang)]; return e && now() - e.at < TTL ? e.results : null; },
    set(q, lang, results) { data[key(q, lang)] = { at: now(), results }; save(); },
  };
}
module.exports = { createYtCache };
