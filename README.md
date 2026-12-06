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
5. If Windows Security or your antivirus blocks it, see "If Windows Defender flags it" below.

It runs on its own. Nothing else is required, and no `config.yaml`.

### Option 2: run from source
1. Install Node.js 22.12 or newer.
2. In the `mimi` folder run `npm install`. The Electron runtime is downloaded on the first install, so be online.
   If `mimi/node_modules/electron/dist/electron.exe` is missing afterwards, run `node node_modules/electron/install.js`.
3. Run `npm start`.

### Build the exe
In the `mimi` folder: `npm install`, then `npm run dist`. The result is `mimi/dist/Mimi.exe`
(`dist/` is git-ignored, so it is never committed).

## If Windows Defender flags it
Mimi contains no malware: its own code does no process launching, obfuscation or outside network calls, and a Defender
scan of the source and the built exe is clean. But the exe is an unsigned Electron app, and Defender's machine-learning
checks (names ending `!ml` or `!cl`, for example `Trojan:Script/Wacatac.F!ml`) sometimes flag unsigned Electron apps
by mistake, especially on first launch. If that happens:
1. Do not turn Defender off. In Windows Security > Protection history, restore the item only if you trust this build.
2. Ask IT Security to allow-list the file by its hash (`Get-FileHash dist\Mimi.exe`) or to sign it with the company
   code-signing certificate. Signing is the proper long-term fix; it is not set up in this repo yet.
3. Report the false positive to Microsoft: https://www.microsoft.com/wdsi/filesubmission
4. Avoid launching Electron with debugging switches such as `--remote-debugging-port`. That alone got the stock
   `electron.exe` quarantined during testing.

## First run
- Find music: right-click her > **Music** > **Find music...** (or the magnifier on her player). Search Audius (no key, ad-free, with a Trending list) or Jamendo songs and add them to your playlist. Songs stream from the web while they play.
- Open **Settings** with the ⚙ icon at the top right of the Dispatcher window or her music player, or **Settings...** in the tray or her right-click menu.
  It has two services: Dispatcher and Music.
- Your settings are saved per Windows user in `%APPDATA%\Mimi\` (`config.json` and `state.json`).
  To start fresh, quit Mimi and delete that folder.

## The dispatcher (Azure DevOps cards)
The dispatcher is built into Mimi: its source ships inside `Mimi.exe` and **Mimi starts it for you, so there is no command to run.**
It needs only **Python 3.9 or newer** on the machine (from python.org, tick "Add python.exe to PATH"); no packages to install.
**No `config.yaml` is needed**: everything is entered in Mimi's Settings and saved per Windows user.
1. Open **Settings > Dispatcher**. Enter your Organization URL and Project, then choose how to sign in:
   - **Access token (PAT)**: paste a token with Work Items (Read) and press *Save token*. It is stored only in your Windows
     user environment, never in a file.
   - **Azure sign-in**: press *Sign in...*; a terminal opens and runs `az login` (needs the Azure CLI). Press *Check* to confirm.
2. Pick your **Repos folder** (the folder that holds your repos).
3. On the same tab press **Add repos from a folder...** under *Repos*, tick the repos the dispatcher may work in (backend or ui), then press **Save dispatcher settings**.
4. Press **Start**. From then on it starts by itself whenever Mimi opens (switch *Start with Mimi* off to stop that).
   Press **Restart** after changing Dispatcher settings. Services and the poll interval apply live.

The dispatcher keeps running if you close Mimi; press **Stop** (it refuses while a card is being worked on).
Mimi and the dispatcher find each other through the data folder (default `%LOCALAPPDATA%\Mimi\data`), so no paths need typing.
Developers can still run it by hand with `py -m dispatcher ...`, and an existing `config.yaml` still works (Settings overrides it).

See [`mimi/README.md`](mimi/README.md) for how to use her, all settings, music and the local endpoint.
