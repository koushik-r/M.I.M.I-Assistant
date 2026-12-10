use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct RepoCfg {
    pub name: String,
    pub kind: String, // backend | ui
    pub path: String,
}

pub const DEFAULT_ALLOWED_TOOLS: &[&str] = &[
    "Read", "Glob", "Grep", "Edit", "Write",
    "Bash(git status*)", "Bash(git diff*)", "Bash(git log*)", "Bash(git show*)",
    "Bash(git add*)", "Bash(git commit*)", "Bash(git rev-parse*)",
    "Bash(git checkout -b *)", "Bash(git switch -c *)",
    "Bash(dotnet build*)", "Bash(dotnet test*)",
    "Bash(git -C * status*)", "Bash(git -C * diff*)", "Bash(git -C * log*)", "Bash(git -C * show*)",
    "Bash(git -C * add*)", "Bash(git -C * commit*)", "Bash(git -C * rev-parse*)",
    "Bash(git -C * checkout -b *)", "Bash(git -C * switch -c *)",
];
pub const DEFAULT_DISALLOWED_TOOLS: &[&str] = &[
    "Bash(git push*)", "Bash(git remote*)", "Bash(git config*)", "Bash(git reset*)",
    "Bash(git branch -D*)", "Bash(git branch -d*)", "Bash(git fetch*)", "Bash(git pull*)",
    "Bash(git -C * push*)", "Bash(git -C * remote*)", "Bash(git -C * config*)", "Bash(git -C * reset*)",
    "Bash(git -C * branch -D*)", "Bash(git -C * branch -d*)", "Bash(git -C * fetch*)", "Bash(git -C * pull*)",
    "Bash(git -c *)", "Bash(git --git-dir*)", "Bash(git --exec-path*)",
    "Bash(curl*)", "Bash(wget*)", "Bash(Invoke-WebRequest*)", "WebFetch", "WebSearch",
];

#[derive(Clone, Debug)]
pub struct Config {
    pub repos: BTreeMap<String, RepoCfg>,
    pub base_repos: BTreeMap<String, RepoCfg>,
    pub claude_command: Vec<String>,
    pub ai_provider: String,         // which assistant works the cards: claude (default) or copilot
    pub copilot_command: Vec<String>,
    pub copilot_model: String,       // empty = let Copilot choose
    pub allowed_tools: Vec<String>,
    pub disallowed_tools: Vec<String>,
    pub org_url: String,
    pub project: String,
    pub pat_env_var: String,
    pub auth: String,
    pub environment_field: String,
    pub work_item_types: Vec<String>,
    pub states: Vec<String>,
    pub work_states: Vec<String>,
    pub priority_types: Vec<String>,    // work item types worked first, in this order (empty = the usual order)
    pub priority_states: Vec<String>,   // then Azure DevOps states worked first, in this order
    pub default_environment_by_type: BTreeMap<String, String>,
    pub data_dir: PathBuf,
    pub claude_project_dir: String,
    pub summary_file: String,
    pub companion_watch_file: String,
    pub on_block: String,
    pub poll_interval_minutes: i64,
    pub card_timeout_minutes: i64,
    pub idle_timeout_minutes: i64, // a card waiting for your answer ends its session after this long; 0 = never
    pub start_state: String,
    pub companion_port: i64,
    pub queue_mode: String,
    pub ctx_description: bool,  // what Claude is given from the card (queue.context.*): description and acceptance criteria are on by default
    pub ctx_acceptance: bool,
    pub ctx_comments: bool,
    pub ctx_links: bool,
    pub attach_context: bool,   // download the card's attachments and give them to Claude as files (off by default)
    pub attach_types: Vec<String>,   // which file types of attachments are used (extensions)
    pub open_pr: bool, // open an Azure Repos pull request after a card is pushed (off by default)
}

impl Config {
    /// Display name of the assistant doing the work.
    pub fn ai_name(&self) -> &'static str { if self.ai_provider == "copilot" { "Copilot" } else { "Claude" } }
    pub fn ado_project_url(&self) -> String {
        if !self.org_url.is_empty() && !self.project.is_empty() {
            // Encoded like the client's own fallback, so a project name with a space still gives a working link.
            format!("{}/{}", self.org_url, self.project.trim().replace(' ', "%20"))
        } else {
            String::new()
        }
    }
    /// Settings worth knowing when something fails. Never includes the token.
    pub fn summary_for_log(&self) -> String {
        let repos = if self.repos.is_empty() { "  (none)".to_string() } else {
            self.repos.values().map(|r| format!("  {} [{}] {}  git={}", r.name, r.kind, r.path, Path::new(&r.path).join(".git").exists())).collect::<Vec<_>>().join("\n")
        };
        format!("Settings in use:\n  org_url: {}\n  project: {}\n  auth: {}\n  token variable {} is {}\n  environment_field: {}\n  fetched states: {}\n  worked-on states: {}\n  work item types: {}\n  repos folder: {}\n  data folder: {}\n  poll: every {} min, card timeout {} min, open PR: {}\nRepos:\n{}",
            self.org_url, self.project, self.auth, self.pat_env_var, if self.pat().is_ok() { "set" } else { "NOT set" }, self.environment_field,
            self.states.join(", "), self.work_states.join(", "), self.work_item_types.join(", "),
            self.claude_project_dir, self.data_dir.display(), self.poll_interval_minutes, self.card_timeout_minutes, self.open_pr, repos)
    }
    pub fn mode_path(&self) -> PathBuf { self.data_dir.join("mode.txt") }
    pub fn approve_dir(&self) -> PathBuf { self.data_dir.join("approve") }
    pub fn lock_path(&self) -> PathBuf { self.data_dir.join("claude.lock") }
    pub fn switch_path(&self) -> PathBuf { self.data_dir.join("offline.flag") }
    pub fn snapshot_path(&self) -> PathBuf { self.data_dir.join("queue_state.json") }
    pub fn log_path(&self) -> PathBuf { self.data_dir.join("work-manager.log") }

    pub fn pat(&self) -> Result<String> {
        if let Ok(v) = std::env::var(&self.pat_env_var) {
            if !v.is_empty() {
                return Ok(v);
            }
        }
        if let Some(v) = user_env(&self.pat_env_var) {
            return Ok(v);
        }
        bail!("no Azure DevOps token found ({}): enter it in Settings > Work Manager", self.pat_env_var)
    }

    pub fn auth_header(&self) -> Result<String> {
        use base64::Engine;
        if self.auth == "az" {
            return Ok(format!("Bearer {}", crate::azauth::az_token()?));
        }
        let raw = format!(":{}", self.pat()?);
        Ok(format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(raw)))
    }
}

/// The app's folder name under a base folder: "WorkManagement", unless this machine only has the folder from before the rename ("Mimi").
pub fn app_folder(base: &Path) -> PathBuf {
    let (new, old) = (base.join("WorkManagement"), base.join("Mimi"));
    if !new.exists() && old.exists() { old } else { new }
}

pub fn user_dir() -> PathBuf {
    for var in ["WORKMGMT_USER_DIR", "MIMI_USER_DIR"] {
        if let Ok(d) = std::env::var(var) {
            if !d.is_empty() {
                return PathBuf::from(d);
            }
        }
    }
    app_folder(&std::env::var("APPDATA").map(PathBuf::from).unwrap_or_else(|_| home()))
}

fn home() -> PathBuf {
    std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("."))
}

pub fn user_config_path() -> PathBuf {
    let new = user_dir().join("work-manager.json");
    let old = user_dir().join("dispatcher.json");   // settings saved before the rename
    if !new.exists() && old.exists() { old } else { new }
}

pub fn default_data_dir() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|_| home().join("AppData").join("Local"));
    app_folder(&base).join("data")
}

/// Whether the folder is, or sits inside, a git work tree.
pub fn in_git_repo(p: &Path) -> bool { p.ancestors().any(|a| a.join(".git").exists()) }

/// The configured data folder, unless it is inside a repo: the Work Manager's own files (events, loop state, locks, attachments) never go into a repo, so that falls back to app data.
fn pick_data_dir(configured: &str) -> PathBuf {
    let c = configured.trim();
    if c.is_empty() || in_git_repo(Path::new(c)) { default_data_dir() } else { PathBuf::from(c) }
}

/// Where the Work Manager keeps its files, even when the full config cannot be loaded.
pub fn guess_data_dir() -> PathBuf {
    pick_data_dir(&read_user_config().ok().and_then(|v| get(&v, &["paths", "data_dir"]).map(vstr)).unwrap_or_default())
}

pub const DEFAULT_SUMMARY_NAME: &str = "summary.txt";

pub fn default_summary_dir() -> PathBuf {
    default_data_dir().parent().unwrap().join("summary")
}

fn safe_part(s: &str) -> String {
    let t: String = s.trim().chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    t.trim_matches('_').to_string()
}

/// Turns a file-name pattern into a real name. Tokens: {dd} {MM} {yyyy} {project} {user}. Always ends in .txt and never contains a folder.
pub fn resolve_summary_name(pattern: &str, project: &str, user: &str, now: chrono::DateTime<chrono::Local>) -> String {
    let p = if pattern.trim().is_empty() { DEFAULT_SUMMARY_NAME } else { pattern.trim() };
    let mut n = p.replace("{dd}", &now.format("%d").to_string()).replace("{MM}", &now.format("%m").to_string())
        .replace("{yyyy}", &now.format("%Y").to_string()).replace("{project}", &safe_part(project)).replace("{user}", &safe_part(user));
    n = n.chars().map(|c| if c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ' ') { c } else { '_' }).collect();
    n = n.trim().trim_start_matches('.').to_string();
    if n.is_empty() { n = DEFAULT_SUMMARY_NAME.into(); }
    if !n.to_lowercase().ends_with(".txt") { n.push_str(".txt"); }
    n
}

/// The summary file to use now. When the name changes (a new day, for a date pattern) the previous file is copied forward once, so the queue, sessions and log carry on.
fn pick_summary_file(raw: &Value, data_dir: &Path, project: &str) -> String {
    if let Some(explicit) = get(raw, &["paths", "summary_file"]).map(vstr).filter(|s| !s.is_empty()) { return explicit; }
    let pattern = gs(raw, &["paths", "summary_name"], DEFAULT_SUMMARY_NAME);
    let user = std::env::var("USERNAME").or_else(|_| std::env::var("USER")).unwrap_or_default();
    let dir = Some(gs(raw, &["paths", "summary_dir"], "")).filter(|d| !d.trim().is_empty()).map(PathBuf::from).unwrap_or_else(default_summary_dir);
    let _ = std::fs::create_dir_all(&dir);   // the folder is created when it does not exist yet
    let target = dir.join(resolve_summary_name(&pattern, project, &user, chrono::Local::now()));
    let marker = data_dir.join("summary_current.txt");
    if !target.exists() {
        let prev = std::fs::read_to_string(&marker).ok().map(|s| PathBuf::from(s.trim())).filter(|p| p.is_file() && *p != target)
            .or_else(|| { let old = dir.join(DEFAULT_SUMMARY_NAME); old.is_file().then_some(old).filter(|p| *p != target) });
        if let Some(p) = prev { let _ = std::fs::create_dir_all(&dir); let _ = std::fs::copy(p, &target); }
    }
    let _ = std::fs::create_dir_all(data_dir);
    let _ = std::fs::write(&marker, target.to_string_lossy().as_bytes());
    target.to_string_lossy().into_owned()
}

fn read_user_config() -> Result<Value> {
    let p = user_config_path();
    if !p.is_file() {
        return Ok(Value::Object(Default::default()));
    }
    let text = std::fs::read_to_string(&p)?;
    let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))?;
    if !v.is_object() {
        bail!("{} must hold a JSON object", p.display());
    }
    Ok(v)
}

pub fn merge(base: Value, over: &Value) -> Value {
    match (base, over) {
        (Value::Object(mut b), Value::Object(o)) => {
            for (k, v) in o {
                let merged = match b.remove(k) {
                    Some(old) if old.is_object() && v.is_object() => merge(old, v),
                    _ => v.clone(),
                };
                b.insert(k.clone(), merged);
            }
            Value::Object(b)
        }
        (_, o) => o.clone(),
    }
}

#[cfg(windows)]
pub fn user_env(name: &str) -> Option<String> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let k = RegKey::predef(HKEY_CURRENT_USER).open_subkey("Environment").ok()?;
    let v: String = k.get_value(name).ok()?;
    if v.is_empty() { None } else { Some(v) }
}
#[cfg(not(windows))]
pub fn user_env(_name: &str) -> Option<String> { None }

fn get<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    let mut cur = v;
    for k in keys {
        cur = cur.as_object()?.get(*k)?;
    }
    if cur.is_null() { None } else { Some(cur) }
}

pub fn vstr(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn gs(v: &Value, keys: &[&str], default: &str) -> String {
    get(v, keys).map(vstr).unwrap_or_else(|| default.to_string())
}

fn glist(v: &Value, keys: &[&str], default: &[&str]) -> Vec<String> {
    match get(v, keys).and_then(|x| x.as_array()) {
        Some(a) => a.iter().map(vstr).collect(),
        None => default.iter().map(|s| s.to_string()).collect(),
    }
}

fn gint(v: &Value, keys: &[&str], default: i64) -> Result<i64> {
    match get(v, keys) {
        None => Ok(default),
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)).ok_or_else(|| anyhow!("{} must be a whole number", keys.join("."))),
        Some(Value::String(s)) => s.trim().parse().map_err(|_| anyhow!("{} must be a whole number", keys.join("."))),
        Some(_) => bail!("{} must be a whole number", keys.join(".")),
    }
}

pub fn load_config(path: Option<&str>, strict: bool) -> Result<Config> {
    let explicit = path.map(String::from).or_else(|| std::env::var("WORK_MANAGER_CONFIG").ok().filter(|s| !s.is_empty()));
    if let Some(e) = &explicit {
        if !Path::new(e).is_file() {
            bail!("config file not found: {e}");
        }
    }
    let yaml_file: Option<PathBuf> = match explicit {
        Some(e) => Some(PathBuf::from(e)),
        None => {
            let mut cands = vec![];
            if let Ok(exe) = std::env::current_exe() {
                if let Some(d) = exe.parent() { cands.push(d.join("config.yaml")); }
            }
            if let Ok(cwd) = std::env::current_dir() { cands.push(cwd.join("config.yaml")); }
            cands.into_iter().find(|p| p.is_file())
        }
    };
    let mut raw = Value::Object(Default::default());
    if let Some(f) = yaml_file {
        let text = std::fs::read_to_string(&f)?;
        let v: Value = serde_yaml::from_str(&text).map_err(|e| anyhow!("{} is not valid YAML: {e}", f.display()))?;
        if v.is_object() { raw = v; }
    }
    let user = read_user_config().map_err(|e| anyhow!("{} is not valid ({e}); fix it in Settings or delete it", user_config_path().display()))?;
    raw = merge(raw, &user);

    let pat_name = gs(&raw, &["azure_devops", "pat_env_var"], "WORKMGMT_ADO_PAT");
    if pat_name.len() > 40 || pat_name.is_empty() || !pat_name.replace('_', "").chars().all(|c| c.is_alphanumeric()) {
        bail!("azure_devops.pat_env_var must be the NAME of an environment variable (e.g. WORKMGMT_ADO_PAT), not the token itself. Save the token in Settings, not in this file");
    }
    let data_dir = pick_data_dir(&gs(&raw, &["paths", "data_dir"], ""));
    let watch = {
        let w = gs(&raw, &["paths", "companion_watch_file"], "");
        if w.is_empty() { data_dir.join("events.jsonl").to_string_lossy().into_owned() } else { w }
    };
    let mut repos = BTreeMap::new();
    if let Some(o) = get(&raw, &["repos"]).and_then(|r| r.as_object()) {
        for (name, r) in o {
            repos.insert(name.clone(), RepoCfg {
                name: name.clone(),
                kind: r.get("kind").map(vstr).unwrap_or_default(),
                path: r.get("path").map(vstr).unwrap_or_default(),
            });
        }
    }
    let effective = crate::services::merge(&repos, &data_dir);
    let mut env_defaults = BTreeMap::new();
    match get(&raw, &["azure_devops", "default_environment_by_type"]).and_then(|x| x.as_object()) {
        Some(o) => for (k, v) in o { env_defaults.insert(k.clone(), vstr(v)); },
        None => for (k, v) in [("Story", "Dev"), ("Defect", "UAT"), ("Bug", "QA"), ("Issue", "UAT")] {
            env_defaults.insert(k.to_string(), v.to_string());
        },
    }
    let cfg = Config {
        repos: effective,
        base_repos: repos,
        claude_command: glist(&raw, &["claude", "command"], &["claude"]),
        ai_provider: gs(&raw, &["ai", "provider"], "claude").to_lowercase(),
        copilot_command: glist(&raw, &["copilot", "command"], &["copilot"]),
        copilot_model: gs(&raw, &["ai", "copilot_model"], ""),
        allowed_tools: glist(&raw, &["claude", "allowed_tools"], DEFAULT_ALLOWED_TOOLS),
        disallowed_tools: glist(&raw, &["claude", "disallowed_tools"], DEFAULT_DISALLOWED_TOOLS),
        org_url: gs(&raw, &["azure_devops", "org_url"], "").trim_end_matches('/').to_string(),
        project: gs(&raw, &["azure_devops", "project"], ""),
        pat_env_var: pat_name,
        auth: gs(&raw, &["azure_devops", "auth"], "pat").to_lowercase(),
        environment_field: gs(&raw, &["azure_devops", "environment_field"], ""),
        work_item_types: glist(&raw, &["azure_devops", "wiql", "work_item_types"], &["Story", "Defect", "Bug", "Issue"]),
        states: glist(&raw, &["azure_devops", "wiql", "states"], &["New"]),
        work_states: glist(&raw, &["azure_devops", "wiql", "work_states"], &["New", "Dev Queue"]),
        priority_types: glist(&raw, &["azure_devops", "wiql", "priority_types"], &[]),
        priority_states: glist(&raw, &["azure_devops", "wiql", "priority_states"], &[]),
        default_environment_by_type: env_defaults,
        claude_project_dir: gs(&raw, &["paths", "claude_project_dir"], ""),
        summary_file: pick_summary_file(&raw, &data_dir, &gs(&raw, &["azure_devops", "project"], "")),
        companion_watch_file: watch,
        on_block: gs(&raw, &["queue", "on_block"], "halt"),
        poll_interval_minutes: gint(&raw, &["queue", "poll_interval_minutes"], 300)?,
        card_timeout_minutes: gint(&raw, &["queue", "card_timeout_minutes"], 45)?,
        idle_timeout_minutes: gint(&raw, &["queue", "idle_timeout_minutes"], 60)?,
        start_state: gs(&raw, &["companion", "start_state"], "last"),
        companion_port: gint(&raw, &["companion", "port"], 47800)?,
        queue_mode: gs(&raw, &["queue", "mode"], "manual").to_lowercase(),
        ctx_description: get(&raw, &["queue", "context", "description"]).and_then(|v| v.as_bool()).unwrap_or(true),
        ctx_acceptance: get(&raw, &["queue", "context", "acceptance"]).and_then(|v| v.as_bool()).unwrap_or(true),
        ctx_comments: get(&raw, &["queue", "context", "comments"]).and_then(|v| v.as_bool()).unwrap_or(false),
        ctx_links: get(&raw, &["queue", "context", "links"]).and_then(|v| v.as_bool()).unwrap_or(false),
        attach_context: get(&raw, &["queue", "context", "attachments"]).and_then(|v| v.as_bool()).unwrap_or(false),
        attach_types: glist(&raw, &["queue", "context", "attachment_types"], crate::attachments::DEFAULT_TYPES).into_iter().map(|t| t.trim().trim_start_matches('.').to_lowercase()).filter(|t| crate::attachments::SUPPORTED_TYPES.contains(&t.as_str())).collect(),
        open_pr: get(&raw, &["queue", "open_pr"]).and_then(|v| v.as_bool()).unwrap_or(false),
        data_dir,
    };
    if !matches!(cfg.ai_provider.as_str(), "claude" | "copilot") {
        bail!("ai.provider must be claude or copilot");
    }
    if !matches!(cfg.queue_mode.as_str(), "auto" | "manual") {
        bail!("queue.mode must be auto or manual");
    }
    if !matches!(cfg.on_block.as_str(), "halt" | "continue") {
        bail!("queue.on_block must be 'halt' (stop the queue at a blocked card) or 'continue' (leave the blocked card for you and work on the others)");
    }
    if !matches!(cfg.start_state.as_str(), "last" | "on" | "off") {
        bail!("companion.start_state must be last|on|off");
    }
    if !(0..=525_600).contains(&cfg.idle_timeout_minutes) {
        bail!("queue.idle_timeout_minutes must be 0 (never) or up to 525600");
    }
    if cfg.poll_interval_minutes < 1 || cfg.card_timeout_minutes < 1 {
        bail!("poll interval and card timeout must be >= 1 minute");
    }
    for r in cfg.repos.values() {
        if r.kind != "backend" && r.kind != "ui" {
            bail!("repos.{}.kind must be backend or ui", r.name);
        }
    }
    if strict {
        if cfg.repos.is_empty() {
            bail!("at least one repo is required: add them in Settings > Services");
        }
        for r in cfg.repos.values() {
            if !Path::new(&r.path).join(".git").exists() {
                bail!("repos.{}.path is not a git work tree: {}", r.name, r.path);
            }
        }
        if !Path::new(&cfg.claude_project_dir).is_dir() {
            bail!("the repos folder does not exist: {} (set it in Settings > Work Manager)", crate::util::quoted(&cfg.claude_project_dir));
        }
        let sf = std::path::absolute(&cfg.summary_file).unwrap_or_else(|_| PathBuf::from(&cfg.summary_file));
        if let Some(parent) = sf.parent() {
            for p in parent.ancestors() {
                if p.join(".git").exists() {
                    bail!("summary_file must be outside any git repo (inside {})", p.display());
                }
            }
        }
        for (name, val) in [("org_url", &cfg.org_url), ("project", &cfg.project), ("environment_field", &cfg.environment_field),
                            ("claude_project_dir", &cfg.claude_project_dir), ("summary_file", &cfg.summary_file)] {
            if val.is_empty() {
                bail!("required setting is empty: {name} (set it in Settings > Work Manager)");
            }
        }
    }
    std::fs::create_dir_all(&cfg.data_dir)?;
    Ok(cfg)
}

#[cfg(test)]
mod data_dir_tests {
    use super::*;
    #[test]
    fn data_never_goes_into_a_repo() {
        let d = std::env::temp_dir().join(format!("wm-test-data-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("repo").join(".git")).unwrap();
        std::fs::create_dir_all(d.join("plain")).unwrap();
        assert_eq!(pick_data_dir(&d.join("repo").join("sub").to_string_lossy()), default_data_dir());
        assert_eq!(pick_data_dir(&d.join("plain").to_string_lossy()), d.join("plain"));
        assert_eq!(pick_data_dir(""), default_data_dir());
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod summary_name_tests {
    use super::*;
    use chrono::TimeZone;
    #[test]
    fn resolves_patterns() {
        let d = chrono::Local.with_ymd_and_hms(2026, 12, 8, 10, 0, 0).unwrap();
        assert_eq!(resolve_summary_name("", "P", "u", d), "summary.txt");
        assert_eq!(resolve_summary_name("summary-{dd}-{MM}-{yyyy}", "P", "u", d), "summary-08-12-2026.txt");
        assert_eq!(resolve_summary_name("{project}_{user}.txt", "My Proj/x", "koushik", d), "My_Proj_x_koushik.txt");
        let n = resolve_summary_name(r"..\..\evil/x", "", "", d);
        assert!(!n.contains('\\') && !n.contains('/') && !n.starts_with('.') && n.ends_with(".txt"), "{n}");   // never leaves the summary folder
    }
}
