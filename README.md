# Work Management

A Windows app that works your Azure DevOps card queue through its **Work Manager**. An animated desktop companion (the built-in Mimi, or your own VRM model) and a music player are also included, but they stay hidden until you turn on **Developer mode** (see below).

```
client/Tauri 2 app (Rust shell + WebView2 pages): Work Management window and Settings; avatar and music player (Developer mode)
server/    Rust crate `work-manager`: syncs with Azure DevOps, works the card queue, runs git and Claude
scripts/   install.ps1 (one-line install) and package-release.ps1 (builds the release files)
```

There is no database, no Python and no .NET. Everything is plain files, and every setting is edited in the app's **Settings** window (no config or env files to create).

| What | Where |
|---|---|
| App settings, preferences | `%APPDATA%\WorkManagement\config.json`, `state.json` |
| Work Manager settings and repos | `%APPDATA%\WorkManagement\work-manager.json`, `<data folder>\services.json` |
| Work Manager queue and run log | `summary.txt` in the Work Manager data folder |
| Music playlist | `%APPDATA%\WorkManagement\music.txt` (one `[song]` block per song; you may paste a YouTube link on its own line) |
| Companions (VRM models) | `%APPDATA%\WorkManagement\companions.txt` and `companions\` |
| Azure DevOps token | your Windows user environment variable `WORKMGMT_ADO_PAT` (an older `MIMI_ADO_PAT` keeps working), saved from Settings (never written to a file) |

## Install

No account, token or clone needed. In PowerShell:

```powershell
irm https://github.com/koushik-r/Work-Management/releases/latest/download/install.ps1 | iex
```

It downloads the latest release's `WorkManagement-Setup.exe`, checks it against `SHA256SUMS`, installs it for your user only (no administrator rights, `%LOCALAPPDATA%\Work Management`), puts `work-manager` on your PATH and starts Work Management. The first run opens **Settings** so you can connect Azure DevOps (organization URL, project, repos folder and your token); there are no config or env files to write.

Other options (save the script, then run it): `.\install.ps1 -Version v1.0.0` for a specific release, `.\install.ps1 -Uninstall` to remove Work Management (your data stays; use Settings, General, **Delete app data** to remove that too). You can also just download `WorkManagement-Setup.exe` from the [Releases](https://github.com/koushik-r/Work-Management/releases) page.

Windows may warn about an unknown publisher until the installer is code-signed; the checksum is verified either way.

### Updates
Work Management checks GitHub for a newer release 30 seconds after start and then once a day (turn it off in Settings, General, **Updates**). When one is found the pet tells you and the tray shows **Update to vX.Y.Z…**. In Settings, General, **Updates** you can **Check for updates** and **Install**: the installer is downloaded from the release, checked against its `SHA256SUMS`, run silently, and the app restarts. Only that repository's releases are used, and the Work Manager keeps its settings and data. A running Work Manager keeps using the old build until you restart it from Settings.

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
- **General**: themes (Graphite & Teal, Arctic Light, Forest, Midnight Plum), default view (focus or collage), collage layout, **Updates** and **Delete app data** (settings, playlist, companions and saved token, optionally the Work Manager queue and logs; asks first, then closes the app).
- **Work Manager**: start/stop, Azure DevOps connection (token or `az login`), folders, repos, work items, **open a pull request when a card is done**, refresh interval.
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

`work-manager.exe` polls Azure DevOps for the cards assigned to you, queues them in `summary.txt` and works them one at a time with headless Claude Code, then checks the result in git and pushes the one branch. The app starts and stops it; you never need to run it by hand.

Commands: `run [--loop]`, `poll`, `run-card N`, `queue list|status|resume|skip|retry|approve|unapprove`, `switch on|off|status`, `mode auto|manual`, `plan`, `doctor [--online]`, `start`, `stop`, `companion ...`, `music ...`, `lock`. Run `work-manager --help`.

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

Keep Rust's build folder outside OneDrive or other synced folders: `$env:CARGO_TARGET_DIR = "$env:USERPROFILE\wm-target"` (the packaging script does this by default). Tests: `cargo test` in `server` and in `client/src-tauri`.

**Release (maintainers):**
1. Raise the version in `client/src-tauri/tauri.conf.json`, `client/src-tauri/Cargo.toml` and `client/package.json` (same number).
2. `scripts\package-release.ps1` builds `release\WorkManagement-Setup.exe`, `install.ps1` and `SHA256SUMS`.
3. `gh release create vX.Y.Z release\* --title "Work Management X.Y.Z" --notes-file release\RELEASE_NOTES.md`. Installed apps see the new tag within a day. The release must be a normal (not draft or pre-release) release with those three files attached.


## Sign-in and Developer mode (Music and Companion)
The app asks for a sign-in **every time it starts**, before anything else is shown. There are two groups behind the one sign-in screen, and the app never says which group a sign-in belongs to.
- **Developer** (built-in, fixed ID and password): unlocks Developer mode: Music, the Companion, the Collage view, the Developer-only settings and Delete app data.
- **User** (one account per computer): the normal view. On the very first start, while no user account exists, the sign-in screen also offers **Create an account** (username or email and a password). Once the account exists that option no longer appears.

Nothing in the window works until someone has signed in; the Work Manager itself keeps running in the background. Signing out (Settings, General, Account) shows the sign-in screen again.

The developer can change the user's username or email and password under **Account, User account** (shown only to the developer). This is also the reset: if the user forgets the password, the developer saves a new one. The account is stored in `users.json` in the app data folder as a salted PBKDF2-SHA256 hash (100,000 rounds), never the password. Five wrong tries lock sign-in for a minute.

The developer ID and password are set when the app is built: run `scripts\set-dev-credentials.ps1`, which writes only salted SHA-256 hashes to `client/src-tauri/src/devcreds.rs`, then rebuild. This is an access gate, not strong security: anyone who controls the computer can delete `users.json` or patch the program.

The pages are protected as far as a local page can be: scripts are minified with no source maps, a Content Security Policy blocks anything not shipped with the app, right-click and the inspect shortcuts are blocked, and every sign-in-gated action is checked again in the Rust code. This slows reading and tampering; it does not make them impossible.

## Summary file and card selection
- The card list and run log live in one `.txt` file in the summary folder. Pick the folder (created if missing) and the name in **Settings, Work Manager, Folders** (for example `DD-MM-YYYY.txt`, one file per day); tokens are `{dd}` `{MM}` `{yyyy}` `{project}` `{user}`. Date parts are filled in when the Work Manager starts, and a new name carries the previous file's cards forward.
- Card selection is **Manual** by default (press **Start** on a card); switch to **Auto** in Settings, Work Manager.
- Starting, stopping, removing and completing a card are written to the file (statuses read Completed, Failed, Needs your input).

## License
Copyright (c) 2026 Koushik R. All rights reserved. This is proprietary software; see [LICENSE](LICENSE). No use, copying, modification or distribution is permitted without prior written consent.
