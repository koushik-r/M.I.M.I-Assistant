use crate::attachments;
use crate::claude::{build_prompt, build_resume_prompt, parse_reply, run_claude, session_name};
use crate::config::Config;
use crate::guard::{plan_card, Plan};
use crate::postchecks::{evaluate, find_repo};
use crate::queue::{CardRow, Queue, Upd};
use crate::summary::SummaryWriter;
use crate::util::{now_iso, RunLock};
use crate::{events, gitops, info, snapshot};
use anyhow::Result;
use std::collections::BTreeMap;
use std::path::PathBuf;

pub struct Outcome {
    pub state: &'static str,
    pub reason: String,
    pub summary: String,
    pub repo: Option<String>,
    pub base: Option<String>,
    pub session_id: Option<String>,
    pub ack: bool,     // Skipped but not a problem: do not halt the queue
    pub needs: String, // for NeedsInput: ACCESS | CLARIFICATION | DETAILS | DECISION
}

impl Outcome {
    fn new(state: &'static str, reason: impl Into<String>) -> Self {
        Outcome { state, reason: reason.into(), summary: String::new(), repo: None, base: None, session_id: None, ack: false, needs: String::new() }
    }
}

fn refresh(cfg: &Config) {
    snapshot::write_snapshot(cfg);
}

fn already_handled(reason: String) -> Outcome {
    Outcome { ack: true, ..Outcome::new("Skipped", reason) }
}

fn run_phase(queue: &Queue, id: i64, phase: &str) -> Result<()> {
    queue.set_state(id, "Running", Upd { phase: Some(phase), ..Default::default() })?;
    Ok(())
}

fn execute(cfg: &Config, queue: &Queue, card: &CardRow, plan: &Plan) -> Result<Outcome> {
    let session = card.session_id.clone().filter(|s| !s.is_empty());
    let resuming = !card.answer.is_empty() && session.is_some();
    if !card.links.is_empty() {
        return Ok(already_handled(format!("Already has a {} linked in Azure DevOps; left alone", card.links)));
    }

    let mut before = BTreeMap::new();
    for (name, r) in &cfg.repos {
        if let Some(err) = gitops::fetch(&r.path) {
            crate::warn!("fetch failed in {}: {}", name, err);
        }
        let mut existing = gitops::branches_for_card(&r.path, card.number);
        if resuming {
            let own = format!("origin/{}", plan.branch);
            existing.retain(|b| *b != plan.branch && *b != own);
        }
        if !existing.is_empty() {
            let shown: Vec<_> = existing.iter().take(3).cloned().collect();
            return Ok(already_handled(format!("Already has a branch in {name}: {}; left alone", shown.join(", "))));
        }
        let snap = gitops::snapshot(&r.path)?;
        if !snap.clean {
            return Ok(Outcome::new("Failed", format!("repo {name} has uncommitted changes; refusing to start")));
        }
        before.insert(name.clone(), snap);
    }

    let (session_id, prompt) = if resuming {
        (session.unwrap(), build_resume_prompt(plan, &card.answer))
    } else {
        let got = if cfg.attach_context { Some(attachments::fetch_for_card(cfg, card)) } else { None };
        if let Some(g) = &got {
            if !g.files.is_empty() || !g.skipped.is_empty() { crate::info!("card {}: {} attachment(s) given to Claude, {} not included", card.number, g.files.len(), g.skipped.len()); }
        }
        (uuid::Uuid::new_v4().to_string(), build_prompt(cfg, plan, card, got.as_ref()))
    };
    let add_dirs: Vec<PathBuf> = { let d = attachments::dir_for(cfg, card.number); if cfg.attach_context && d.is_dir() { vec![d] } else { vec![] } };
    queue.set_state(card.id, "Running", Upd {
        session_id: Some(&session_id),
        answer: if resuming { Some("") } else { None },
        phase: Some("claude"),
        ..Default::default()
    })?;
    refresh(cfg);
    let stop_file: PathBuf = cfg.data_dir.join("actions").join(format!("{}.stop", card.number));
    let name = session_name(card);
    let res = match run_claude(cfg, &prompt, &session_id, Some(&name), &stop_file, resuming, &add_dirs) {
        Ok(r) => r,
        Err(e) => return Ok(Outcome { session_id: Some(session_id), ..Outcome::new("Failed", e.to_string()) }),
    };

    queue.set_state(card.id, "Running", Upd { output: Some(&crate::util::tail_chars(&res.text, 8000)), phase: Some("checking"), ..Default::default() })?;
    refresh(cfg); // kept for the dashboard's "what is done" panel

    let reply = parse_reply(&res.text);
    let mut after = BTreeMap::new();
    for (n, r) in &cfg.repos {
        after.insert(n.clone(), gitops::snapshot(&r.path)?);
    }
    let v = evaluate(cfg, plan, reply.as_ref(), &before, &after);
    let repo = reply.as_ref().map(|r| r.repo.clone());
    if v.state == "NeedsInput" {
        return Ok(Outcome {
            summary: v.reason, repo, session_id: Some(res.session_id),
            needs: reply.map(|r| r.needs).unwrap_or_default(),
            ..Outcome::new("NeedsInput", "")
        });
    }
    if v.state != "Done" {
        return Ok(Outcome { repo, base: v.base, session_id: Some(res.session_id), ..Outcome::new(v.state, v.reason) });
    }

    let reply = reply.expect("a Done verdict always has a reply");
    run_phase(queue, card.id, "pushing")?;
    refresh(cfg);
    let path = find_repo(cfg, &reply.repo).expect("evaluate found the repo").path.clone();
    if let Err(e) = gitops::push_branch(&path, &plan.branch) {
        return Ok(Outcome { repo, base: v.base, session_id: Some(res.session_id), ..Outcome::new("Failed", format!("push failed: {e}")) });
    }
    // Without a pull request there is nothing to write up: describe the branch from git instead of trusting a recap from the session.
    let from_git = if cfg.open_pr { None } else { v.base.as_deref().and_then(|b| gitops::branch_summary(&path, b, &plan.branch)) };
    let mut summary = from_git.unwrap_or(reply.summary) + &if v.note.is_empty() { String::new() } else { format!(" [{}]", v.note) };
    if cfg.open_pr {
        // The branch is pushed and verified. A pull request that cannot be opened is reported, but never fails the card.
        let note = match v.base.as_deref() {
            Some(base) => match crate::pullrequest::open(cfg, &path, &plan.branch, base, card.number, &card.title, &summary) {
                Ok(n) => n,
                Err(e) => format!("pull request not opened: {}", gitops::scrub(&e.to_string())),
            },
            None => "pull request not opened: base branch unknown".to_string(),
        };
        summary += &format!(" [{note}]");
    }
    Ok(Outcome { summary, repo, base: v.base, session_id: Some(res.session_id), ..Outcome::new("Done", "") })
}

pub fn process_card(cfg: &Config, queue: &Queue, card: &CardRow, writer: &mut SummaryWriter) -> Result<Option<String>> {
    let plan = match plan_card(&card.ty, card.number, &card.title, card.environment.as_deref(), &cfg.default_environment_by_type) {
        Ok(p) => p,
        Err(e) => return finish(cfg, queue, card, None, Outcome::new("Skipped", e.0), writer).map(Some),
    };
    let mut lock = RunLock::new(cfg.lock_path());
    if !lock.acquire() {
        info!("card {} not started: another run holds the lock", card.number);
        return Ok(None);
    }
    let started = queue.set_state(card.id, "Running", Upd {
        expect: Some("Queued"), branch: Some(&plan.branch), base_branch: plan.base.as_deref(),
        phase: Some("preparing"), run_at: Some(&now_iso()), ..Default::default()
    })?;
    if !started {
        return Ok(None);
    }
    events::emit(cfg, "started", vec![("number", card.number.into()), ("branch", plan.branch.clone().into())]);
    let out = match execute(cfg, queue, card, &plan) {
        Ok(o) => o,
        Err(e) => {
            crate::warn!("card {} crashed: {:#}", card.number, e);
            Outcome::new("Failed", format!("internal error: {e}"))
        }
    };
    finish(cfg, queue, card, Some(&plan), out, writer).map(Some)
}

fn finish(cfg: &Config, queue: &Queue, card: &CardRow, plan: Option<&Plan>, out: Outcome, writer: &mut SummaryWriter) -> Result<String> {
    let text = if out.state == "Done" || out.state == "NeedsInput" { out.summary.clone() } else { out.reason.clone() };
    fn opt(s: &str) -> Option<&str> {
        if s.is_empty() { None } else { Some(s) }
    }
    if out.state == "Failed" {
        crate::util::report_error(&cfg.data_dir, &format!("Card #{} failed", card.number),
            &format!("{} {}: {}\nReason: {}\nRepo: {}  Branch: {}\n\n{}", card.ty, card.number, card.title, out.reason, out.repo.as_deref().unwrap_or("-"), plan.map(|p| p.branch.as_str()).unwrap_or("-"), cfg.summary_for_log()));
    }
    queue.set_state(card.id, out.state, Upd {
        reason: opt(&out.reason), summary: opt(&out.summary), repo: out.repo.as_deref(), base_branch: out.base.as_deref(),
        session_id: out.session_id.as_deref(), needs: opt(&out.needs), phase: Some(""), ..Default::default()
    })?;
    if out.ack {
        queue.ack_blocker(card.id)?;
    }
    if out.state == "Done" { attachments::cleanup(cfg, card.number); }   // the downloaded files are not kept once the card is finished
    let mut raised = card.environment.clone().filter(|e| !e.is_empty()).unwrap_or_else(|| "not set".into());
    let mut worked_uat = false;
    let computed;
    let p = match plan {
        Some(p) => Some(p),
        None => {
            computed = plan_card(&card.ty, card.number, &card.title, card.environment.as_deref(), &cfg.default_environment_by_type).ok();
            computed.as_ref()
        }
    };
    if let Some(p) = p {
        raised = p.env.original.clone();
        worked_uat = p.env.production_to_uat;
    }
    let branch = plan.map(|p| p.branch.as_str());
    writer.card(&card.ty, card.number, &raised, branch.unwrap_or("-"), out.state, &text, worked_uat);
    events::emit_result(cfg, card.number, &card.ty, out.state, branch, &text, &raised);
    info!("card {} -> {} {}", card.number, out.state, crate::util::head_chars(&text, 120));
    Ok(out.state.to_string())
}
