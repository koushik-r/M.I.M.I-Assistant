/* The Documentation page's Release notes come from CHANGELOG.md, so there is one place to write them. */
const fs = require('fs');
const path = require('path');

module.exports = function releaseNotesHtml() {
  let md = '';
  try { md = fs.readFileSync(path.join(__dirname, '..', 'CHANGELOG.md'), 'utf8'); } catch { return '<p>No release notes yet.</p>'; }
  const esc = (t) => t.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
  const inline = (t) => esc(t).replace(/\*\*(.+?)\*\*/g, '<b>$1</b>').replace(/`([^`]+)`/g, '<code>$1</code>');
  const out = [];
  let list = false, started = false, skip = false;
  const close = () => { if (list) { out.push('</ul>'); list = false; } };
  for (const raw of md.split('\n')) {
    const line = raw.trimEnd();                       // also drops a trailing \r
    if (line.startsWith('## ')) { close(); started = true; skip = /unreleased/i.test(line); if (!skip) out.push('<h4>' + inline(line.slice(3)) + '</h4>'); }
    else if (!started || skip) continue;                      // the file's own title and intro are for people reading the repo
    else if (line.startsWith('### ')) { close(); out.push('<p><b>' + inline(line.slice(4)) + '</b></p>'); }
    else if (line.startsWith('- ')) { if (!list) { out.push('<ul>'); list = true; } out.push('<li>' + inline(line.slice(2)) + '</li>'); }
    else if (line.trim()) { close(); out.push('<p>' + inline(line) + '</p>'); }
  }
  close();
  return out.join('\n') || '<p>No release notes yet.</p>';
};
