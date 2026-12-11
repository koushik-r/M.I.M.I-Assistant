# Release notes

Each release's notes are shown in the Documentation page, and in Settings, General, **Updates** when an update is available. They are also published with the GitHub release.
`scripts/package-release.ps1` writes the section for the current version (or **Unreleased**) to `release/RELEASE_NOTES.md`;
attach it with `gh release create vX.Y.Z --notes-file release/RELEASE_NOTES.md ...`.

## 1.2.4 (2026-12-11)

### Collage view
- **The collage grows with the services.** It shows one column per service available to you (Work Manager, YouTube and, for Developer, Programmer). Work Manager keeps the width you choose; the others share the rest equally.

### Earlier changes now in the notes
- **GitHub Copilot** can be chosen as the AI assistant instead of Claude.
- **Card details** open in a window with tabs.
- Azure DevOps link and data-folder fixes, plus extra anti-tamper checks on the app's own files and on virtual machines.

### Programmer tab (Developer mode only)
- **New Programmer tab** next to Work Manager and YouTube: 13 levels of coding questions in **Python**, from adding two numbers through if/else, loops, strings, lists, sets, maps and stacks to an efficiency question.
- **Write and run on this computer.** Each program reads its input from standard input and prints the answer (like LeetCode / HackerRank). Needs `python` installed; if it is missing the tab shows an install hint.
- **Fixed, hidden test cases.** The first examples are shown; the rest (edge cases: zero, negatives, empty, huge, slow-if-naive) report pass/fail only, so only a general solution passes. A program that never reads its input is rejected.
- **Unlocking.** A level opens the next one once it passes in Python. Progress is kept by the app, not the page.
- **Syntax icon** (documentation icon beside the tabs) opens a Python syntax cheat sheet.

## 1.2.3 (2026-12-10)

### Sign-in
- **Sign-in at every start.** The app no longer restores an earlier sign-in: the first screen is always the sign-in.
- **No internet, no sign-in.** The sign-in screen first checks the connection (a running timer shows it is working). While the computer is offline it shows *No internet connection* with a **Try again** button instead of the form, and carries on by itself when the connection returns. The check reads Windows' own network status, so it answers at once and sends nothing. Signing in and creating an account are also refused while offline.
- **Create account is offered only until the one user account exists.**
- **New Admin sign-in** ID and password for this build.
- Fixed a start-up error in the Work Manager window (the Settings tabs were treated as service tabs) that stopped the page from starting.

### Privacy
- **Screenshot and screen-share proof.** Every window of the app, the Companion included, is hidden from screenshots and screen sharing. It is on by default; the developer can turn it off in Settings, General, **Privacy** (Developer mode only).

## 1.2.2 (2026-12-09)

### Work Manager
- **Refresh shows how long it has been running.** While a sync runs the button reads *Refreshing… 12s* and counts up, so a slow sync can be told from a stuck one; after a minute its tooltip says it is taking longer than usual.

### Updates
- **The app now knows its real version.** It compared itself as 1.0.0 whatever was installed, so Settings showed v1.0.0 and kept offering an update that was already installed. The release script now refuses to build if the two version numbers differ.
- **Updating stops the background Work Manager first** so the silent installer can replace its file too. If a card is running, the update waits and says so.

## 1.2.1 (2026-12-09)

### Work Manager
- **No typing for types and states**: the pickers under Settings, Work Manager, Work items are dropdown-only. Until *Fetch from board* has worked (token saved, organization and project set) the dropdowns are disabled; names are never typed by hand.
- **Work priority applies in Auto mode only.** In Manual mode you choose which cards to start, so the priority types and states are not used; the table shows the priority order only in Auto mode.
- **Choose what Claude gets from the card** (Settings, Work Manager, Work items): tick *Description* and *Acceptance criteria* (on by default), *Links*, *Comments* and *Attachments* (off by default). For attachments, pick the file types to use (PDF, pictures, TXT, EML, CSV, JSON and more) from a dropdown. Attachments are downloaded with your read-only sign-in (max 5 files, 10 MB each, 25 MB in all) and handed to Claude as local files; the token is never shown to Claude, only this organization's attachment addresses are fetched, file contents must match their type, and the files are deleted when the card is done. Comments, links and files are marked as untrusted data in the prompt.

### YouTube (was Music)
- **The Music service is now YouTube, and it is YouTube itself.** The tab shows youtube.com inside the window, so you search and watch anything there, with no API key and nothing blocked (ads and sign-in work as on YouTube). *Hide video* keeps it playing while only the title of what is playing is shown, *Show video* brings it back, *Home* returns to the front page and *Stop* closes it. The old in-app search and playlist are gone, and with them the need for a YouTube API key.

## 1.2.0 (2026-12-09)

### Work Manager
- **Sync runs on its own thread**, so a long Claude run no longer freezes NEXT SYNC / LAST SYNC, delays the Refresh button, or stops board details (comments, links, attachments) from updating. Refresh is picked up within about a second, and the page re-reads a few times afterwards so the new data and sync time appear straight away. NEXT SYNC shows "Syncing…" at zero.
- **Work item details open in a modal** instead of the side panel: card details, description, attachments, links, comments, then the Claude session (answer box while it waits for you; read-only once it is closed or the card is done). Close with ✕, Esc or a click outside.

- **Skip replaces Remove**: a skipped card is marked Skipped and sits at the bottom of the list. Cards are never deleted from the list, and cards removed in earlier versions show again as Skipped.
- **Retry from scratch is gone** from the card details.
- **Refresh shows every card**: it clears the table filters and redraws the full list; the 300-card cap is gone.
- **Work item types and states are picked from the board**: Settings, Work Manager, Work items has a *Fetch from board* button (it also runs once when Settings opens). Work item types, States to show and States to work on each get a "Select … to add…" dropdown filled from Azure DevOps, and what you pick appears as removable chips. The states on offer follow the chosen types. If the board can't be reached, a name can still be typed and added with Enter.
- **Code graph branch list shows plain branches only** (Master, Develop, testing and the like). Per-card branches such as `273743/story` or `bug/7838`, and any name with a slash, dash, dot or other special character, are no longer offered, so a graph update targets the real branch.
- **Work priority**: Settings, Work Manager, Work items has *Priority work item types* and *Priority states*. Cards are worked in that order (types first, then states, each in chip order), so a Story in Dev Doing can go before a New Bug. The table lists waiting cards in the same order. Leave both empty to keep the usual order.
- **Token use in the card details**: the Claude session section shows input, output and total tokens for that session, read from its transcript on this computer (no tokens used). Input includes cached tokens, which are listed separately.
- **Release notes are visible to the Developer only**, on the Documentation page. Settings, Updates no longer shows them.

## 1.1.0 (2026-12-09)

### Security and sign-in
- **Self-lock**: the app now detects a debugger attached, bundled-binary tampering, known analysis tools running, or five wrong sign-ins in a row, and locks this computer until a per-machine unlock key is entered. A hidden Developer mode can generate that key locally. Off by default until configured.
- **Admin role**: alongside Developer (full access) and the one user account, a new Admin role can unlock a locked computer and delete app data, and gets Music and the Companion like Developer.
- **Sign-in now lasts the rest of the calendar day** across app restarts on the same machine, instead of asking at every launch; a new day always asks again.

### Companion (Mimi)
- Music, card updates, app-update mentions and chat are now four independent switches in Settings, Companion. Card updates and app updates are on by default; music and chat start off.
- The companion overlay no longer reopens on its own with yesterday's on/off state after a restart.
- Fixed a rare race that could open two Work Manager windows at once.

### Work Manager
- States to show and states to work on can be fetched straight from the Azure DevOps board and picked with checkboxes, instead of typed in by hand with a delimiter.
- Removed the separate Environment field row from Settings (still saved automatically).

### Other
- Clearer YouTube API errors: shows Google's own rejection reason and flags Application-restriction settings that block a desktop app.
- Added a proprietary LICENSE; this software may not be used, copied or distributed without written permission.

## 1.0.0 (2026-12-08)

First release of **Work Management**.

### Work Manager
- Syncs your Azure DevOps cards, then works them with Claude on a branch in your repos: it commits locally, pushes only that card's branch, and can open a pull request (off by default; it never merges).
- **Manual** card selection by default (press **Start** on a card), or **Auto**. Actions are **Start**, **Stop** and **Remove**; statuses read Completed, Needs your input, Skipped and Failed. Starts, stops, removals and retries are logged in the summary file.
- A **filter bar** (search, Type, ADO state, Development) with removable chips, a single **sync box** (Next Sync, Last Sync, My Work Items, Refresh, ADO board), and a card list that never overflows.
- **Card details** show everything the board has: tags, assignee, priority, area and iteration, linked pull requests, branches and commits, attachments, hyperlinks, related items and comments.
- **Session view**: what Claude said, the steps it took and your answers, while the card runs and afterwards, plus the session ID and a **Copy command** (`claude --resume <id>`). Read from the session file on this computer, so it uses no extra tokens. Running cards have **Stop**; a waiting card has an answer box.
- **End idle sessions after** (Settings, Work Manager): a card waiting for your answer closes its session after the time you choose (Minutes, Hours, Days or Never; default 1 hour), then becomes read-only. Completed and Failed cards are read-only too; resume them outside the app.
- **Summary file**: choose the folder (created if missing) and a name format such as `DD-MM-YYYY.txt`; a new name carries the previous file's cards forward. A finished card's summary is built from git, with no extra model call.
- **Code graph** (Graphify): choose a graph folder, how to build (a command you can change, or Claude) and any number of repo and branch pairs. The Work Manager window shows when each pair was last updated, which one is updating now, and an **Update graph** button. Updates run only while no card is working, cards wait while a graph updates, and each branch is built from its own copy so your repos are never touched.
- Saving an Azure DevOps token checks that it is read-only; a token that can write is refused. A detailed error log is kept for Work Manager failures.

### App
- **Sign-in at every start**: one sign-in for two groups. The built-in developer ID and password unlock Developer mode; the one user account (username or email and password, stored as a salted hash in the app data folder) is the normal view. On the first start the screen offers **Create an account** until the user exists. The developer can change the user and reset the password in Settings, Account.
- **Developer mode** keeps the desktop Companion, the music player, the Collage view, the default view and service settings and **Delete app data** hidden everywhere until the developer signs in.
- **Documentation** page with per-feature "If something goes wrong" checks and these release notes; the version is always shown in the footer.
- Themes (Graphite & Teal, Arctic Light, Forest, Midnight Plum); the WM logo, the tray icon and the window icon follow the chosen theme.
- Protection for the pages: minified scripts with no source maps, no right-click or inspect shortcuts, and every sign-in-gated action checked again in the app's Rust code.
- Settings open as a layer inside the Work Manager window. Update checking with SHA-256 verification, and **Delete app data**.
- The Work Manager starts with the app once setup is complete.
