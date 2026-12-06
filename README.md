# M.I.M.I-Assistant

Mimi is a 3D desktop companion for Windows. She walks around your screen, plays your own music and dances to it,
and shows alerts from the Azure DevOps card dispatcher. The app lives in [`mimi/`](mimi/README.md); the dispatcher
is the Python package in [`dispatcher/`](dispatcher/).

## Installation

### Option 1: the ready-made `Mimi.exe` (no setup)
1. Get `Mimi.exe` (about 111 MB). It is a single portable file, so there is nothing to install and no admin rights are needed.
   To build it yourself, see "Build the exe" below.
2. Put it anywhere you like and double-click it.
3. The first launch is slow (roughly 30-60 seconds) while it unpacks and Windows scans it. Later launches are quicker.
4. She appears on your screen and a tray icon is added. Right-click her or the tray icon for the menu.
5. If Windows Security or your antivirus blocks it, allow the file in Windows Security > Protection history.

It runs on its own. Nothing else is required, and no `config.yaml`.

### Option 2: run from source
1. Install Node.js 22.12 or newer.
2. In the `mimi` folder run `npm install`. The Electron runtime is downloaded on the first install, so be online.
   If `mimi/node_modules/electron/dist/electron.exe` is missing afterwards, run `node node_modules/electron/install.js`.
3. Run `npm start`.

### Build the exe
In the `mimi` folder: `npm install`, then `npm run dist`. The result is `mimi/dist/Mimi.exe`
(`dist/` is git-ignored, so it is never committed).

## First run
- Add music: right-click her > **Music** > **Add songs...** or **Add a folder...**. Your files stay where they are; nothing is uploaded.
- Open **Settings** with the gear icon in the Dispatcher window, or **Settings...** in the tray or her right-click menu.
  Tabs: General, Dispatcher, Services, Music.
- Your settings are saved per Windows user in `%APPDATA%\Mimi\` (`config.json` and `state.json`).
  To start fresh, quit Mimi and delete that folder.

## Optional: connect the dispatcher
Mimi works without it. To see Azure DevOps card alerts and use the Dispatcher and Services tabs:
1. Install Python 3 (the `py` launcher) and `pip install pyyaml`.
2. Copy `config.example.yaml` to `config.yaml` and fill it in. The file is git-ignored; secrets stay in environment variables.
3. In Mimi's Settings > General, set **Events file** to the dispatcher's events file (default `<data_dir>/events.jsonl`) and restart Mimi.
4. Start the dispatcher with `py -m dispatcher --config config.yaml start`, or double-click the launcher `Mimi.exe` in this folder.

See [`mimi/README.md`](mimi/README.md) for how to use her, all settings, music and the local endpoint.
