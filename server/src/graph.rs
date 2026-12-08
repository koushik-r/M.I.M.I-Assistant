//! The code graph (Graphify): keeps a graph of chosen repos and branches up to date so Claude can read the code base cheaply.
//! The settings live in `graph.json` in the data folder (written by the app's Settings page); the progress is written to
//! `graph_state.json`, which the Work Manager window shows. A build never touches the repos that cards use: each repo and
//! branch is checked out into its own detached git worktree under the graph root, and the graph is built from there.
use crate::config::Config;
use crate::queue::Queue;
use crate::util::{epoch_secs, RunLock, Running, Waited};
use crate::{info, warn};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

static BUSY: AtomicBool = AtomicBool::new(false);
const TIMEOUT_MIN: u64 = 60;
pub const DEFAULT_BUILD: &str = "graphify extract {path} --code-only";
pub const DEFAULT_UPDATE: &str = "graphify update {path}";
const CLAUDE_PROMPT: &str = "Build or refresh the code graph for the code in the current folder with the graphify tool. If the graph output folder (see the GRAPHIFY_OUT environment variable) has no graph.json yet, run `graphify extract . --code-only`; otherwise run `graphify update .`. Do not edit, create or delete any source file. Reply with one short line saying what you ran and whether it worked.";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GraphCfg {
    pub root: String,
    pub method: String, // command | claude
    pub build_command: String,
    pub update_command: String,
    pub targets: Vec<(String, String)>, // repo name, branch
}

pub fn load(cfg: &Config) -> GraphCfg {
    let v: Value = std::fs::read_to_string(cfg.data_dir.join("graph.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    let s = |k: &str| v[k].as_str().unwrap_or("").trim().to_string();
    let or = |x: String, d: &str| if x.is_empty() { d.to_string() } else { x };
    GraphCfg {
        root: s("root"),
        method: if s("method") == "claude" { "claude".into() } else { "command".into() },
        build_command: or(s("buildCommand"), DEFAULT_BUILD),
        update_command: or(s("updateCommand"), DEFAULT_UPDATE),
        targets: v["targets"].as_array().map(|a| a.iter().filter_map(|t| {
            let (r, b) = (t["repo"].as_str()?.trim(), t["branch"].as_str()?.trim());
            if r.is_empty() || b.is_empty() { None } else { Some((r.to_string(), b.to_string())) }
        }).collect()).unwrap_or_default(),
    }
}

/// A folder-name-safe version of a repo or branch name.
fn slug(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' }).collect();
    let t = t.trim_matches('.').to_string();
    if t.is_empty() { "_".into() } else { t }
}

/// "graphify update {path}" -> ["graphify", "update", "<path>"]. Words are split on spaces; no shell is involved.
fn split_command(template: &str, path: &str) -> Vec<String> {
    template.split_whitespace().map(|w| w.replace("{path}", path)).collect()
}

fn state_path(cfg: &Config) -> PathBuf { cfg.data_dir.join("graph_state.json") }
fn read_state(cfg: &Config) -> Value {
    std::fs::read_to_string(state_path(cfg)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_else(|| json!({}))
}
fn write_state(cfg: &Config, v: &Value) { let _ = crate::util::atomic_write(&state_path(cfg), &v.to_string()); }

/// Marks one target's result, keeping the others' last-updated times.
fn record(state: &mut Value, repo: &str, branch: &str, ok: bool, message: &str) {
    let list = state["targets"].as_array().cloned().unwrap_or_default();
    let mut found = false;
    let mut out: Vec<Value> = list.into_iter().map(|mut t| {
        if t["repo"] == repo && t["branch"] == branch {
            found = true;
            if ok { t["last_ok"] = json!(epoch_secs()); }
            t["ok"] = json!(ok); t["message"] = json!(message); t["last_try"] = json!(epoch_secs());
        }
        t
    }).collect();
    if !found { out.push(json!({"repo": repo, "branch": branch, "last_ok": if ok { json!(epoch_secs()) } else { Value::Null }, "ok": ok, "message": message, "last_try": epoch_secs()})); }
    state["targets"] = json!(out);
}

fn rev_for(path: &str, branch: &str) -> Option<String> {
    for r in [format!("refs/remotes/origin/{branch}"), format!("refs/heads/{branch}")] {
        if crate::gitops::ok(path, &["rev-parse", "-q", "--verify", &r]) { return Some(r); }
    }
    None
}

fn ensure_worktree(repo_path: &str, wt: &Path, rev: &str) -> anyhow::Result<()> {
    let w = wt.to_string_lossy().into_owned();
    if wt.join(".git").exists() {
        crate::gitops::git(&w, &["checkout", "-f", "--detach", rev], true)?;
    } else {
        if let Some(p) = wt.parent() { std::fs::create_dir_all(p)?; }
        crate::gitops::git(repo_path, &["worktree", "prune"], false).ok();
        crate::gitops::git(repo_path, &["worktree", "add", "-f", "--detach", &w, rev], true)?;
    }
    Ok(())
}

fn run_tool(cmd: &mut Command, stdin: Option<String>) -> Result<String, String> {
    let mut run = Running::spawn(cmd, stdin).map_err(|e| format!("could not start: {e}"))?;
    match run.wait(Instant::now() + Duration::from_secs(TIMEOUT_MIN * 60), || false) {
        Waited::Exited(0) => Ok(run.output().0),
        Waited::Exited(c) => { let (o, e) = run.output(); Err(format!("exited {c}: {}", crate::util::tail_chars((if e.trim().is_empty() { o } else { e }).trim(), 300))) }
        _ => { run.kill_tree(); Err(format!("timed out after {TIMEOUT_MIN} min")) }
    }
}

fn build_one(cfg: &Config, g: &GraphCfg, repo: &str, branch: &str) -> Result<String, String> {
    let r = cfg.repos.get(repo).ok_or_else(|| format!("repo {repo} is not set up in this Work Manager"))?;
    if let Some(e) = crate::gitops::fetch(&r.path) { warn!("graph: fetch failed in {repo}: {e}"); }
    let rev = rev_for(&r.path, branch).ok_or_else(|| format!("branch {branch} was not found in {repo}"))?;
    let root = Path::new(&g.root);
    let wt = root.join(".worktrees").join(slug(repo)).join(slug(branch));
    ensure_worktree(&r.path, &wt, &rev).map_err(|e| format!("could not check out {branch}: {}", crate::gitops::scrub(&e.to_string())))?;
    let out = root.join(slug(repo)).join(slug(branch));
    std::fs::create_dir_all(&out).map_err(|e| format!("could not create {}: {e}", out.display()))?;
    let first = !out.join("graph.json").exists() && !out.join("graphify-out").join("graph.json").exists();
    let wt_s = wt.to_string_lossy().into_owned();
    if g.method == "claude" {
        let first_cmd = which::which(cfg.claude_command.first().map(String::as_str).unwrap_or("claude")).map_err(|_| "claude was not found".to_string())?;
        let mut c = Command::new(first_cmd);
        c.args(cfg.claude_command.iter().skip(1)).args(["-p", "--output-format", "text", "--permission-mode", "acceptEdits",
            "--allowed-tools", "Bash(graphify*),Read,Glob,Grep", "--disallowed-tools", "Edit,Write,MultiEdit,NotebookEdit,Bash(git*),Bash(curl*),Bash(wget*),WebFetch,WebSearch"])
            .current_dir(&wt).env("GRAPHIFY_OUT", &out).env_remove(&cfg.pat_env_var);
        return run_tool(&mut c, Some(CLAUDE_PROMPT.to_string())).map(|o| crate::util::head_chars(o.trim(), 200));
    }
    let words = split_command(if first { &g.build_command } else { &g.update_command }, &wt_s);
    let Some(prog) = words.first() else { return Err("the command is empty".into()) };
    let exe = which::which(prog).map_err(|_| format!("`{prog}` was not found. Install Graphify or set the command in Settings"))?;
    let mut c = Command::new(exe);
    c.args(&words[1..]).current_dir(&wt).env("GRAPHIFY_OUT", &out).env_remove(&cfg.pat_env_var);
    run_tool(&mut c, None).map(|_| if first { "built".to_string() } else { "updated".to_string() })
}

fn run_all(cfg: &Config, g: &GraphCfg) {
    let mut state = read_state(cfg);
    state["running"] = json!(true);
    state["started"] = json!(epoch_secs());
    for (repo, branch) in &g.targets {
        state["current"] = json!({"repo": repo, "branch": branch});
        write_state(cfg, &state);
        crate::snapshot::write_snapshot(cfg);
        info!("graph: updating {repo} @ {branch}");
        match build_one(cfg, g, repo, branch) {
            Ok(m) => record(&mut state, repo, branch, true, &m),
            Err(e) => { warn!("graph: {repo} @ {branch}: {e}"); record(&mut state, repo, branch, false, &crate::gitops::scrub(&e)); }
        }
    }
    state["running"] = json!(false);
    state["current"] = Value::Null;
    state["finished"] = json!(epoch_secs());
    write_state(cfg, &state);
    crate::snapshot::write_snapshot(cfg);
}

pub fn is_busy() -> bool { BUSY.load(Ordering::SeqCst) }

/// Called every tick of the Work Manager loop: starts an update when the window asked for one and no card is working.
pub fn tick(cfg: &Config, queue: &Queue) {
    let flag = cfg.data_dir.join("graph_now");
    if !flag.exists() || BUSY.load(Ordering::SeqCst) { return; }
    let _ = std::fs::remove_file(&flag);
    let g = load(cfg);
    let mut state = read_state(cfg);
    let mut refuse = |msg: &str| { state["message"] = json!(msg); write_state(cfg, &state); info!("graph: not started: {msg}"); };
    if g.root.is_empty() || !Path::new(&g.root).is_absolute() { return refuse("Set the graph folder in Settings first"); }
    if g.targets.is_empty() { return refuse("Add a repo and branch in Settings first"); }
    if queue.running().map(|r| !r.is_empty()).unwrap_or(true) { return refuse("A card is working, so the graph was not updated"); }
    let mut lock = RunLock::new(cfg.lock_path());
    if !lock.acquire() { return refuse("A card is working, so the graph was not updated"); }
    BUSY.store(true, Ordering::SeqCst);
    state["message"] = json!("");
    write_state(cfg, &state);
    let cfg = cfg.clone();
    std::thread::spawn(move || {
        run_all(&cfg, &g);
        drop(lock);                 // cards may start again
        BUSY.store(false, Ordering::SeqCst);
    });
}

/// What the Work Manager window shows next to the cards.
pub fn describe(cfg: &Config, card_running: bool) -> Value {
    let g = load(cfg);
    let state = read_state(cfg);
    let running = BUSY.load(Ordering::SeqCst) && state["running"] == true;
    let configured = !g.root.is_empty() && !g.targets.is_empty();
    let targets: Vec<Value> = g.targets.iter().map(|(r, b)| {
        let t = state["targets"].as_array().and_then(|a| a.iter().find(|t| t["repo"] == *r && t["branch"] == *b)).cloned().unwrap_or(Value::Null);
        json!({"repo": r, "branch": b, "last_ok": t["last_ok"], "ok": t["ok"], "message": t["message"]})
    }).collect();
    json!({
        "configured": configured, "running": running, "current": if running { state["current"].clone() } else { Value::Null },
        "targets": targets, "message": state["message"], "method": g.method,
        "can_update": configured && !running && !card_running,
        "why_not": if !configured { "Set the graph folder and add a repo and branch in Settings" } else if running { "The graph is updating" } else if card_running { "A card is working" } else { "" },
        "now": epoch_secs(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_become_safe_folders() {
        assert_eq!(slug("feature/Login v2"), "feature_Login_v2");
        assert_eq!(slug(".."), "_");
        assert_eq!(slug("release-1.2"), "release-1.2");
    }
    #[test]
    fn commands_are_split_without_a_shell() {
        assert_eq!(split_command(DEFAULT_UPDATE, "C:\\g\\a"), ["graphify", "update", "C:\\g\\a"]);
        assert_eq!(split_command("  tool   {path} --x ", "p"), ["tool", "p", "--x"]);
    }
    #[test]
    fn a_branch_is_checked_out_into_its_own_copy_and_moved_on_update() {
        let base = std::env::temp_dir().join(format!("wm-graph-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let repo = base.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        let r = repo.to_string_lossy().into_owned();
        let g = |a: &[&str]| crate::gitops::git(&r, a, true).unwrap();
        g(&["init", "-q", "-b", "main"]);
        g(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "one"]);
        g(&["branch", "dev"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        g(&["add", "a.txt"]);
        g(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "two"]);
        assert!(rev_for(&r, "nope").is_none());
        let rev = rev_for(&r, "main").unwrap();
        let wt = base.join("g").join(".worktrees").join("repo").join("main");
        ensure_worktree(&r, &wt, &rev).unwrap();
        assert!(wt.join("a.txt").exists());
        ensure_worktree(&r, &wt, &rev_for(&r, "dev").unwrap()).unwrap();   // the same copy moves to another branch
        assert!(!wt.join("a.txt").exists());
        assert!(repo.join("a.txt").exists());                              // the real repo is untouched
        let _ = std::fs::remove_dir_all(&base);
    }
    #[test]
    fn results_keep_the_last_good_time() {
        let mut s = json!({});
        record(&mut s, "A", "main", true, "built");
        let good = s["targets"][0]["last_ok"].clone();
        record(&mut s, "A", "main", false, "boom");
        assert_eq!(s["targets"][0]["last_ok"], good);
        assert_eq!(s["targets"][0]["ok"], false);
        record(&mut s, "A", "dev", true, "built");
        assert_eq!(s["targets"].as_array().unwrap().len(), 2);
    }
}
