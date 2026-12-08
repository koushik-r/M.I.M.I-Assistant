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

No account, token or clone needed. In PowerShell:

```powershell
irm https://github.com/koushik-r/M.I.M.I-Assistant/releases/latest/download/install.ps1 | iex
```

It downloads the latest release's `Mimi-Setup.exe`, checks it against `SHA256SUMS`, installs it for your user only (no administrator rights, `%LOCALAPPDATA%\Mimi`), puts `mimi-work-manager` on your PATH and starts Mimi. The first run opens **Settings** so you can connect Azure DevOps (organization URL, project, repos folder and your token); there are no config or env files to write.

Other options (save the script, then run it): `.\install.ps1 -Version v1.2.0` for a specific release, `.\install.ps1 -Uninstall` to remove Mimi (your data stays; use Settings, General, **Delete app data** to remove that too). You can also just download `Mimi-Setup.exe` from the [Releases](https://github.com/koushik-r/M.I.M.I-Assistant/releases) page.

Windows may warn about an unknown publisher until the installer is code-signed; the checksum is verified either way.

### Updates
Mimi checks GitHub for a newer release 30 seconds after start and then once a day (turn it off in Settings, General, **Updates**). When one is found the pet tells you and the tray shows **Update to vX.Y.Z…**. In Settings, General, **Updates** you can **Check for updates** and **Install**: the installer is downloaded from the release, checked against its `SHA256SUMS`, run silently, and Mimi restarts. Only that repository's releases are used, and the Work Manager keeps its settings and data. A running Work Manager keeps using the old build until you restart it from Settings.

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

### Settings and the Guide
Tray, **Work Manager…**, then ⚙. Settings opens as a page inside the Work Manager window (Esc or × closes it). Four tabs:
- **General**: themes (Graphite & Teal, Arctic Light, Forest, Midnight Plum), default view (focus or collage), collage layout, **Updates** and **Delete app data** (settings, playlist, companions and saved token, optionally the Work Manager queue and logs; asks first, then closes Mimi).
- **Work Manager**: start/stop, Azure DevOps connection (token or `az login`), folders, repos, work items, **open a pull request when a card is done**, poll interval.
- **Music**: YouTube API key, volume.
- **Companion**: her name, hotkey, start state, size and movement; her chat brain (a custom endpoint, or a **local model** through Ollama or LM Studio); events file and port (these two need a restart).

The 📖 button next to ⚙ opens the **Guide**: step-by-step setup for Azure Boards, how cards get worked, pull requests, music and her chat brain, plus troubleshooting.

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
**Local model (no API key).** In Settings, Companion set the type to *Local model*, enter the model name and leave the URL empty for Ollama's `http://127.0.0.1:11434/v1/chat/completions` (LM Studio: `http://localhost:1234/v1/chat/completions`). It speaks the OpenAI chat format, only loopback addresses are accepted, and her emotions and gestures come back as `[tags]` in the reply.

**Custom endpoint.** She sends `POST backendUrl` with `{ "message": "hi", "image": null, "history": [{ "role": "user", "content": "..." }] }` and expects `{ "response": "...", "emotion": "happy", "gesture": "wave", "typing": true }`. Emotions: neutral, happy, love, sad, cry, angry, surprised, curious, sleepy. Gestures: wave, nod, shake, jump, dance. Plain text with tags such as `[happy] [wave] Hi!` also works. With no backend she gives a few built-in offline replies.

## Work Manager (server)

`mimi-work-manager.exe` polls Azure DevOps for the cards assigned to you, queues them in `summary.txt` and works them one at a time with headless Claude Code, then checks the result in git and pushes the one branch. The app starts and stops it; you never need to run it by hand.

Commands: `run [--loop]`, `poll`, `run-card N`, `queue list|status|resume|skip|retry|approve|unapprove`, `switch on|off|status`, `mode auto|manual`, `plan`, `doctor [--online]`, `start`, `stop`, `companion ...`, `music ...`, `lock`. Run `mimi-work-manager --help`.

Safety rules, enforced in code: Claude may only commit locally; it cannot push, fetch, change config or reach the network. After each run the code verifies that no protected branch (develop, staging, uat, master) moved, no other repo changed, and the new branch descends from the right base before pushing exactly that branch.

Optional, off by default (`queue.open_pr`, or Settings, Work Manager): after that push the Work Manager opens an Azure Repos pull request from the new branch into its base branch and links the card. It needs Code (Read & write), never merges or sets auto-complete, and a failure is only noted in the card's summary.

Code map (`server/src`): `main.rs` (CLI), `config.rs` `services.rs` `azauth.rs` (settings), `queue.rs` `store.rs` `scheduler.rs` (queue and loop), `worker.rs` `claude.rs` `guard.rs` `gitops.rs` `postchecks.rs` `pullrequest.rs` (working a card), `sources.rs` (Azure DevOps), `snapshot.rs` `events.rs` `summary.rs` `diagnose.rs` (reporting to the app), `companion.rs` `doctor.rs`, `util.rs`.

## Build from source

Windows only. Needs Node.js 22+, Rust (the repo's `rust-toolchain.toml` selects the MSVC toolchain), the Visual Studio **Desktop development with C++** workload (MSVC build tools and Windows SDK) and WebView2 (part of Windows 11).

```powershell
cd client
npm install
npm run build:work-manager   # hardened release build of the server
npm run app:dev              # run the app from source
npm run app:build            # NSIS installer in <target dir>\release\bundle\nsis
```

Keep Rust's build folder outside OneDrive or other synced folders: `$env:CARGO_TARGET_DIR = "$env:USERPROFILE\mimi-target"` (the packaging script does this by default). Tests: `cargo test` in `server` and in `client/src-tauri`.

**Release (maintainers):**
1. Raise the version in `client/src-tauri/tauri.conf.json`, `client/src-tauri/Cargo.toml` and `client/package.json` (same number).
2. `scripts\package-release.ps1` builds `release\Mimi-Setup.exe`, `install.ps1` and `SHA256SUMS`.
3. `gh release create vX.Y.Z release\* --title "Mimi X.Y.Z" --notes "..."`. Installed apps see the new tag within a day. The release must be a normal (not draft or pre-release) release with those three files attached.

**Code signing (Azure Trusted Signing):** unsigned installers get blocked by Defender ASR on managed PCs. One-time setup:
1. In Azure: `az provider register -n Microsoft.CodeSigning`, create a *Trusted Signing account*, complete *Identity validation* (individual or organization), then create a *Public Trust* *Certificate profile*. Give whoever builds the role *Trusted Signing Certificate Profile Signer* on the account.
2. On the build PC: `scripts\sign.ps1 -Setup` (fetches the Azure signing library and signtool), then `az login`.
3. Set `MIMI_TS_ENDPOINT` (the account's region endpoint, e.g. `https://eus.codesigning.azure.net`), `MIMI_TS_ACCOUNT` and `MIMI_TS_PROFILE`. `scripts\package-release.ps1` then signs `mimi-work-manager.exe`, `mimi-app.exe` and the installer, and fails if the installer is not validly signed. (Any other signer works too: set `MIMI_SIGN_COMMAND` to a command with `%1` for the file.)
