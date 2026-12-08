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
    pub default_environment_by_type: BTreeMap<String, String>,
    pub data_dir: PathBuf,
    pub claude_project_dir: String,
    pub summary_file: String,
    pub companion_watch_file: String,
    pub on_block: String,
    pub poll_interval_minutes: i64,
    pub card_timeout_minutes: i64,
    pub start_state: String,
    pub companion_port: i64,
    pub queue_mode: String,
    pub open_pr: bool, // open an Azure Repos pull request after a card is pushed (off by default)
}

impl Config {
    pub fn ado_project_url(&self) -> String {
        if !self.org_url.is_empty() && !self.project.is_empty() {
            format!("{}/{}", self.org_url, self.project)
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
        bail!("no Azure DevOps token found ({}): enter it in Mimi's Settings > Work Manager", self.pat_env_var)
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

pub fn user_dir() -> PathBuf {
    if let Ok(d) = std::env::var("MIMI_USER_DIR") {
        if !d.is_empty() {
            return PathBuf::from(d);
        }
    }
    let base = std::env::var("APPDATA").map(PathBuf::from).unwrap_or_else(|_| home());
    base.join("Mimi")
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
    base.join("Mimi").join("data")
}

/// Where the Work Manager keeps its files, even when the full config cannot be loaded.
pub fn guess_data_dir() -> PathBuf {
    read_user_config().ok()
        .and_then(|v| get(&v, &["paths", "data_dir"]).map(vstr))
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(default_data_dir)
}

pub fn default_summary_file() -> PathBuf {
    default_data_dir().parent().unwrap().join("summary").join("summary.txt")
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
    let user = read_user_config().map_err(|e| anyhow!("{} is not valid ({e}); fix it in Mimi's Settings or delete it", user_config_path().display()))?;
    raw = merge(raw, &user);

    let pat_name = gs(&raw, &["azure_devops", "pat_env_var"], "ADO_PAT");
    if pat_name.len() > 40 || pat_name.is_empty() || !pat_name.replace('_', "").chars().all(|c| c.is_alphanumeric()) {
        bail!("azure_devops.pat_env_var must be the NAME of an environment variable (e.g. ADO_PAT), not the token itself. Save the token in Mimi's settings, not in this file");
    }
    let data_dir = PathBuf::from(gs(&raw, &["paths", "data_dir"], &default_data_dir().to_string_lossy()));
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
        default_environment_by_type: env_defaults,
        claude_project_dir: gs(&raw, &["paths", "claude_project_dir"], ""),
        summary_file: gs(&raw, &["paths", "summary_file"], &default_summary_file().to_string_lossy()),
        companion_watch_file: watch,
        on_block: gs(&raw, &["queue", "on_block"], "halt"),
        poll_interval_minutes: gint(&raw, &["queue", "poll_interval_minutes"], 300)?,
        card_timeout_minutes: gint(&raw, &["queue", "card_timeout_minutes"], 45)?,
        start_state: gs(&raw, &["companion", "start_state"], "last"),
        companion_port: gint(&raw, &["companion", "port"], 47800)?,
        queue_mode: gs(&raw, &["queue", "mode"], "auto").to_lowercase(),
        open_pr: get(&raw, &["queue", "open_pr"]).and_then(|v| v.as_bool()).unwrap_or(false),
        data_dir,
    };
    if !matches!(cfg.queue_mode.as_str(), "auto" | "manual") {
        bail!("queue.mode must be auto or manual");
    }
    if !matches!(cfg.on_block.as_str(), "halt" | "continue") {
        bail!("queue.on_block must be 'halt' (stop the queue at a blocked card) or 'continue' (leave the blocked card for you and work on the others)");
    }
    if !matches!(cfg.start_state.as_str(), "last" | "on" | "off") {
        bail!("companion.start_state must be last|on|off");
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
            bail!("at least one repo is required: add them in Mimi's Settings > Services");
        }
        for r in cfg.repos.values() {
            if !Path::new(&r.path).join(".git").exists() {
                bail!("repos.{}.path is not a git work tree: {}", r.name, r.path);
            }
        }
        if !Path::new(&cfg.claude_project_dir).is_dir() {
            bail!("the repos folder does not exist: {} (set it in Mimi's Settings > Work Manager)", crate::util::quoted(&cfg.claude_project_dir));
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
                bail!("required setting is empty: {name} (set it in Mimi's Settings > Work Manager)");
            }
        }
    }
    std::fs::create_dir_all(&cfg.data_dir)?;
    Ok(cfg)
}
