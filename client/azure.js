// Azure DevOps sign-in helpers for Settings > Work Manager.
//  - PAT: kept in the USER's Windows environment (the same place scripts/set-pat.ps1 uses), never in a file or on a
//    command line: the token is piped to PowerShell's stdin. The Work Manager reads it back from the registry.
//  - Azure sign-in: opens a normal terminal running `az login`; "check" runs `az account show`.
// Every command line below is fixed text; nothing the user types is ever placed in one.
const cp = require('child_process');

const SET = "[Environment]::SetEnvironmentVariable('{VAR}', ([Console]::In.ReadToEnd()).Trim(), 'User')";
const CLEAR = "[Environment]::SetEnvironmentVariable('{VAR}', $null, 'User')";
const PS = ['-NoProfile', '-NonInteractive', '-Command'];

function createAzure(varName, run = cp) {
  const ps = (script, stdin) => new Promise((resolve) => {
    const p = run.spawn('powershell.exe', [...PS, script.replace('{VAR}', varName)], { windowsHide: true, stdio: ['pipe', 'ignore', 'ignore'] });
    p.on('error', () => resolve(false));
    p.on('close', (code) => resolve(code === 0));
    p.stdin.on('error', () => { /* process ended early */ });
    p.stdin.end(stdin ?? '');
  });
  let patSet = null;
  return {
    async patStatus() {   // `reg query` never prints the value we ask about to us; only the exit code is used
      patSet = await new Promise((resolve) => run.execFile('reg', ['query', 'HKCU\\Environment', '/v', varName], { windowsHide: true }, (err) => resolve(!err)));
      return patSet;
    },
    cachedPatSet: () => patSet,
    async setPat(token) {
      if (typeof token !== 'string' || !token.trim() || token.length > 300 || /[\s\u0000-\u001f]/.test(token.trim())) throw new Error('That does not look like a token (no spaces or line breaks)');
      if (!(await ps(SET, token.trim()))) throw new Error('Could not save the token to your Windows user environment');
      patSet = true;
    },
    async clearPat() {
      if (!(await ps(CLEAR))) throw new Error('Could not remove the token');
      patSet = false;
    },
    // Opens a visible terminal so the user can finish the Azure sign-in (browser or device code).
    azLogin() {
      const p = run.spawn('cmd.exe', ['/c', 'start', 'Azure sign-in', 'cmd', '/k', 'az login'], { detached: true, stdio: 'ignore' });
      p.on('error', () => {});
      p.unref();
    },
    azStatus: () => new Promise((resolve) => {
      run.execFile('cmd.exe', ['/c', 'az', 'account', 'show', '--output', 'json'], { windowsHide: true, timeout: 25000 }, (err, stdout, stderr) => {
        if (!err) {
          try { const d = JSON.parse(stdout); return resolve({ installed: true, signedIn: true, user: d.user?.name || '', tenant: d.tenantDisplayName || d.tenantId || '' }); } catch { /* fall through */ }
        }
        const text = String(stderr || '') + String(err?.message || '');
        resolve({ installed: !/not recognized|cannot find|ENOENT/i.test(text), signedIn: false, error: text.split('\n').find((l) => l.trim())?.slice(0, 200) || '' });
      });
    }),
  };
}

module.exports = { createAzure };
