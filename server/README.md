# Server: the Mimi Work Manager

A native Rust program (`mimi-work-manager.exe`). It polls Azure DevOps for the cards assigned to you, queues them in the summary file (`summary.txt`, no database) and
works them one at a time with headless Claude Code, then checks the result in git and pushes the one branch. The client
([`../client`](../client)) starts and stops it; you never need to run it by hand.

## Build and test
    powershell -File build-release.ps1     # hardened release build -> target\release\mimi-work-manager.exe
    cargo test                             # unit tests

## Commands
`mimi-work-manager [--config FILE] <command>`: `run [--loop]`, `poll`, `run-card N`, `queue list|status|resume|skip|retry|approve|unapprove`,
`switch on|off|status`, `mode auto|manual`, `plan`, `doctor [--online]`, `start`, `stop`, `companion ...`, `music ...`, `lock`.
Settings come from `%APPDATA%\Mimi\work-manager.json` and `services.json` (written by the client's Settings window), optionally over a
`config.yaml` ([`config.example.yaml`](config.example.yaml)). Secrets are never stored in files.

## Code map (`src/`)
| Area | Files |
| --- | --- |
| Entry, CLI | `main.rs` |
| Settings | `config.rs`, `services.rs`, `azauth.rs` |
| Queue and scheduling | `queue.rs` + `store.rs` (the queue lives in summary.txt), `scheduler.rs` (switch, manual mode, poller, queue gating, loop) |
| Working a card | `worker.rs`, `claude.rs` (prompt, run, parse reply), `guard.rs` (env/branch rules), `gitops.rs`, `postchecks.rs` |
| Azure DevOps | `sources.rs` |
| Reporting to the client | `snapshot.rs` (`queue_state.json`), `events.rs` (`events.jsonl`), `summary.rs`, `diagnose.rs` |
| Client control, start/stop | `companion.rs`, `doctor.rs` |
| Shared helpers | `util.rs` (lock, logging, child processes) |

## Safety rules (enforced in code, not by trusting Claude)
Claude may only commit locally; it cannot push, fetch, change config or reach the network. After each run the code verifies that no protected
branch (develop, staging, uat, master) moved, no other repo changed, and the new branch descends from the right base before pushing exactly that branch.
