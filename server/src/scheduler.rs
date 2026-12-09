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

pub fn get_poll_minutes(cfg: &Config) -> i64 {
    match fs::read_to_string(cfg.data_dir.join("poll_minutes.txt")).ok().and_then(|s| s.trim().parse::<i64>().ok()) {
        Some(v) if (1..=1440).contains(&v) => v,
        _ => cfg.poll_interval_minutes,
    }
}

/// Minutes a card may wait for your answer before its session is closed (0 = never). The Settings page can change it without a restart.
pub fn get_idle_minutes(cfg: &Config) -> i64 {
    match fs::read_to_string(cfg.data_dir.join("idle_timeout.txt")).ok().and_then(|s| s.trim().parse::<i64>().ok()) {
        Some(v) if (0..=525_600).contains(&v) => v,
        _ => cfg.idle_timeout_minutes,
    }
}

pub const CLOSED: &str = "closed";

/// Seconds since an ISO timestamp (None when it cannot be read).
pub fn age_secs(iso: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(iso).ok().map(|t| chrono::Utc::now().timestamp() - t.timestamp())
}

/// A waiting card is "open" until it has gone unanswered for the idle timeout.
pub fn is_closed(cfg: &Config, c: &crate::queue::CardRow) -> bool {
    if c.state != "NeedsInput" { return false; }
    if c.phase == CLOSED { return true; }
    let mins = get_idle_minutes(cfg);
    mins > 0 && age_secs(&c.updated_at).map_or(false, |a| a >= mins * 60)
}

/// Closes the session of every card that has waited too long for an answer, and says so in the summary file.
pub fn close_idle(cfg: &Config, queue: &Queue) {
    let Ok(all) = queue.all() else { return };
    for c in all.iter().filter(|c| c.state == "NeedsInput" && c.phase != CLOSED && is_closed(cfg, c)) {
        if queue.set_state(c.id, "NeedsInput", Upd { expect: Some("NeedsInput"), phase: Some(CLOSED), ..Default::default() }).unwrap_or(false) {
            info!("card {}: session closed after {} min without an answer", c.number, get_idle_minutes(cfg));
            SummaryWriter::new(&cfg.summary_file).action(c.number, &format!("Session closed after {} min without an answer; resume it outside the app to continue", get_idle_minutes(cfg)));
        }
    }
}

fn sorted_entries(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut v: Vec<_> = fs::read_dir(dir).map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).collect()).unwrap_or_default();
    v.sort();
    v
}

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
                if queue.all().map_or(false, |a| a.iter().any(|c| c.number == n && is_closed(cfg, c))) {
                    info!("card {n}: the answer was not used; its session is closed (resume it outside the app)");
                    let _ = fs::remove_file(&f);
                    continue;
                }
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
            Ok(()) => {
                info!("card {n}: {kind} requested by you");
                let what = match kind { "remove" => "Removed by you", "skip" => "Skipped by you", "retry" => "Retried by you", "answer" => "Answer sent by you", _ => "" };
                if !what.is_empty() { SummaryWriter::new(&cfg.summary_file).action(n, what); }
            }
            Err(e) => info!("{kind} for card {n} ignored: {e}"),
        }
        let _ = fs::remove_file(&f);
    }
}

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
            Ok(()) => {
                info!("card {n} {} by you", if off { "unapproved" } else { "approved" });
                SummaryWriter::new(&cfg.summary_file).action(n, if off { "Start cancelled by you" } else { "Started by you" });
            }
            Err(e) => info!("approval for card {n} ignored: {e}"),
        }
        let _ = fs::remove_file(&f);
    }
}

pub fn poll_once(cfg: &Config, queue: &Queue, source: &dyn CardSource, force: bool) -> Value {
    if !force && !switch_is_on(cfg) {
        info!("poll skipped: offline switch is OFF");
        return json!({"skipped": "switch off"});
    }
    let cards = match source.fetch() {
        Ok(c) => c,
        Err(e) => {
            warn!("poll failed: {e:#}");
            crate::util::report_error(&cfg.data_dir, "Poll of Azure DevOps failed", &format!("{e:#}\n\nQuery:\n  {}\n\n{}", crate::sources::describe_query(cfg), cfg.summary_for_log()));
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

fn raised_in(cfg: &Config, card: &crate::queue::CardRow) -> String {
    match plan_card(&card.ty, card.number, &card.title, card.environment.as_deref(), &cfg.default_environment_by_type) {
        Ok(p) => p.env.original,
        Err(_) => card.environment.clone().filter(|e| !e.is_empty()).unwrap_or_else(|| "not set".into()),
    }
}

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
            result.insert("stopped".into(), "switch off".into());
            break;
        }
        consume_actions(cfg, queue); // your Retry/Skip clicks from the companion
        close_idle(cfg, queue);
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
        if crate::graph::is_busy() { break; }   // the graph is updating; cards start again when it is done
        let Some(row) = queue.next_queued(get_mode(cfg) == "manual", &cfg.work_states, &cfg.priority_types, &cfg.priority_states)? else { break };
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
            result.insert("stopped".into(), "lock busy".into());
            break;
        };
        processed.push(json!([row.number, state]));
        if state != "Done" && !queue.blockers()?.is_empty() && cfg.on_block == "continue" {
            blocked.push(row.number.into());
            events::emit(cfg, "blocked", vec![("number", row.number.into()), ("state", state.into())]);
            continue;
        }
        if state != "Done" && !queue.blockers()?.is_empty() {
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

fn write_loop_state(cfg: &Config, next_poll: f64, last_poll: &Value) {
    let v = json!({"pid": std::process::id(), "next_poll": next_poll, "updated": epoch_secs(),
                   "interval_s": get_poll_minutes(cfg) * 60, "last_poll": last_poll});
    let _ = crate::util::atomic_write(&cfg.data_dir.join("loop_state.json"), &v.to_string());
}

fn last_poll_record(res: &Value) -> Value {
    json!({"at": epoch_secs(), "ok": res.get("error").is_none(), "error": res.get("error"),
           "new": res.get("new").and_then(|v| v.as_i64()).unwrap_or(0), "updated": res.get("updated").and_then(|v| v.as_i64()).unwrap_or(0)})
}

static SNAPSHOT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Both threads refresh the snapshot the app reads; one at a time so they never share the temp file.
fn snapshot(cfg: &Config) {
    let _g = SNAPSHOT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    crate::snapshot::write_snapshot(cfg);
}

/// Syncs with Azure DevOps on its own thread so a long Claude run (which blocks the main loop) never
/// freezes the sync clocks, delays the Refresh button, or stops the board details from updating.
fn poll_loop(mut cfg: Config, queue: &Queue, source: &dyn CardSource) {
    let mut next_poll = 0.0_f64;
    let mut last_poll = Value::Null;
    let mut interval = get_poll_minutes(&cfg);
    let mut n: u64 = 0;
    loop {
        if n % 10 == 0 {
            cfg = crate::services::refresh(&cfg); // services added/disabled in Settings apply within seconds
        }
        let mut changed = n % 5 == 0;       // keep the heartbeat in loop_state.json fresh
        let new_iv = get_poll_minutes(&cfg);
        if new_iv != interval {
            interval = new_iv;
            let base = last_poll.get("at").and_then(|a| a.as_f64()).unwrap_or_else(epoch_secs);
            if next_poll != 0.0 {
                next_poll = (base + interval as f64 * 60.0).max(epoch_secs());
            }
            changed = true;
        }
        let poll_flag = cfg.data_dir.join("poll_now"); // your 'Refresh' click in the app
        let mut polled = false;
        if poll_flag.exists() {
            let _ = fs::remove_file(&poll_flag);
            let res = poll_once(&cfg, queue, source, true);
            last_poll = last_poll_record(&res);
            if switch_is_on(&cfg) {
                next_poll = epoch_secs() + get_poll_minutes(&cfg) as f64 * 60.0;
            }
            polled = true;
        } else if switch_is_on(&cfg) && epoch_secs() >= next_poll {
            next_poll = epoch_secs() + get_poll_minutes(&cfg) as f64 * 60.0;
            let res = poll_once(&cfg, queue, source, false);
            last_poll = last_poll_record(&res);
            polled = true;
        }
        if polled || changed {
            write_loop_state(&cfg, next_poll, &last_poll);
        }
        if polled {
            snapshot(&cfg);
        }
        n += 1;
        std::thread::sleep(Duration::from_secs(1));
    }
}

pub fn run_loop(mut cfg: Config, queue: &Queue, source: &(dyn CardSource + Sync), writer: &mut SummaryWriter, tick_seconds: u64) {
    std::thread::scope(|scope| {
        let poll_cfg = cfg.clone();
        scope.spawn(move || poll_loop(poll_cfg, queue, source));
        loop {
            cfg = crate::services::refresh(&cfg); // services added/disabled in Settings apply on the next tick
            consume_actions(&cfg, queue);
            consume_approvals(&cfg, queue);
            close_idle(&cfg, queue);
            crate::graph::tick(&cfg, queue);
            if switch_is_on(&cfg) {
                let check = |n: i64| source.current_state(n);
                if let Err(e) = drain(&cfg, queue, writer, &check) {
                    warn!("run loop error: {e:#}");
                }
            }
            snapshot(&cfg);
            std::thread::sleep(Duration::from_secs(tick_seconds));
        }
    });
}
