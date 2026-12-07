//! Post-checks, run by code after Claude finishes. Claude's own claims are never trusted.
//! Order: (1) global safety -> (2) STATUS QUESTION -> (3) branch checks. Only a clean pass reaches the push.
use crate::claude::Reply;
use crate::config::{Config, RepoCfg};
use crate::gitops::{self, Snapshot};
use crate::guard::{base_branch, Plan};
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub struct Verdict {
    pub state: &'static str, // Done | NeedsInput | Failed | Skipped (Done = safe to push)
    pub reason: String,
    pub base: Option<String>,
    pub note: String,
}

fn verdict(state: &'static str, reason: impl Into<String>) -> Verdict {
    Verdict { state, reason: reason.into(), base: None, note: String::new() }
}

pub fn find_repo<'a>(cfg: &'a Config, name: &str) -> Option<&'a RepoCfg> {
    let want = name.trim().to_lowercase();
    cfg.repos.values().find(|r| r.name.to_lowercase() == want)
}

/// Protected branches are checked in EVERY configured repo; repos other than the reported one must be untouched.
pub fn global_checks(cfg: &Config, before: &BTreeMap<String, Snapshot>, after: &BTreeMap<String, Snapshot>, chosen: Option<&str>) -> Option<String> {
    for name in cfg.repos.keys() {
        let (b, a) = (before.get(name)?, after.get(name)?);
        let (bp, ap) = (b.protected(), a.protected());
        if bp != ap {
            let changed: Vec<_> = bp.keys().filter(|k| bp[*k] != ap[*k]).cloned().collect();
            return Some(format!("protected branch changed in {name}: {}", changed.join(", ")));
        }
        if chosen.map_or(false, |c| c != name) && (b.head_sha != a.head_sha || b.head_ref != a.head_ref || b.local != a.local) {
            return Some(format!("unexpected change in repo {name} (not the repo reported)"));
        }
    }
    None
}

fn moved_other(b: &Snapshot, a: &Snapshot, branch: &str) -> Vec<String> {
    let keys: BTreeSet<&String> = a.local.keys().chain(b.local.keys()).collect();
    keys.into_iter().filter(|k| k.as_str() != branch && a.local.get(*k) != b.local.get(*k)).cloned().collect()
}

pub fn evaluate(cfg: &Config, plan: &Plan, reply: Option<&Reply>, before: &BTreeMap<String, Snapshot>, after: &BTreeMap<String, Snapshot>) -> Verdict {
    let repo = reply.and_then(|r| find_repo(cfg, &r.repo));
    if let Some(bad) = global_checks(cfg, before, after, repo.map(|r| r.name.as_str())) {
        return verdict("Failed", bad);
    }
    let Some(reply) = reply else { return verdict("Failed", "reply did not end with valid REPO: and STATUS: lines") };
    let Some(repo) = repo else { return verdict("Failed", format!("unknown repo reported: {}", crate::util::quoted(&reply.repo))) };
    if reply.status == "QUESTION" {
        return verdict("NeedsInput", reply.summary.clone());
    }
    let (b, a, path, branch) = (&before[&repo.name], &after[&repo.name], repo.path.as_str(), plan.branch.as_str());
    let existing: HashSet<String> = b.local.keys().cloned().collect();
    let base = match base_branch(&plan.env.effective, &repo.kind, Some(&existing)) {
        Ok(x) => x,
        Err(e) => return verdict("Skipped", e.0),
    };
    let existed = b.local.contains_key(branch);
    let base_sha = &b.local[&base];
    let problem: Option<String> = if !a.local.contains_key(branch) {
        let others: Vec<_> = a.local.keys().filter(|k| !b.local.contains_key(*k)).cloned().collect();
        Some(format!("branch '{branch}' does not exist in {}", repo.name)
            + &if others.is_empty() { String::new() } else { format!(" (new branches found: {})", others.join(", ")) })
    } else if !moved_other(b, a, branch).is_empty() {
        Some(format!("other branches changed in {}: {}", repo.name, moved_other(b, a, branch).join(", ")))
    } else if !gitops::is_ancestor(path, base_sha, branch) {
        Some(format!("branch '{branch}' does not descend from {base} @ {}", &base_sha[..10.min(base_sha.len())]))
    } else if existed && a.local[branch] == b.local[branch] {
        Some(format!("existing branch '{branch}' received no new commits"))
    } else if gitops::count_commits(path, base_sha, branch).unwrap_or(0) < 1 {
        Some(format!("branch '{branch}' has no commits beyond {base}"))
    } else if b.remote.get(branch).map_or(false, |r| !gitops::is_ancestor(path, r, branch)) {
        Some(format!("origin/{branch} exists and has diverged from the local branch"))
    } else {
        None
    };
    if let Some(p) = problem {
        // an already-existing branch that no longer passes is Skipped with a note, not Failed
        return Verdict { state: if existed { "Skipped" } else { "Failed" }, reason: p, base: Some(base), note: String::new() };
    }
    let mut notes = vec![];
    if !a.clean {
        notes.push("uncommitted changes were left in the working tree".to_string());
    }
    if let Some(rb) = b.remote.get(&base) {
        if rb != base_sha {
            let n = gitops::git(path, &["rev-list", "--count", &format!("{base_sha}..{rb}")], false).unwrap_or_default();
            notes.push(format!("local {base} was {n} commit(s) behind origin/{base} when work started"));
        }
    }
    Verdict { state: "Done", reason: String::new(), base: Some(base), note: notes.join("; ") }
}
