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

## Music (YouTube)
Tray or right-click her, then **Music**: find music, play, pause, next, previous, show player. Songs come from YouTube (see *YouTube as a music source* below).
- The player pill beside her has a song picker, volume, 🔎 (find music) and the transport buttons. Playlist and volume are remembered.
- While a song plays she stops roaming and dances to a steady beat (YouTube's audio can't be analysed).
- Only what you type in the search box (and your YouTube API key) is sent to YouTube. Nothing is saved to disk except the video ids in your playlist.
- From the Work Manager: `mimi-work-manager music play|pause|toggle|next|prev|status`, or `POST http://127.0.0.1:47800/music` with `{"action":"toggle"}`. `GET /status` includes `music`.

## Work Manager window and themes
The tray item **Work Manager…** opens one window styled after `work_manager_themes.html`:
- **Focus view**: tabs for **Work Manager** (ADO board: next/last poll, card counts, work-items table with per-column filters, a detail panel with progress and the answer box) and **Music** (search Audius/Jamendo, playlist, player, volume).
- **Collage view**: both services side by side; position and width (35-65%) are adjustable.
- **⚙ Settings** has three tabs: **General** (Appearance with four themes: Graphite & Teal, Arctic Light, Forest, Midnight Plum; default view and service; collage layout; Mimi app settings), **Work Manager** (start/stop, Azure DevOps connection, folders, repos, work items, poll interval) and **Music** (Jamendo client ID, volume).
- The theme applies at once to every window, including Mimi's bubble, chat and player, and is remembered in `state.json`.
- "Find music" (tray, right-click, or the player's 🔎) opens the Music service.

## Settings file
The window edits `config.json` in `%APPDATA%\Mimi\` (created on first run). You can still edit it by hand, then restart.
- `backendUrl`: your existing assistant. Empty means a few built-in offline replies (not AI).
- `backendTokenEnv`: name of the environment variable holding its token.
- `startState`: `last`, `on` or `off`.
- `eventsFile`: a JSON-lines file your Work Manager appends to. Empty (the default) means the Work Manager's data folder.
- `youtubeApiKey`: your free YouTube Data API key (set it on the Music tab).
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

## YouTube as a music source
Pick **YouTube** in the Music tab. It needs a free API key: Google Cloud Console, create a project, enable *YouTube Data API v3*, Credentials, Create credentials, API key. Paste it in Settings > Music (or set `YOUTUBE_API_KEY`).
- Searches use the official API (about 100 a day on the free quota). Results are cached for 7 days in `youtube-cache.json`, so repeat searches cost nothing.
- Only the video id, title and channel are saved in the playlist. Songs play in YouTube's embedded player inside Mimi's player pill, so YouTube's ads can appear and her dance uses a steady beat (the audio can't be analysed).
- 
