# Mimi, your 3D desktop companion

Text and music: no microphone or voice. The only sound is songs you pick yourself.

## Run it (Windows)
Full installation steps are in the [main README](../README.md). In short:
1. Ready-made: double-click the portable `Mimi.exe` (first launch takes up to a minute).
2. From source: install Node.js 22.12 or newer, then in this folder `npm install` and `npm start`.
3. Build the portable exe: `npm run dist` (writes `dist/Mimi.exe`).

## Use
| Do this | What happens |
|---|---|
| Click her | Opens the card updates panel |
| Click her | Card updates (click again to close) |
| Double-click her | Chat box (double-click again to close; 📎 attaches a picture) |
| Hover for a moment | Love and hearts |
| Drag and drop | She dangles, then lands. Hard drops make her cry, repeated throws make her angry |
| Right-click her or the tray icon | Ball, cookie, dance, nap, movement, size, on/off, quit |
| `Ctrl+Alt+C`, tray click, or `node cli.js off` | Turns her off and on |

She sleeps after 3 minutes without keyboard or mouse input, and cries if ignored for 12 minutes while you work.

## Music (from the web)
Tray or right-click her, then **Music**: find music, play, pause, next, previous, show player.
- **Find music** opens Settings > Music. Search songs on demand, like a streaming app but with no ads: **Audius** (artist-uploaded songs and mixes, no account or key, plus a **Trending** button). Pick a **language** (Hindi, Tamil, Telugu, English and more) to narrow the songs or **Jamendo** songs (Creative Commons, independent artists, no ads; needs a free client ID from developer.jamendo.com). Press ▶ to add and play, or ＋ to add to your playlist.
- The player pill beside her has a song picker, volume, 🔎 (find music) and the transport buttons. Playlist and volume are remembered.
- While a song plays she stops roaming and dances: tempo and arm swing follow the loudness, and she bounces on bass hits. If the audio cannot be analysed she keeps a steady beat instead.
- Only what you type in the search box (and your Jamendo client ID) is sent to those services. Songs are streamed, never saved to disk. Stream addresses are checked and local or private network addresses are refused.
- From the dispatcher: `python -m dispatcher music play|pause|toggle|next|prev|status`, or `POST http://127.0.0.1:47800/music` with `{"action":"toggle"}`. `GET /status` includes `music`.

## Settings window
Open it with the ⚙ icon at the top right of the Dispatcher window or of her music player, or **Settings...** in the tray or her right-click menu. It opens as its own window with two services:
- **Dispatcher**: Start, Restart and Stop, a *Start with Mimi* switch, your Azure DevOps connection (organization URL, project, access token or Azure sign-in), repos folder and data folder, the repos themselves (**Add repos from a folder...** finds the git repos inside a folder you pick; **Add one repo...** adds a single one; ones listed in an old `config.yaml` can be disabled or re-pointed), work item states, environment field and card timeout. One **Save dispatcher settings** button saves all of it. Below that: auto/manual card selection, the companion switch and the poll interval. The token is saved only in your Windows user environment, and *Sign in...* opens a terminal for `az login`.
- **Music**: search the web for songs (Audius, Jamendo) or browse trending, your playlist (play or remove a song, clear), transport buttons and volume.

If the dispatcher is not set up yet, its dashboard shows **Configure the dispatcher** with a button that opens these settings.

At the bottom, a collapsed **Mimi app settings** section holds name, hotkey, start state, size, movement, assistant URL, events file and port (saved per Windows user; events file and port need a restart).

## Settings file
The window edits `config.json` in `%APPDATA%\Mimi\` (created on first run). You can still edit it by hand, then restart.
- `backendUrl`: your existing assistant. Empty means a few built-in offline replies (not AI).
- `backendTokenEnv`: name of the environment variable holding its token.
- `startState`: `last`, `on` or `off`.
- `eventsFile`: a JSON-lines file your dispatcher appends to. Empty (the default) means the dispatcher's data folder.
- `jamendoClientId`: your free Jamendo client ID (set it on the Music tab).
- `name`, `hotkey`, `port`. `cli.js` reads the port from `COMPANION_PORT` if you change it.

## Connect your assistant (the brain)
She sends `POST backendUrl`:
```json
{ "message": "hi", "image": null, "history": [{ "role": "user", "content": "..." }] }
```
and expects:
```json
{ "response": "So happy to see you!", "emotion": "happy", "gesture": "wave", "typing": true }
```
- emotion: neutral, happy, love, sad, cry, angry, surprised, curious, sleepy
- gesture: wave, nod, shake, jump, dance
- Plain text with inline tags such as `[happy] [wave] Hi!` also works.
- `image` is a data URL. Image understanding, memory and personality stay in your backend.

## Card alerts
PowerShell:
```powershell
Invoke-RestMethod http://127.0.0.1:47800/notify -Method Post -ContentType 'application/json' `
  -Body '{"status":"Done","type":"Bug","card":"1234","environment":"UAT","branch":"bug/1234-fix","summary":"Fixed it"}'
```
Statuses: Done, Needs your input, Failed, Skipped, Queued, Running. One JSON object per line in `eventsFile` uses the same fields.
Alerts that arrive while she is off are replayed when you turn her on.

## Limits
- The model is built in code from your picture, so it is a close likeness, not a copy. Skirt, legs and shoes are invented because the picture stops at the chest.
- Primary monitor only.
- This is not a VRM file. Swapping in a VRoid character would mean replacing `renderer/avatar.js` with a three-vrm loader.
- It only displays alerts. It never touches your queue.
