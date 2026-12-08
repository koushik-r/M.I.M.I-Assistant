use crate::guard::PROTECTED_BRANCHES;
use crate::util::run_capture;
use anyhow::{anyhow, bail, Result};
use regex::Regex;
use std::collections::BTreeMap;
use std::process::Command;
use std::sync::LazyLock;
use std::time::Duration;

static BRANCH_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(story|defect|bug|issue)/[0-9]+(-[a-z0-9]+(-[a-z0-9]+)*)?$").unwrap());
static CRED_URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(://)[^/@\s]+@").unwrap());

pub fn scrub(text: &str) -> String {
    CRED_URL.replace_all(text, "${1}***@").into_owned()
}

fn cmd(path: &str, args: &[&str]) -> Command {
    let mut c = Command::new("git");
    c.arg("-C").arg(path).args(args).env("GIT_TERMINAL_PROMPT", "0").env("GCM_INTERACTIVE", "never");
    c
}

fn run(path: &str, args: &[&str], timeout: u64) -> Result<(i32, String, String)> {
    run_capture(&mut cmd(path, args), Duration::from_secs(timeout))
}

pub fn git(path: &str, args: &[&str], check: bool) -> Result<String> {
    git_t(path, args, check, 300)
}

pub fn git_t(path: &str, args: &[&str], check: bool, timeout: u64) -> Result<String> {
    let (code, out, err) = run(path, args, timeout)?;
    if check && code != 0 {
        let msg = if err.trim().is_empty() { &out } else { &err };
        let line = msg.trim().lines().last().map(String::from).unwrap_or_else(|| format!("git {} failed ({code})", args.first().unwrap_or(&"")));
        bail!("{}", scrub(&line));
    }
    Ok(out.trim().to_string())
}

pub fn ok(path: &str, args: &[&str]) -> bool {
    run(path, args, 300).map(|r| r.0 == 0).unwrap_or(false)
}

#[derive(Default, Clone, Debug)]
pub struct Snapshot {
    pub head_ref: String,
    pub head_sha: String,
    pub local: BTreeMap<String, String>,
    pub remote: BTreeMap<String, String>,
    pub clean: bool,
}

impl Snapshot {
    pub fn protected(&self) -> BTreeMap<String, Option<String>> {
        let mut d = BTreeMap::new();
        for b in PROTECTED_BRANCHES {
            d.insert(format!("local:{b}"), self.local.get(b).cloned());
            d.insert(format!("origin:{b}"), self.remote.get(b).cloned());
        }
        d
    }
}

pub fn branches_for_card(path: &str, number: i64) -> Vec<String> {
    let num = number.to_string();
    let standalone = |name: &str| {
        name.match_indices(&num).any(|(i, _)| {
            let before = name[..i].chars().next_back().map_or(true, |c| !c.is_ascii_digit());
            let after = name[i + num.len()..].chars().next().map_or(true, |c| !c.is_ascii_digit());
            before && after
        })
    };
    let out = git(path, &["for-each-ref", "--format=%(refname)", "refs/heads", "refs/remotes/origin"], false).unwrap_or_default();
    let mut found = vec![];
    for r in out.lines() {
        let name = if let Some(n) = r.strip_prefix("refs/remotes/origin/") {
            if n == "HEAD" { continue; }
            format!("origin/{n}")
        } else {
            r.strip_prefix("refs/heads/").unwrap_or(r).to_string()
        };
        if standalone(&name) {
            found.push(name);
        }
    }
    found
}

pub fn fetch(path: &str) -> Option<String> {
    match git_t(path, &["fetch", "--quiet", "origin"], true, 300) {
        Ok(_) => None,
        Err(e) => Some(e.to_string()).filter(|s| !s.is_empty()).or_else(|| Some("fetch timed out".into())),
    }
}

pub fn snapshot(path: &str) -> Result<Snapshot> {
    let mut s = Snapshot {
        head_ref: git(path, &["symbolic-ref", "-q", "HEAD"], false)?,
        head_sha: git(path, &["rev-parse", "-q", "--verify", "HEAD"], false)?,
        ..Default::default()
    };
    let out = git(path, &["for-each-ref", "--format=%(refname)%09%(objectname)", "refs/heads", "refs/remotes/origin"], true)?;
    for line in out.lines() {
        let (r, sha) = line.split_once('\t').ok_or_else(|| anyhow!("unexpected git output: {line}"))?;
        if let Some(b) = r.strip_prefix("refs/heads/") {
            s.local.insert(b.to_string(), sha.to_string());
        } else if let Some(b) = r.strip_prefix("refs/remotes/origin/") {
            if !r.ends_with("/HEAD") {
                s.remote.insert(b.to_string(), sha.to_string());
            }
        }
    }
    s.clean = git(path, &["status", "--porcelain"], true)?.is_empty();
    Ok(s)
}

pub fn is_ancestor(path: &str, ancestor: &str, descendant: &str) -> bool {
    ok(path, &["merge-base", "--is-ancestor", ancestor, descendant])
}

pub fn count_commits(path: &str, base_sha: &str, branch: &str) -> Result<i64> {
    Ok(git(path, &["rev-list", "--count", &format!("{base_sha}..refs/heads/{branch}")], true)?.parse()?)
}

/// A plain description of a finished branch, built from git alone (no model call): its commit subjects and how many files changed.
pub fn branch_summary(path: &str, base: &str, branch: &str) -> Option<String> {
    let (b, h) = (format!("refs/heads/{base}"), format!("refs/heads/{branch}"));
    let subjects = git(path, &["log", "--format=%s", "--max-count=10", "--reverse", &format!("{b}..{h}")], false).ok()?;
    let subjects: Vec<&str> = subjects.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    if subjects.is_empty() { return None; }
    let files = git(path, &["diff", "--name-only", &format!("{b}...{h}")], false).map(|o| o.lines().count()).unwrap_or(0);
    Some(format!("{} commit(s), {} file(s) changed: {}", subjects.len(), files, subjects.join("; ")))
}

pub fn push_branch(path: &str, branch: &str) -> Result<()> {
    if !BRANCH_RE.is_match(branch) || PROTECTED_BRANCHES.contains(&branch) {
        bail!("refusing to push unexpected branch name: {}", crate::util::quoted(branch));
    }
    let r = format!("refs/heads/{branch}");
    git_t(path, &["push", "--no-verify", "origin", &format!("{r}:{r}")], true, 600)?;
    Ok(())
}
