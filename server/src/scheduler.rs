//! Offline switch, manual mode, poller and queue gating: strict one-at-a-time processing, halt on any non-Done card,
//! crash recovery, and the long-running loop.
use crate::config::Config;
use crate::guard::plan_card;
use crate::queue::{Queue, Upd};
use crate::sources::CardSource;
use crate::summary::SummaryWriter;
use crate::util::{epoch_secs, RunLock};
use crate::{events, info, warn};
use anyhow::Result;
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::time::Duration;

// ------------------------------------------------------------ offline switch
/// The flag is a file: present means OFF. A missing file means ON, so a deleted flag cannot silently stop the automation.
pub fn switch_is_on(cfg: &Config) -> bool {
    !cfg.switch_path().exists()
}

pub fn set_switch(cfg: &Config, on: bool) -> std::io::Result<()> {
    if on {
        let _ = fs::remove_file(cfg.switch_path());
        Ok(())
    } else {
        fs::write(cfg.switch_path(), "off\n")
    }
}

// --------------------------------------------------------------- manual mode
pub fn get_mode(cfg: &Config) -> String {
    match fs::read_to_string(cfg.mode_path()).map(|s| s.trim().to_lowercase()) {
        Ok(v) if v == "auto" || v == "manual" => v,
        _ => cfg.queue_mode.clone(),
    }
}

pub fn set_mode(cfg: &Config, mode: &str) -> Result<()> {
    anyhow::ensure!(mode == "auto" || mode == "manual", "mode must be auto or manual");
    crate::util::atomic_write(&cfg.mode_path(), &format!("{mode}\n"))?;
    Ok(())
}

/// data/poll_minutes.txt (set from Mimi's Settings) wins over config queue.poll_interval_minutes.
pub fn get_poll_minutes(cfg: &Config) -> i64 {
    match fs::read_to_string(cfg.data_dir.join("poll_minutes.txt")).ok().and_then(|s| s.trim().parse::<i64>().ok()) {
        Some(v) if (1..=1440).contains(&v) => v,
        _ => cfg.poll_interval_minutes,
    }
}

fn sorted_entries(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut v: Vec<_> = fs::read_dir(dir).map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).collect()).unwrap_or_default();
    v.sort();
    v
}

/// Retry/skip/remove/answer requests from the companion: files named <card number>.<action>.
pub fn consume_actions(cfg: &Config, queue: &Queue) {
    let d = cfg.data_dir.join("actions");
    if !d.is_dir() {
        return;
    }
    for f in sorted_entries(&d) {
        let fname = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let (stem, kind) = fname.split_once('.').unwrap_or((&fname, ""));
        let Ok(n) = stem.parse::<i64>() else {
            let _ = fs::remove_file(&f);
            continue;
        };
        let res: Result<()> = match kind {
            "remove" => queue.remove(n).map(|_| ()),
            "stop" => continue, // picked up by the running Claude call itself; leave the file for it
            "answer" => {
                let text = fs::read(&f).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
                queue.give_answer(n, &text, &cfg.work_states)
            }
            "retry" => queue.requeue(n, &cfg.work_states),
            "skip" => queue.user_skip(n).map(|_| ()),
            _ => {
                let _ = fs::remove_file(&f);
                continue;
            }
        };
        match res {
            Ok(()) => info!("card {n}: {kind} requested by you"),
            Err(e) => info!("{kind} for card {n} ignored: {e}"),
        }
        let _ = fs::remove_file(&f);
    }
}

/// Apply approval files from the companion. A file for a card that cannot be approved is just dropped.
pub fn consume_approvals(cfg: &Config, queue: &Queue) {
    let d = cfg.approve_dir();
    if !d.is_dir() {
        return;
    }
    for f in sorted_entries(&d) {
        let fname = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let Ok(n) = fname.split('.').next().unwrap_or("").parse::<i64>() else {
            let _ = fs::remove_file(&f);
            continue;
        };
        let off = f.extension().map_or(false, |e| e == "off");
        match queue.approve(n, !off, &cfg.work_states) {
            Ok(()) => info!("card {n} {} by you", if off { "unapproved" } else { "approved" }),
            Err(e) => info!("approval for card {n} ignored: {e}"),
        }
        let _ = fs::remove_file(&f);
    }
}

// -------------------------------------------------------------------- poller
/// Fetch the cards and queue them (never starts work). `force` is for your manual 'Poll now'.
pub fn poll_once(cfg: &Config, queue: &Queue, source: &dyn CardSource, force: bool) -> Value {
    if !force && !switch_is_on(cfg) {
        info!("poll skipped: offline switch is OFF");
        return json!({"skipped": "switch off"});
    }
    let cards = match source.fetch() {
        Ok(c) => c,
        Err(e) => {
            warn!("poll failed: {e}");
            return json!({"error": e.to_string()});
        }
    };
    let (mut new, mut updated, mut known) = (0, 0, 0);
    for c in &cards {
        let r = match queue.ingest(c) {
            Ok(r) => r,
            Err(e) => {
                warn!("could not store card {}: {e}", c.number);
                return json!({"error": e.to_string()});
            }
        };
        match r {
            "new" => new += 1,
            "updated" => updated += 1,
            _ => known += 1,
        }
        if r != "known" {
            info!("card {} r{} {}: {}", c.number, c.revision, c.ty, r);
            events::emit(cfg, "queued", vec![("number", c.number.into()), ("type", c.ty.clone().into()), ("change", r.into())]);
        }
    }
    let seen: HashSet<i64> = cards.iter().map(|c| c.number).collect();
    if let Ok(gone) = queue.mark_off_board(&seen) {
        if gone > 0 {
            info!("{gone} queued card(s) no longer on the board; left alone");
        }
    }
    json!({"new": new, "updated": updated, "known": known})
}

pub fn poll_forever(cfg: &Config, queue: &Queue, source: &dyn CardSource) {
    loop {
        poll_once(cfg, queue, source, false);
        for _ in 0..cfg.poll_interval_minutes * 60 {
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}

// ------------------------------------------------------------ queue gating
fn raised_in(cfg: &Config, card: &crate::queue::CardRow) -> String {
    match plan_card(&card.ty, card.number, &card.title, card.environment.as_deref(), &cfg.default_environment_by_type) {
        Ok(p) => p.env.original,
        Err(_) => card.environment.clone().filter(|e| !e.is_empty()).unwrap_or_else(|| "not set".into()),
    }
}

/// A card left Running by a crash becomes Failed (and so halts the queue). Never touches a card whose run is genuinely alive.
pub fn startup_recovery(cfg: &Config, queue: &Queue, writer: &mut SummaryWriter) -> Result<usize> {
    let running = queue.running()?;
    if running.is_empty() {
        return Ok(0);
    }
    let lock = RunLock::new(cfg.lock_path());
    if lock.path.exists() && !lock.is_stale() {
        info!("a run is active (PID {:?}); crash recovery skipped", lock.holder());
        return Ok(0);
    }
    let _ = fs::remove_file(&lock.path);
    writer.run_started();
    let reason = "Interrupted: Work Manager stopped while card was Running";
    let mut n = 0;
    for r in &running {
        if queue.set_state(r.id, "Failed", Upd { expect: Some("Running"), reason: Some(reason), ..Default::default() })? {
            n += 1;
            let raised = raised_in(cfg, r);
            writer.card(&r.ty, r.number, &raised, r.branch.as_deref().unwrap_or(""), "Failed", reason, false);
            events::emit_result(cfg, r.number, &r.ty, "Failed", r.branch.as_deref(), reason, &raised);
            warn!("card {} was Running after a crash -> Failed", r.number);
        }
    }
    writer.run_ended();
    Ok(n)
}

/// Process queued cards strictly one at a time until the queue is empty, halted or switched off.
pub fn drain(cfg: &Config, queue: &Queue, writer: &mut SummaryWriter, check: &dyn Fn(i64) -> Option<Result<String>>) -> Result<Value> {
    if !switch_is_on(cfg) {
        return Ok(json!({"idle": "switch off"}));
    }
    startup_recovery(cfg, queue, writer)?;
    let mut result = Map::new();
    let mut processed: Vec<Value> = vec![];
    let mut blocked: Vec<Value> = vec![];
    result.insert("processed".into(), Value::Null); // reserves the key order of the printed result
    result.insert("halted_at".into(), Value::Null);
    let mut started = false;
    loop {
        if !switch_is_on(cfg) {
            // the card that was running has finished; now stop
            result.insert("stopped".into(), "switch off".into());
            break;
        }
        consume_actions(cfg, queue); // your Retry/Skip clicks from the companion
        let blockers = queue.blockers()?;
        if !blockers.is_empty() && cfg.on_block == "halt" {
            let b = &blockers[0];
            result.insert("halted_at".into(), b.number.into());
            if !started {
                info!("queue halted: card {} is {}; use 'queue resume', 'queue retry {}' or 'queue skip {}'", b.number, b.state, b.number, b.number);
            }
            break;
        }
        consume_approvals(cfg, queue);
        let Some(row) = queue.next_queued(get_mode(cfg) == "manual", &cfg.work_states)? else { break };
        // last look at Azure DevOps: never start a card that was closed or taken meanwhile
        match check(row.number) {
            Some(Err(e)) => {
                warn!("could not confirm card {} in Azure DevOps ({e}); not starting it", row.number);
                result.insert("stopped".into(), "state check failed".into());
                break;
            }
            Some(Ok(st)) if !st.is_empty() && !cfg.work_states.contains(&st) => {
                queue.set_ado_state(row.number, &st)?;
                info!("card {} is now '{}' in Azure DevOps; not starting it", row.number, st);
                continue;
            }
            _ => {}
        }
        if !started {
            writer.run_started();
            started = true;
        }
        let Some(state) = crate::worker::process_card(cfg, queue, &row, writer)? else {
            // lock held elsewhere / card no longer Queued
            result.insert("stopped".into(), "lock busy".into());
            break;
        };
        processed.push(json!([row.number, state]));
        if state != "Done" && !queue.blockers()?.is_empty() && cfg.on_block == "continue" {
            // the blocked card waits for you (Retry / Skip); the other cards carry on
            blocked.push(row.number.into());
            events::emit(cfg, "blocked", vec![("number", row.number.into()), ("state", state.into())]);
            continue;
        }
        if state != "Done" && !queue.blockers()?.is_empty() {
            // a card left alone (already has a PR/branch) blocks nothing
            result.insert("halted_at".into(), row.number.into());
            let label = writer.last_label.clone();
            for r in queue.all()? {
                if r.state == "Queued" {
                    writer.not_started(&r.ty, r.number, &raised_in(cfg, &r), &label);
                }
            }
            events::emit(cfg, "halted", vec![("number", row.number.into()), ("state", state.into())]);
            break;
        }
    }
    if started {
        writer.run_ended();
    }
    result.insert("processed".into(), processed.into());
    if !blocked.is_empty() {
        result.insert("blocked".into(), blocked.into());
    }
    Ok(Value::Object(result))
}

/// Heartbeat for the companion: is the loop alive, and when does it poll next. Best effort.
fn write_loop_state(cfg: &Config, next_poll: f64, last_poll: &Value) {
    let v = json!({"pid": std::process::id(), "next_poll": next_poll, "updated": epoch_secs(),
                   "interval_s": get_poll_minutes(cfg) * 60, "last_poll": last_poll});
    let _ = crate::util::atomic_write(&cfg.data_dir.join("loop_state.json"), &v.to_string());
}

fn last_poll_record(res: &Value) -> Value {
    json!({"at": epoch_secs(), "ok": res.get("error").is_none(), "error": res.get("error"),
           "new": res.get("new").and_then(|v| v.as_i64()).unwrap_or(0), "updated": res.get("updated").and_then(|v| v.as_i64()).unwrap_or(0)})
}

/// Poll every poll_interval_minutes, drain whenever the switch is ON and the queue is not halted.
pub fn run_loop(mut cfg: Config, queue: &Queue, source: &dyn CardSource, writer: &mut SummaryWriter, tick_seconds: u64) {
    let mut next_poll = 0.0_f64;
    let mut last_poll = Value::Null;
    let mut interval = get_poll_minutes(&cfg);
    loop {
        cfg = crate::services::refresh(&cfg); // services added/disabled in Mimi's Settings apply on the next tick
        let new_iv = get_poll_minutes(&cfg);
        if new_iv != interval {
            // changed in Settings: count from the last poll
            interval = new_iv;
            let base = last_poll.get("at").and_then(|a| a.as_f64()).unwrap_or_else(epoch_secs);
            if next_poll != 0.0 {
                next_poll = (base + interval as f64 * 60.0).max(epoch_secs());
            }
        }
        let poll_flag = cfg.data_dir.join("poll_now"); // your 'Poll now' click in Mimi
        if poll_flag.exists() {
            let _ = fs::remove_file(&poll_flag);
            let res = poll_once(&cfg, queue, source, true);
            last_poll = last_poll_record(&res);
            if switch_is_on(&cfg) {
                next_poll = epoch_secs() + get_poll_minutes(&cfg) as f64 * 60.0;
            }
        }
        // your clicks only change bookkeeping, so they apply even when the Work Manager is off
        consume_actions(&cfg, queue);
        consume_approvals(&cfg, queue);
        if switch_is_on(&cfg) {
            if epoch_secs() >= next_poll {
                next_poll = epoch_secs() + get_poll_minutes(&cfg) as f64 * 60.0;
                let res = poll_once(&cfg, queue, source, false);
                last_poll = last_poll_record(&res);
            }
            let check = |n: i64| source.current_state(n);
            if let Err(e) = drain(&cfg, queue, writer, &check) {
                // an unexpected error must not kill the loop; try again next tick
                warn!("run loop error: {e:#}");
            }
        }
        write_loop_state(&cfg, next_poll, &last_poll);
        crate::snapshot::write_snapshot(&cfg);
        std::thread::sleep(Duration::from_secs(tick_seconds));
    }
}
