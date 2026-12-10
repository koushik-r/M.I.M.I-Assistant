use crate::config::Config;
use crate::diagnose::explain;
use crate::gitops;
use crate::queue::{CardRow, Queue};
use crate::scheduler::{get_mode, get_poll_minutes};
use serde_json::{json, Value};

fn progress(cfg: &Config, r: &CardRow) -> Value {
    let Some(branch) = r.branch.as_deref().filter(|b| !b.is_empty()) else { return Value::Null };
    let git_ok = |p: &str, rf: &str| gitops::ok(p, &["rev-parse", "-q", "--verify", rf]);
    for repo in cfg.repos.values() {
        let p = repo.path.as_str();
        let rf = format!("refs/heads/{branch}");
        if !git_ok(p, &rf) {
            continue;
        }
        let candidates = [r.base_branch.as_deref().unwrap_or(""), "develop", "staging", "master", "uat"];
        let base = candidates.iter().find(|b| !b.is_empty() && git_ok(p, &format!("refs/heads/{b}")));
        let Some(base) = base else {
            return json!({"repo": repo.name, "base": "", "commits": [], "files": [], "file_count": 0, "uncommitted": 0, "pushed": false});
        };
        let base_ref = format!("refs/heads/{base}");
        let commits = gitops::git(p, &["log", "--format=%h %s", "--max-count=20", &format!("{base_ref}..{rf}")], false).unwrap_or_default();
        let files_out = gitops::git(p, &["diff", "--name-only", &format!("{base_ref}...{rf}")], false).unwrap_or_default();
        let files: Vec<&str> = files_out.lines().collect();
        let dirty = gitops::git(p, &["status", "--porcelain"], false).unwrap_or_default().lines().count();
        return json!({
            "repo": repo.name, "base": base, "commits": commits.lines().collect::<Vec<_>>(),
            "files": files.iter().take(30).collect::<Vec<_>>(), "file_count": files.len(), "uncommitted": dirty,
            "pushed": git_ok(p, &format!("refs/remotes/origin/{branch}")),
        });
    }
    Value::Null
}

/// live = Claude is working, waiting = open for your answer, closed = ended, read-only; resume outside the app.
fn session_state(cfg: &Config, r: &CardRow) -> &'static str {
    if r.session_id.as_deref().unwrap_or("").is_empty() { return "none"; }
    match r.state.as_str() {
        "Running" => "live",
        "NeedsInput" => if crate::scheduler::is_closed(cfg, r) { "closed" } else { "waiting" },
        _ => "closed",
    }
}

/// Seconds left before a waiting session closes (None when it is not waiting or the timeout is off).
fn closes_in(cfg: &Config, r: &CardRow) -> Value {
    let mins = crate::scheduler::get_idle_minutes(cfg);
    if r.state != "NeedsInput" || mins == 0 || crate::scheduler::is_closed(cfg, r) { return Value::Null; }
    crate::scheduler::age_secs(&r.updated_at).map_or(Value::Null, |a| json!((mins * 60 - a).max(0)))
}

fn build(cfg: &Config) -> anyhow::Result<Value> {
    let q = Queue::open(std::path::Path::new(&cfg.summary_file))?;
    let (svc, svc_note) = crate::services::describe(cfg);
    let blockers = q.blockers()?;
    let all = q.all()?;
    let recent_done: std::collections::HashSet<i64> = {   // git is asked only about the latest finished cards, so a long history stays cheap
        let mut d: Vec<&CardRow> = all.iter().filter(|r| r.state == "Done").collect();
        d.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        d.iter().take(15).map(|r| r.number).collect()
    };
    let cards: Vec<Value> = all.iter().map(|r| {
        let (label, action) = explain(&r.state, r.reason.as_deref().unwrap_or(""), r.summary.as_deref().unwrap_or(""), &r.needs);
        json!({
            "number": r.number, "type": r.ty, "title": r.title, "state": r.state, "branch": r.branch, "repo": r.repo,
            "reason": r.reason, "summary": r.summary, "approved": r.approved, "links": r.links,
            "updated_at": r.updated_at,
            "description": r.description.chars().take(6000).collect::<String>(), "acceptance": r.acceptance.chars().take(4000).collect::<String>(),
            "info": serde_json::from_str::<Value>(&r.info).unwrap_or(Value::Null), "session_id": r.session_id, "ado_state": r.ado_state,
            "output": crate::util::tail_chars(&r.output, 4000), "answer_pending": !r.answer.is_empty(),
            "phase": r.phase, "run_at": r.run_at,
            "work": if matches!(r.state.as_str(), "NeedsInput" | "Failed") || (r.state == "Done" && recent_done.contains(&r.number)) { progress(cfg, r) } else { Value::Null },
            "activity": match r.session_id.as_deref() { Some(id) if matches!(r.state.as_str(), "NeedsInput" | "Failed" | "Done" | "Running") => crate::activity::for_session(id), _ => vec![] },
            "workable": r.ado_state.is_empty() || cfg.work_states.contains(&r.ado_state),
            "session": session_state(cfg, r),
            "closes_in_s": closes_in(cfg, r),
            "tokens": match r.session_id.as_deref() { Some(id) if r.state != "Queued" => crate::activity::usage(id), _ => Value::Null },
            "live": match r.session_id.as_deref() { Some(id) if r.state != "Queued" => crate::activity::transcript(id), _ => vec![] },
            "waiting_for": label, "action": action.replace("<n>", &r.number.to_string()),
        })
    }).collect();
    Ok(json!({
        "ts": crate::util::now_iso(),
        "offline_switch_on": crate::scheduler::switch_is_on(cfg),
        "halted_at": blockers.first().map(|b| b.number),
        "mode": get_mode(cfg),
        "ado_url": cfg.ado_project_url(),
        "poll_interval_minutes": get_poll_minutes(cfg),
        "graph": crate::graph::describe(cfg, all.iter().any(|r| r.state == "Running")),
        "idle_timeout_minutes": crate::scheduler::get_idle_minutes(cfg),
        "work_states": cfg.work_states,
        "priority_types": cfg.priority_types,
        "priority_states": cfg.priority_states,
        "fetch_states": cfg.states,
        "on_block": cfg.on_block,
        "ai_provider": cfg.ai_provider,
        "services": svc,
        "services_note": svc_note,
        "cards": cards,
    }))
}

pub fn write_snapshot(cfg: &Config) {
    if let Ok(v) = build(cfg) {
        let _ = crate::util::atomic_write(&cfg.snapshot_path(), &v.to_string());
    }
}
