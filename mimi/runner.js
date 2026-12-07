// Starts and stops the Python dispatcher loop so nobody has to run a command.
//  - The dispatcher's source ships inside the app (resources\dispatcher). It uses only Python's standard library, so all that
//    is needed on the machine is Python 3.9+ (the `py` launcher or python on PATH).
//  - The portable exe unpacks to a temporary folder that is deleted when Mimi closes, but the loop keeps running after Mimi
//    quits, so the source is first copied to a stable per-user folder and run from there.
//  - Settings come from %APPDATA%\Mimi\dispatcher.json and services.json; nothing is passed on the command line.
const cp = require('child_process');
const fs = require('fs');
const path = require('path');

const alive = (pid) => { if (!Number.isInteger(pid) || pid <= 0) return false; try { process.kill(pid, 0); return true; } catch (e) { return e.code === 'EPERM'; } };
const readPid = (f) => { try { return parseInt(fs.readFileSync(f, 'utf8').trim(), 10); } catch { return NaN; } };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// sourceDir: the folder that CONTAINS the `dispatcher` package. programDir: where it is run from (a copy, unless equal).
function createRunner({ sourceDir, programDir, dataDir, userDir, run = cp }) {
  let python;   // cached lookup

  const tryPython = (cmd, pre) => new Promise((resolve) => {
    run.execFile(cmd, [...pre, '--version'], { windowsHide: true, timeout: 8000 }, (err, stdout, stderr) => {
      const m = /Python (\d+)\.(\d+)\.(\d+)/.exec(String(stdout) + String(stderr));
      resolve(!err && m && (+m[1] > 3 || (+m[1] === 3 && +m[2] >= 9)) ? { cmd, pre, version: m[0] } : null);
    });
  });
  const findPython = async () => {
    if (python === undefined) python = (await tryPython('py', ['-3'])) || (await tryPython('python', [])) || null;
    return python;
  };

  // Copies dispatcher/*.py to the stable folder when they differ. Dev runs straight from the repo.
  function ensureProgram() {
    if (path.resolve(sourceDir) === path.resolve(programDir)) return;
    const from = path.join(sourceDir, 'dispatcher'), to = path.join(programDir, 'dispatcher');
    fs.mkdirSync(to, { recursive: true });
    for (const f of fs.readdirSync(from).filter((n) => n.endsWith('.py'))) {
      const a = fs.readFileSync(path.join(from, f));
      let same = false; try { same = a.equals(fs.readFileSync(path.join(to, f))); } catch { /* new file */ }
      if (!same) fs.writeFileSync(path.join(to, f), a);
    }
  }

  const running = () => alive(readPid(path.join(dataDir(), 'loop.pid')));

  return {
    python: findPython,
    running,
    async start() {
      if (running()) return { ok: true, message: 'The dispatcher is already running.' };
      const py = await findPython();
      if (!py) return { ok: false, message: 'Python 3.9 or newer was not found. Install it from python.org (tick "Add python.exe to PATH"), then try again.' };
      const data = dataDir();
      let errFd;
      try {
        ensureProgram();
        fs.mkdirSync(data, { recursive: true });
        const errFile = path.join(data, 'start.err');
        errFd = fs.openSync(errFile, 'w');
        const child = run.spawn(py.cmd, [...py.pre, '-m', 'dispatcher', 'run', '--loop'], {
          cwd: programDir, detached: true, windowsHide: true, stdio: ['ignore', 'ignore', errFd],
          env: { ...process.env, PYTHONDONTWRITEBYTECODE: '1', PYTHONIOENCODING: 'utf-8', MIMI_USER_DIR: userDir },
        });
        child.on('error', () => {});
        child.unref();
        for (let i = 0; i < 20; i++) {         // up to ~6 s for the loop to write its pid
          await sleep(300);
          if (running()) return { ok: true, message: 'The dispatcher started.' };
        }
        let why = ''; try { why = fs.readFileSync(errFile, 'utf8').trim().split('\n').slice(-3).join(' ').slice(0, 400); } catch { /* none */ }
        return { ok: false, message: `The dispatcher did not start${why ? ': ' + why : '. Check the data folder\'s dispatcher.log.'}` };
      } catch (e) {
        return { ok: false, message: `Could not start the dispatcher: ${e.message}` };
      } finally { if (errFd !== undefined) try { fs.closeSync(errFd); } catch { /* already closed */ } }
    },
    // Never stops it while Claude is working on a card (the same rule as `py -m dispatcher stop`).
    async stop() {
      const data = dataDir(), pid = readPid(path.join(data, 'loop.pid'));
      if (!alive(pid)) return { ok: true, message: 'The dispatcher is not running.' };
      if (alive(readPid(path.join(data, 'claude.lock')))) return { ok: false, message: 'A card is running right now. Try again when it finishes.' };
      await new Promise((resolve) => run.execFile('taskkill', ['/PID', String(pid), '/T', '/F'], { windowsHide: true }, () => resolve()));
      try { fs.rmSync(path.join(data, 'loop.pid'), { force: true }); } catch { /* best effort */ }
      return { ok: true, message: 'The dispatcher stopped.' };
    },
    async restart() {
      const s = await this.stop();
      return s.ok ? this.start() : s;
    },
  };
}

module.exports = { createRunner };
