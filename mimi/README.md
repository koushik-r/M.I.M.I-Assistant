# Mimi, your 3D desktop companion

Text only: no microphone, voice or audio.

## Run it (Windows)
1. Install Node.js 22.12 or newer.
2. In this folder: `npm install`, then `npm start`. The first start downloads the Electron runtime, so be online for it.
3. Optional installer: `npm run dist`.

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

## Settings
Edit `config.json` in `%APPDATA%\Mimi\` (created on first run), then restart.
- `backendUrl`: your existing assistant. Empty means a few built-in offline replies (not AI).
- `backendTokenEnv`: name of the environment variable holding its token.
- `startState`: `last`, `on` or `off`.
- `eventsFile`: a JSON-lines file your dispatcher appends to.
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
