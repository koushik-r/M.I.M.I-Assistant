/* The Programmer tab (Developer mode only): questions, a code box, compile & run against fixed tests, unlocking the next level.
   The questions, hidden tests and progress all live in the Rust side (code.rs); this page only draws them. */
(() => {
  const $ = (id) => document.getElementById(id);
  const api = window.programmer;
  if (!api) return;
  const LANGS = { python: 'Python' };
  let data = null, level = 0, lang = localStorage.getItem('prog:lang') || 'python', running = false;

  const el = (tag, cls, text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text !== undefined) e.textContent = text; return e; };
  const key = (q) => `prog:code:${q.id}:${lang}`;
  const cur = () => data && data.problems[level];

  /* ---------- syntax help: one cheat sheet per language, in the order the levels teach things ---------- */
  /* Syntax only: how to say things, never how to solve a level. */
  const DOCS = {
    python: [
      ['Read input', 'x = int(input())\na, b = map(int, input().split())\ntext = input()'],
      ['Print', 'print(value)\nprint(a, b)        # a space between'],
      ['Variables & operators', 'x = 5\n+  -  *  //  %  **\n==  !=  <  <=  >  >=\nand   or   not'],
      ['If', 'if cond:\n    ...\nelif cond:\n    ...\nelse:\n    ...'],
      ['Loops', 'for i in range(start, stop):   # stop is excluded\nwhile cond:\nfor item in collection:\nbreak   continue'],
      ['Strings', 'len(s)    s[i]    s[a:b]\nc in s    s.split()    s.lower()'],
      ['Lists', 'a = []         a.append(v)\na[i]           len(a)'],
      ['Sets', 's = set()      s.add(v)\nv in s         len(s)'],
      ['Dictionaries', 'd = {}          d[key] = v\nkey in d       d.get(key, default)\nd.keys()       d.items()'],
      ['Functions & more', 'def name(p):\n    return p\n\nsorted(x)   min(x)   max(x)   sum(x)'],
    ],
  };
  const CLASS_NOTE = { python: '' };

  function renderDocs() {
    $('codeDocsTitle').textContent = `${LANGS[lang]} syntax`;
    const body = $('codeDocsBody'); body.textContent = '';
    if (CLASS_NOTE[lang]) body.appendChild(el('p', 'tiny', CLASS_NOTE[lang]));
    for (const [h, code] of DOCS[lang]) { body.appendChild(el('h4', '', h)); body.appendChild(el('pre', 'code-snip', code)); }
  }
  $('codeDocsBtn').onclick = () => { renderDocs(); $('codeDocs').hidden = !$('codeDocs').hidden; };
  $('codeDocsClose').onclick = () => { $('codeDocs').hidden = true; };

  /* ---------- levels ---------- */
  const isDone = (q, l) => q.done.includes(l);
  const complete = (q) => ['python'].every((l) => isDone(q, l));

  function drawLevels() {
    const box = $('codeLevels'); box.textContent = '';
    box.appendChild(el('h3', '', 'Levels'));
    const total = data.problems.length, finished = data.problems.filter(complete).length;
    box.appendChild(el('div', 'tiny', `${finished} of ${total} complete`));
    data.problems.forEach((q, i) => {
      const b = el('button', 'code-level' + (i === level ? ' sel' : '') + (q.locked ? ' locked' : ''));
      b.appendChild(el('span', 'num', q.locked ? '🔒' : String(q.level)));
      const t = el('span', 'lt'); t.appendChild(el('b', '', q.title));
      const dots = el('span', 'dots');
      for (const l of ['python']) dots.appendChild(el('i', isDone(q, l) ? 'on' : '', 'Py'));
      t.appendChild(dots); b.appendChild(t);
      b.onclick = () => { if (q.locked) { banner('That level unlocks when the one before it passes in Python.', 'warn'); return; } save(); level = i; draw(); };
      box.appendChild(b);
    });
  }

  function banner(text, tone) {
    const b = $('codeBanner'); b.textContent = text || ''; b.hidden = !text; b.className = 'code-banner ' + (tone || '');
  }

  function draw() {
    const q = cur(); if (!q) return;
    drawLevels();
    $('codeTitle').textContent = `Level ${q.level}: ${q.title}`;
    $('codeTopic').textContent = q.topic;
    for (const b of $('codeLangs').querySelectorAll('button')) {
      b.classList.toggle('active', b.dataset.lang === lang);
      b.textContent = LANGS[b.dataset.lang] + (isDone(q, b.dataset.lang) ? ' ✓' : '');
    }
    const s = $('codeStatement'); s.textContent = '';
    s.appendChild(el('p', '', q.statement));
    s.appendChild(el('h4', '', 'Input')); s.appendChild(el('p', '', q.input));
    s.appendChild(el('h4', '', 'Output')); s.appendChild(el('p', '', q.output));
    s.appendChild(el('h4', '', 'Examples'));
    const ex = el('div', 'code-examples');
    q.samples.forEach((t, i) => {
      const c = el('div', 'code-ex'); c.appendChild(el('div', 'tiny', `Example ${i + 1}: input`)); c.appendChild(el('pre', 'code-snip', t.in.replace(/\n$/, '') || '(empty line)'));
      c.appendChild(el('div', 'tiny', 'Output')); c.appendChild(el('pre', 'code-snip', t.out || '(empty line)')); ex.appendChild(c);
    });
    s.appendChild(ex);
    s.appendChild(el('p', 'tiny', `${q.tests} tests will run: the ${q.samples.length} example${q.samples.length > 1 ? 's' : ''} above plus ${q.tests - q.samples.length} hidden ones with edge cases (empty, zero, negative, huge). Write the general solution.`));
    const ed = $('codeEditor');
    ed.value = localStorage.getItem(key(q)) ?? (data.starters[lang] || '');
    const tool = data.tools[lang];
    $('codeToolNote').textContent = tool.ok ? tool.version : `${LANGS[lang]} is not installed. ${tool.hint}`;
    $('codeToolNote').className = 'tiny' + (tool.ok ? '' : ' bad');
    $('codeRun').disabled = running || !tool.ok;
    $('codeResult').textContent = '';
    if (!$('codeDocs').hidden) renderDocs();
  }

  function save() { const q = cur(); if (q && data) localStorage.setItem(key(q), $('codeEditor').value); }

  /* ---------- results ---------- */
  const LABEL = { pass: 'Passed', wrong: 'Wrong answer', error: 'Crashed', timeout: 'Too slow (5 s limit)' };
  function showResult(r) {
    const box = $('codeResult'); box.textContent = '';
    if (!r.ok) { box.appendChild(el('div', 'code-msg bad', r.error || 'Something went wrong.')); return; }
    if (!r.compiled) {
      box.appendChild(el('div', 'code-msg bad', 'Compile error'));
      box.appendChild(el('pre', 'code-snip err', r.compileError || '')); return;
    }
    const all = r.passed === r.total;
    box.appendChild(el('div', 'code-msg ' + (all ? 'good' : 'bad'), all ? `All ${r.total} tests passed` : `${r.passed} of ${r.total} tests passed`));
    const grid = el('div', 'code-tests');
    for (const t of r.rows) {
      const row = el('div', 'code-test ' + t.status);
      const head = el('div', 'ct-head');
      head.appendChild(el('b', '', `${t.hidden ? 'Hidden test' : 'Example'} ${t.n}`));
      head.appendChild(el('span', 'ct-s', LABEL[t.status] || t.status));
      head.appendChild(el('span', 'tiny', `${t.ms} ms`));
      row.appendChild(head);
      if (!t.hidden && t.status !== 'pass') {
        for (const [k, v] of [['Input', t.input], ['Expected', t.expected], ['Your output', t.actual]]) {
          row.appendChild(el('div', 'tiny', k)); row.appendChild(el('pre', 'code-snip', v === '' ? '(empty)' : v));
        }
      }
      if (t.stderr) row.appendChild(el('pre', 'code-snip err', t.stderr));
      if (t.hidden && t.status === 'wrong') row.appendChild(el('div', 'tiny', 'Hidden tests do not show their data. Think about the edge cases: zero, negatives, empty input, the biggest allowed values.'));
      grid.appendChild(row);
    }
    box.appendChild(grid);
  }

  async function run() {
    const q = cur(); if (!q || running) return;
    save(); running = true; banner('');
    $('codeRun').disabled = true; $('codeRun').textContent = 'Running…';
    $('codeResult').textContent = ''; $('codeResult').appendChild(el('div', 'code-msg', 'Working on it. It runs against every test, which can take a few seconds.'));
    let r;
    try { r = await api.run(q.id, lang, $('codeEditor').value); } catch (e) { r = { ok: false, error: String(e) }; }
    running = false; $('codeRun').textContent = '▶ Run tests';
    showResult(r);
    if (r.ok && r.done) {
      q.done = r.done;
      if (r.levelComplete) {
        const next = data.problems[level + 1];
        if (next) { next.locked = false; banner(`Level ${q.level} complete in Python. Level ${next.level} (${next.title}) is unlocked.`, 'good'); }
        else banner('Every level is complete in Python. Well done.', 'good');
      } else {
        const missing = ['python'].filter((l) => !isDone(q, l)).map((l) => LANGS[l]);
        banner(`${LANGS[lang]} passed. To unlock the next level, also solve it in ${missing.join(' and ')}.`, 'good');
      }
      drawLevels(); summary();
      for (const b of $('codeLangs').querySelectorAll('button')) b.textContent = LANGS[b.dataset.lang] + (isDone(q, b.dataset.lang) ? ' ✓' : '');
    }
    $('codeRun').disabled = running || !data.tools[lang].ok;
  }

  /* ---------- wiring ---------- */
  $('codeRun').onclick = run;
  let resetArmed = 0;
  $('codeReset').onclick = () => {   // two clicks: the first one only asks
    const q = cur(); if (!q) return;
    if (!resetArmed) { $('codeReset').textContent = 'Click again to confirm'; resetArmed = setTimeout(() => { resetArmed = 0; $('codeReset').textContent = 'Reset'; }, 3000); return; }
    clearTimeout(resetArmed); resetArmed = 0; $('codeReset').textContent = 'Reset'; localStorage.removeItem(key(q)); draw();
  };
  $('codeLangs').onclick = (e) => {
    const b = e.target.closest('button[data-lang]'); if (!b || b.dataset.lang === lang) return;
    save(); lang = b.dataset.lang; localStorage.setItem('prog:lang', lang); banner(''); draw();
  };
  $('codeEditor').addEventListener('input', save);
  $('codeEditor').addEventListener('keydown', (e) => {   // Tab indents instead of leaving the box; Ctrl+Enter runs
    if (e.key === 'Tab') {
      e.preventDefault(); const t = e.target, s = t.selectionStart;
      t.setRangeText('    ', s, t.selectionEnd, 'end');
      save();
    } else if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) { e.preventDefault(); run(); }
  });

  let drawn = false;
  const summary = () => {
    if (!data) return;
    const done = data.problems.filter(complete).length, next = data.problems.find((q) => !q.locked && !complete(q));
    $('c_codeNow').textContent = next ? `${done} of ${data.problems.length} levels complete. Next: level ${next.level}, ${next.title}.` : `All ${data.problems.length} levels complete.`;
  };
  let pending = null;
  const load = () => data ? Promise.resolve() : (pending ||= api.info().then((d) => { data = d; }, () => {}).finally(() => { pending = null; }));
  window.programmerCollage = async (on) => { if (!on) return; await load(); summary(); };
  window.programmerShow = async (on) => {
    if (!on || drawn) return;   // drawn once per session; progress updates arrive through run()
    await load();
    if (!data) { $('codeStatement').textContent = 'The Programmer tab is only available in Developer mode.'; return; }
    level = Math.max(0, data.problems.findIndex((q) => !q.locked && !complete(q)));
    if (level < 0 || data.problems[level] === undefined) level = 0;
    if (!['python'].includes(lang)) lang = 'python';
    draw(); drawn = true;
  };
})();
