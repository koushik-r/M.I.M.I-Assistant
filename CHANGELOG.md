# Release notes

Each release's notes are shown in Settings, General, **Updates** when an update is available, and published with the GitHub release.
`scripts/package-release.ps1` writes the section for the current version (or **Unreleased**) to `release/RELEASE_NOTES.md`;
attach it with `gh release create vX.Y.Z --notes-file release/RELEASE_NOTES.md ...`.

## Unreleased

### Renamed
- The app is now **Work Management** (was Mimi): window titles, tray, installer (`WorkManagement-Setup.exe`), the `work-manager` program and the Guide. Existing installs keep working: the old `Mimi` data folders and the old `MIMI_ADO_PAT` token variable are still found and used; new installs use `WorkManagement` folders and `WORKMGMT_ADO_PAT`.

### Added
- **Sign-in at every start**: the window opens by itself when the app starts and asks for a sign-in before showing anything, and signing out brings the screen back. One sign-in serves two groups: the built-in developer ID and password unlock Developer mode; the one user account (username or email and password, stored as a salted hash in the app data folder) is the normal view. On the first start, while no user exists, the screen offers **Create an account**; after that it no longer does. The developer can change the user and reset the password under Settings, Account.
- **Protection for the pages**: minified scripts with no source maps, no right-click or inspect shortcuts, and every sign-in-gated action checked again in the app's Rust code.
- **Session view** in a card's details: what Claude said, the steps it took and your answers, shown while the card runs and afterwards (read from the session file on this computer, no extra tokens). Running cards have a Stop button; a waiting card has an answer box.
- **End idle sessions after** (Settings, Work Manager): a card waiting for your answer closes its session after the time you choose (Minutes, Hours, Days or Never; default 1 hour). It shows a countdown, then becomes read-only; resume it outside the app. Completed and Failed cards are read-only too.
- **Developer mode** (Settings, General): Music and the Companion are hidden everywhere (tabs, tray, windows, Guide, local endpoints) until it is switched on with an ID and password. Credentials are stored only as salted hashes.
- **Summary folder** and **Summary file name** settings: pick a folder (created if it does not exist) and a name format such as `DD-MM-YYYY.txt`, `YYYY-MM-DD.txt` or `YYYY-MM.txt`. A new name carries the previous file's cards forward.
- Card details now show everything the board has: tags, assignee, priority, area and iteration, linked pull requests, branches and commits, attachments, hyperlinks, related items and comments.
- **Documentation** page (new document icon) with per-feature "If something goes wrong" checks and these release notes; the version is always shown in the footer.
- Starting, stopping, removing and retrying a card are logged in the summary file.

### Changed
- Removed the **Start with the app** setting: the Work Manager always starts with the app once setup is complete.
- Card selection lists **Manual** first, then Auto. New "WM" logo for the app, installer and tray; the in-app mark, the tray icon and the window icon follow the chosen theme (the installer and exe file icon stay purple).
- The Work Manager top bar is now a single box (Next Sync, Last Sync, My Work Items, Refresh, ADO board). The "In Azure DevOps" and "Development status" counters were removed.
- Collage view, the default view/service settings and **Delete app data** are available only in Developer mode.
- The session panel is now **What it did**: the steps are listed from the session's transcript and git, with no extra model call, and a finished card's summary is built from git instead of a recap written by Claude.
- Setup how-to text was removed from Settings; it lives in the Documentation. Hidden environment variables were renamed (`WORKMGMT_YOUTUBE_KEY`, `WORKMGMT_COMPANION_TOKEN`); the old names still work.
- Card selection now defaults to **Manual**; switch to Auto in Settings, Work Manager.
- Actions column: **Start** (Queued, manual mode), **Stop** (Running) and **Remove** (everything else). Statuses read **Completed** (was Done) and **Failed**; the reason is shown in the card details.

### Changed
- The Work Manager top bar is now a single box (Next Sync, Last Sync, My Work Items, Refresh, ADO board). The "In Azure DevOps" and "Development status" counters were removed.
- Collage view, the default view/service settings and **Delete app data** are available only in Developer mode.
- The session panel is now **What it did**: the steps are listed from the session's transcript and git, with no extra model call, and a finished card's summary is built from git instead of a recap written by Claude.
- Setup how-to text was removed from Settings; it lives in the Documentation. Hidden environment variables were renamed (`WORKMGMT_YOUTUBE_KEY`, `WORKMGMT_COMPANION_TOKEN`); the old names still work.
- "Poll" is now **Refresh** everywhere: the **↻ Refresh** button, **Refresh interval** in Settings, and **Next Sync** / **Last Sync** on the board.
- The column-heading filter menus are replaced by one **filter bar** above the table: a search box (matches #, title, branch and type), Type, ADO state and Development dropdowns, and a removable chip for every active filter, plus **Clear all**.
- Status tags in the table no longer overflow their column; long text is cut with an ellipsis.

### Added
- Selecting a card now shows its full data in the detail panel: complete status and reason, type, ADO state, repo, branch and last-updated time.
- The detail panel shows the Claude **session ID** with **Copy ID** and **Copy command** (`claude --resume <id>`) so you can open the session yourself.
- Release notes: this file, and the notes of an available update are shown in Settings before you install it.

## 1.2.0 (2026-12-08)
- Fixed repo settings handling.
- Saving an Azure DevOps token now checks that it is read-only; a token that can write is refused.
- Added a detailed error log for Work Manager failures.
- Installer publisher metadata and a clearer message when Windows blocks the installer; code signing support was added and then removed again.

## 1.1.0 (2026-12-08)
- Added the Guide page and a Companion settings tab, with support for a local-model assistant.
- Optional pull request: after a card is pushed, open an Azure Repos pull request (off by default; it never merges).
- Settings now open as a layer inside the Work Manager window instead of a separate window.

## 1.0.1 (2026-12-07)
- Added SHA-256 checking and user environment variable handling for Windows.
- Merged the music, settings and services work.

## 1.0.0 (2026-12-07)
- First release: desktop companion, music player, Work Manager for Azure DevOps cards, update checking and installation, and deleting app data.

Entries for 1.2.0 and earlier were written from the commit history, so they are brief.
