# Mimi

Mimi is a desktop companion (an animated 3D avatar) that sits on your screen, plays music and works your Azure DevOps card queue through its **Work Manager**.

```
client/    Electron app: avatar, music player, Settings and Status windows (plain JS, only dependency: three)
server/    Rust crate `mimi-work-manager`: polls Azure DevOps, works the card queue, runs git and Claude
scripts/   set-pat.ps1 (stores your Azure DevOps token in your Windows environment)
```

There is no database, no Python and no C#. Everything is plain files:

| What | File |
|---|---|
| Work Manager queue and run log | `summary.txt` (a marked data block followed by the readable run log) |
| Music playlist | `music.txt` in the Mimi app-data folder (one `[song]` block per song; you may paste a YouTube link on its own line) |
| Work Manager settings | `%APPDATA%\Mimi\work-manager.json` (an older `dispatcher.json` is still read) |

## Install (no clone needed)

```powershell
irm https://github.com/koushik-r/M.I.M.I-Assistant/releases/latest/download/install.ps1 | iex
```

This downloads the latest release, checks it against `SHA256SUMS`, installs `Mimi.exe` and `mimi-work-manager.exe` to `%LOCALAPPDATA%\Programs\Mimi`, adds that folder to your user PATH and adds a Start Menu shortcut. No administrator rights are needed. Then:

```powershell
mimi-work-manager --help      # the Work Manager CLI (open a new terminal first)
```

Remove it with `install.ps1 -Uninstall` (saved as a file); your settings and data stay.

**Publishing a release (maintainers):** `scripts\package-release.ps1` builds everything into `release\` (Mimi.exe, mimi-work-manager.exe, install.ps1, SHA256SUMS). Attach those four files to a GitHub release.

## Build from source

```powershell
cd client
npm install
npm run build:work-manager   # hardened release build of the Rust server (server\build-release.ps1)
npm start                    # run the app
npm run dist                 # portable Windows build
```

Server only: `server\build-release.ps1`, then `server\target\release\mimi-work-manager.exe --help`.

See [server/README.md](server/README.md) and [client/README.md](client/README.md) for details.
