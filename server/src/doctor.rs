use crate::config::Config;
use crate::{companion, gitops, services};
use std::path::Path;

fn expected(kind: &str) -> [&'static str; 3] {
    if kind == "backend" { ["develop", "staging", "uat"] } else { ["develop", "master", "uat"] }
}

pub fn run_doctor(cfg: &Config, online: bool) -> Vec<(&'static str, String)> {
    let mut out: Vec<(&'static str, String)> = vec![];
    let (rows, note) = services::describe(cfg);
    if !note.is_empty() {
        out.push(("WARN", format!("services: {note}")));
    }
    for s in &rows {
        let problem = s["problem"].as_str().unwrap_or("");
        let enabled = s["enabled"].as_bool().unwrap_or(true);
        let name = s["name"].as_str().unwrap_or("");
        if !problem.is_empty() && enabled {
            out.push(("WARN", format!("service {name} (from {}) is skipped: {problem}", s["source"].as_str().unwrap_or(""))));
        } else if !enabled {
            out.push(("OK", format!("service {name}: disabled in Settings")));
        }
    }
    for r in cfg.repos.values() {
        if !Path::new(&r.path).join(".git").exists() {
            out.push(("FAIL", format!("{}: not a git work tree: {}", r.name, r.path)));
            continue;
        }
        let res = (|| -> anyhow::Result<()> {
            let remotes = gitops::git(&r.path, &["remote"], true)?;
            let has_origin = remotes.split_whitespace().any(|x| x == "origin");
            if !has_origin {
                out.push(("FAIL", format!("{}: no 'origin' remote (push would fail)", r.name)));
            }
            let snap = gitops::snapshot(&r.path)?;
            let missing: Vec<_> = expected(&r.kind).into_iter().filter(|b| !snap.local.contains_key(*b) && !snap.remote.contains_key(*b)).collect();
            if !missing.is_empty() {
                out.push(("WARN", format!("{} ({}): expected branch(es) not found: {}", r.name, r.kind, missing.join(", "))));
            }
            if !snap.clean {
                out.push(("FAIL", format!("{}: uncommitted changes (every run refuses to start while dirty)", r.name)));
            }
            if missing.is_empty() && snap.clean && has_origin {
                out.push(("OK", format!("{}: ok", r.name)));
            }
            Ok(())
        })();
        if let Err(e) = res {
            out.push(("FAIL", format!("{}: git error: {e}", r.name)));
        }
    }

    let (cmd, default_exe) = if cfg.ai_provider == "copilot" { (&cfg.copilot_command, "copilot") } else { (&cfg.claude_command, "claude") };
    let first = cmd.first().map(String::as_str).unwrap_or(default_exe);
    match which::which(first) {
        Ok(p) => out.push(("OK", format!("{} command found: {}", default_exe, p.display()))),
        Err(_) => out.push(("FAIL", format!("{} command not found on PATH: {first} (the AI assistant in Settings is {})", default_exe, cfg.ai_name()))),
    }
    match cfg.auth.as_str() {
        "az" => match crate::azauth::az_token() {
            Ok(_) => out.push(("OK", "auth: Microsoft sign-in via Azure CLI (az) works".into())),
            Err(e) => out.push(("FAIL", format!("auth: {e}"))),
        },
        "pat" => {
            let set = cfg.pat().is_ok();
            out.push((if set { "OK" } else { "FAIL" }, format!("PAT environment variable {} is {}", cfg.pat_env_var, if set { "set" } else { "NOT set" })));
        }
        other => out.push(("FAIL", format!("auth: unknown azure_devops.auth '{other}' (use 'pat' or 'az')"))),
    }
    let summary_dir = Path::new(&cfg.summary_file).parent().map(Path::to_path_buf).unwrap_or_default();
    for (label, d) in [("data_dir", cfg.data_dir.clone()), ("summary folder", summary_dir)] {
        let t = d.join(".doctor");
        match std::fs::create_dir_all(&d).and_then(|_| std::fs::write(&t, "x")).and_then(|_| std::fs::remove_file(&t)) {
            Ok(()) => out.push(("OK", format!("{label} writable: {}", d.display()))),
            Err(e) => out.push(("FAIL", format!("{label} not writable: {} ({e})", d.display()))),
        }
    }
    {
        if companion::app_exe().is_none() {
            out.push(("WARN", "companion: the Work Management app is not installed".into()));
        } else {
            let ev = std::fs::read_to_string(companion::app_config_path()).ok()
                .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                .and_then(|v| v.get("eventsFile").and_then(|e| e.as_str().map(String::from)))
                .unwrap_or_default();
            let norm = |s: &str| s.replace('/', "\\").to_lowercase();
            if norm(if ev.is_empty() { "x" } else { &ev }) != norm(&cfg.companion_watch_file) {
                out.push(("WARN", "companion: its eventsFile does not point at the Work Manager's events.jsonl (run `work-manager companion setup`)".into()));
            } else {
                out.push(("OK", "companion: installed and pointed at the Work Manager's event file".into()));
            }
        }
    }
    if online {
        use crate::sources::CardSource;
        match crate::sources::AdoSource::new(cfg).fetch() {
            Ok(cards) => out.push(("OK", format!("Azure DevOps reachable; {} card(s) currently match the query", cards.len()))),
            Err(e) => out.push(("FAIL", format!("Azure DevOps query failed: {e}"))),
        }
    }
    out
}
