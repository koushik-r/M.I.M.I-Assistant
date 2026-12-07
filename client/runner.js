// Starts and stops the native Work Manager (`mimi-work-manager.exe`, built from ../server) so nobody has to run a command.
//  - Packaged: the exe ships in resources. From source: the release build in ../server/target/release.
//  - The portable exe unpacks to a temporary folder that is deleted when Mimi closes, but the loop keeps running after Mimi
//    quits, so the exe is first copied to a stable per-user folder and run from there.
//  - Settings come from %APPDATA%\Mimi\work-manager.json and services.json; nothing is passed on the command line.
const cp = require('child_process');
const fs = require('fs');
const path = require('path');

const alive = (pid) => { if (!Number.isInteger(pid) || pid <= 0) return false; try { process.kill(pid, 0); return true; } catch (e) { return e.code === 'EPERM'; } };
const readPid = (f) => { try { return parseInt(fs.readFileSync(f, 'utf8').trim(), 10); } catch { return NaN; } };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const EXE = 'mimi-work-manager.exe';

// sourceDir: where the exe is looked for (resources folder, or the repo root). programDir: where it is run from.
function createRunner({ sourceDir, programDir, dataDir, userDir, run = cp }) {
  const source = [path.join(sourceDir, EXE), path.join(sourceDir, 'server', 'target', 'release', EXE)].find((f) => fs.existsSync(f));
  const target = () => path.join(programDir, EXE);

  // The program that would be started, or null when it was not built/shipped.
  const program = async () => (source ? { cmd: target(), version: 'the built-in Work Manager' } : null);

  // Copies the exe to the stable folder when it changed.
  function ensureProgram() {
    fs.mkdirSync(programDir, { recursive: true });
    const a = fs.readFileSync(source);
    let same = false; try { same = a.equals(fs.readFileSync(target())); } catch { /* new file */ }
    if (!same) fs.writeFileSync(target(), a);
  }

  const running = () => alive(readPid(path.join(dataDir(), 'loop.pid')));

  return {
    program,
    running,
    async start() {
      if (running()) return { ok: true, message: 'The Work Manager is already running.' };
      if (!source) return { ok: false, message: `The Work Manager program (${EXE}) was not found. Build it with "npm run build:work-manager" in the client folder.` };
      const data = dataDir();
      let errFd;
      try {
        ensureProgram();
        fs.mkdirSync(data, { recursive: true });
        const errFile = path.join(data, 'start.err');
        errFd = fs.openSync(errFile, 'w');
        const child = run.spawn(target(), ['run', '--loop'], {
          cwd: programDir, detached: true, windowsHide: true, stdio: ['ignore', 'ignore', errFd],
          env: { ...process.env, MIMI_USER_DIR: userDir },
        });
        child.on('error', () => {});
        child.unref();
        for (let i = 0; i < 20; i++) {         // up to ~6 s for the loop to write its pid
          await sleep(300);
          if (running()) return { ok: true, message: 'The Work Manager started.' };
        }
        let why = ''; try { why = fs.readFileSync(errFile, 'utf8').trim().split('\n').slice(-3).join(' ').slice(0, 400); } catch { /* none */ }
        return { ok: false, message: `The Work Manager did not start${why ? ': ' + why : '. Check the data folder\'s work-manager.log.'}` };
      } catch (e) {
        return { ok: false, message: `Could not start the Work Manager: ${e.message}` };
      } finally { if (errFd !== undefined) try { fs.closeSync(errFd); } catch { /* already closed */ } }
    },
    // Never stops it while Claude is working on a card (the same rule as `mimi-work-manager stop`).
    async stop() {
      const data = dataDir(), pid = readPid(path.join(data, 'loop.pid'));
      if (!alive(pid)) return { ok: true, message: 'The Work Manager is not running.' };
      if (alive(readPid(path.join(data, 'claude.lock')))) return { ok: false, message: 'A card is running right now. Try again when it finishes.' };
      await new Promise((resolve) => run.execFile('taskkill', ['/PID', String(pid), '/T', '/F'], { windowsHide: true }, () => resolve()));
      try { fs.rmSync(path.join(data, 'loop.pid'), { force: true }); } catch { /* best effort */ }
      return { ok: true, message: 'The Work Manager stopped.' };
    },
    async restart() {
      const s = await this.stop();
      return s.ok ? this.start() : s;
    },
  };
}

module.exports = { createRunner };
