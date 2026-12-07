// Optional: follow a JSON-lines events file that your Work Manager appends to. Read-only.
const fs = require('fs');
const { clean } = require('./server');

function watchEvents(file, onAlert, interval = 2000) {
  let offset = 0;
  try { offset = fs.statSync(file).size; } catch { /* not created yet */ }
  return setInterval(() => {
    let fd;
    try {
      const size = fs.statSync(file).size;
      if (size < offset) offset = 0;            // rotated
      if (size === offset) return;
      const buf = Buffer.alloc(Math.min(size - offset, 1 << 20));
      fd = fs.openSync(file, 'r');
      fs.readSync(fd, buf, 0, buf.length, offset);
      const end = buf.lastIndexOf(10);          // only whole lines
      if (end < 0) return;
      offset += end + 1;
      for (const line of buf.subarray(0, end).toString('utf8').split('\n')) {
        try { const a = clean(JSON.parse(line.replace(/^﻿/, ''))); if (a) onAlert(a); } catch { /* skip bad line */ }
      }
    } catch { /* file missing or locked, try again */ }
    finally { if (fd !== undefined) fs.closeSync(fd); }
  }, interval);
}

module.exports = { watchEvents };
