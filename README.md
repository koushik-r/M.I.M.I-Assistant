# Mimi

A desktop companion for Windows: an animated 3D avatar (the built-in Mimi, or your own VRM model) that sits on your screen, plays music and works your Azure DevOps card queue through its **Work Manager**.

```
client/    Tauri 2 app (Rust shell + WebView2 pages): avatar, music player, Settings and Work Manager windows
server/    Rust crate `mimi-work-manager`: polls Azure DevOps, works the card queue, runs git and Claude
scripts/   install.ps1 (one-line install) and package-release.ps1 (builds the release files)
```

There is no database, no Python and no .NET. Everything is plain files, and every setting is edited in the app's **Settings** window (no config or env files to create).

| What | Where |
|---|---|
| App settings, preferences | `%APPDATA%\Mimi\config.json`, `state.json` |
| Work Manager settings and repos | `%APPDATA%\Mimi\work-manager.json`, `<data folder>\services.json` |
| Work Manager queue and run log | `summary.txt` in the Work Manager data folder |
| Music playlist | `%APPDATA%\Mimi\music.txt` (one `[song]` block per song; you may paste a YouTube link on its own line) |
| Companions (VRM models) | `%APPDATA%\Mimi\companions.txt` and `companions\` |
| Azure DevOps token | your Windows user environment variable `MIMI_ADO_PAT`, saved from Settings (never written to a file) |

## Install

Sign in to GitHub once (`gh auth login`, or set `GITHUB_TOKEN` to a token that can read the repo; not needed if the repo is public), then:

```powershell
gh release download -R koushik-r/M.I.M.I-Assistant -p install.ps1 -O - | iex
```

It downloads the latest release's `Mimi-Setup.exe`, checks it against `SHA256SUMS`, installs it for your user only (no administrator rights, `%LOCALAPPDATA%\Mimi`) and puts `mimi-work-manager` on your PATH. Options when saved as a file: `-Version v1.2.0`, `-Uninstall` (your data stays).

## Use

| Do this | What happens |
|---|---|
| Click her | Card updates (click again to close) |
| Double-click her | Chat box (📎 attaches a picture) |
| Hover for a moment | Love and hearts |
| Drag and drop | She dangles, then lands. Hard drops make her cry, repeated throws make her angry |
| Right-click her or use the tray icon | Work Manager, ball, cookie, dance, music, nap, companions, movement, size, on/off, quit |
| Hotkey (default `Ctrl+I`), tray click, or `node client/cli.js on\|off\|status\|quit` | Turns her on and off |

She sleeps after 3 minutes without input and cries if ignored for 12 minutes while you work. Text and music only: no microphone or voice.

### Settings
Tray, **Work Manager…**, then ⚙. Three tabs:
- **General**: name, hotkey, port, start state, backend, events file, themes (Graphite & Teal, Arctic Light, Forest, Midnight Plum), default view (focus or collage), size and movement, and **Delete app data** (settings, playlist, companions and saved token, optionally the Work Manager queue and logs; asks first, then closes Mimi). Port and events file need a restart.
- **Work Manager**: start/stop, Azure DevOps connection (token or `az login`), folders, repos, work items, poll interval.
- **Music**: YouTube API key, volume.

### Your own companion (VRM)
Tray, **Companions…**, drop a `.vrm` file (VRM 0.x or 1.0), then **Use**. Files are checked in Rust before they are stored: at most 80 MB, valid glTF binary with VRM data, no outside files, up to 400,000 triangles, textures up to 4096x4096. **Size** and **Height** sliders fix a model that is too big or floats. Poses and moods use the same targets as Mimi; emotions use the model's VRM expression presets. If a model fails to load she falls back to the built-in Mimi.

### Music
Tray or right-click, **Music**: find, play, pause, next, previous. Songs come from YouTube (create a free YouTube Data API v3 key in Google Cloud Console and paste it in Settings, Music). Searches are cached for 7 days; only video ids, titles and channels are saved. She stops roaming and dances while a song plays.

### Local endpoint (`127.0.0.1:47800`)
- `GET /status`
- `POST /power` `{"on":true}`, `POST /music` `{"action":"toggle"}`, `POST /quit`
- `POST /notify` for card alerts:
```powershell
Invoke-RestMethod http://127.0.0.1:47800/notify -Method Post -ContentType 'application/json' `
  -Body '{"status":"Done","type":"Bug","card":"1234","environment":"UAT","branch":"bug/1234-fix","summary":"Fixed it"}'
```
Statuses: Done, Needs your input, Failed, Skipped, Queued, Running. The Work Manager also appends one JSON object per line to `events.jsonl` with the same fields. Alerts that arrive while she is off are replayed when you turn her on.

### Connecting your own assistant
She sends `POST backendUrl` with `{ "message": "hi", "image": null, "history": [{ "role": "user", "content": "..." }] }` and expects `{ "response": "...", "emotion": "happy", "gesture": "wave", "typing": true }`. Emotions: neutral, happy, love, sad, cry, angry, surprised, curious, sleepy. Gestures: wave, nod, shake, jump, dance. Plain text with tags such as `[happy] [wave] Hi!` also works. With no backend she gives a few built-in offline replies.

## Work Manager (server)

`mimi-work-manager.exe` polls Azure DevOps for the cards assigned to you, queues them in `summary.txt` and works them one at a time with headless Claude Code, then checks the result in git and pushes the one branch. The app starts and stops it; you never need to run it by hand.

Commands: `run [--loop]`, `poll`, `run-card N`, `queue list|status|resume|skip|retry|approve|unapprove`, `switch on|off|status`, `mode auto|manual`, `plan`, `doctor [--online]`, `start`, `stop`, `companion ...`, `music ...`, `lock`. Run `mimi-work-manager --help`.

Safety rules, enforced in code: Claude may only commit locally; it cannot push, fetch, change config or reach the network. After each run the code verifies that no protected branch (develop, staging, uat, master) moved, no other repo changed, and the new branch descends from the right base before pushing exactly that branch.

Code map (`server/src`): `main.rs` (CLI), `config.rs` `services.rs` `azauth.rs` (settings), `queue.rs` `store.rs` `scheduler.rs` (queue and loop), `worker.rs` `claude.rs` `guard.rs` `gitops.rs` `postchecks.rs` (working a card), `sources.rs` (Azure DevOps), `snapshot.rs` `events.rs` `summary.rs` `diagnose.rs` (reporting to the app), `companion.rs` `doctor.rs`, `util.rs`.

## Build from source

Windows only. Needs Node.js 22+, Rust (stable) and WebView2 (part of Windows 11).

```powershell
cd client
npm install
npm run build:work-manager   # hardened release build of the server
npm run app:dev              # run the app from source
npm run app:build            # NSIS installer in <target dir>\release\bundle\nsis
```

If the project path contains spaces, set `CARGO_TARGET_DIR` to a folder without spaces first (the Windows resource compiler cannot handle them), e.g. `$env:CARGO_TARGET_DIR = "$env:USERPROFILE\mimi-tauri-target"`. Tests: `cargo test` in `server` and in `client/src-tauri`.

**Release (maintainers):** `scripts\package-release.ps1` builds `release\Mimi-Setup.exe`, `install.ps1` and `SHA256SUMS`; attach them to a GitHub release (`gh release create vX.Y.Z release\*`).
