//! Read-only queue view for the companion: queue_state.json, rewritten atomically.
//! The client reads the queue only through this file.
use crate::config::Config;
use crate::diagnose::explain;
use crate::gitops;
use crate::queue::{CardRow, Queue, REMOVED};
use crate::scheduler::{get_mode, get_poll_minutes};
use serde_json::{json, Value};

/// What is already done for a blocked card, read from its branch: commits, changed files, whether it was pushed.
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

fn build(cfg: &Config) -> anyhow::Result<Value> {
    let q = Queue::open(std::path::Path::new(&cfg.summary_file))?;
    let (svc, svc_note) = crate::services::describe(cfg);
    let blockers = q.blockers()?;
    let cards: Vec<Value> = q.all()?.iter().filter(|r| r.reason.as_deref() != Some(REMOVED)).map(|r| {
        let (label, action) = explain(&r.state, r.reason.as_deref().unwrap_or(""), r.summary.as_deref().unwrap_or(""), &r.needs);
        json!({
            "number": r.number, "type": r.ty, "title": r.title, "state": r.state, "branch": r.branch, "repo": r.repo,
            "reason": r.reason, "summary": r.summary, "approved": r.approved, "links": r.links,
            "updated_at": r.updated_at, "session_id": r.session_id, "ado_state": r.ado_state,
            "output": crate::util::tail_chars(&r.output, 4000), "answer_pending": !r.answer.is_empty(),
            "phase": r.phase, "run_at": r.run_at,
            "work": if r.state == "NeedsInput" || r.state == "Failed" { progress(cfg, r) } else { Value::Null },
            "workable": r.ado_state.is_empty() || cfg.work_states.contains(&r.ado_state),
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
        "work_states": cfg.work_states,
        "fetch_states": cfg.states,
        "on_block": cfg.on_block,
        "services": svc,
        "services_note": svc_note,
        "cards": cards,
    }))
}

pub fn write_snapshot(cfg: &Config) {
    // the companion is optional; it must never affect the queue
    if let Ok(v) = build(cfg) {
        let _ = crate::util::atomic_write(&cfg.snapshot_path(), &v.to_string());
    }
}
