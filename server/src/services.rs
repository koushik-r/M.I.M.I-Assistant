//! Services (the repos the Work Manager works in) configured from Mimi's Settings: `<data_dir>/services.json`,
//! merged over config.yaml's `repos:` and re-read every tick. Broken entries are skipped and reported, never fatal.
use crate::config::{vstr, Config, RepoCfg};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::LazyLock;

static NAME_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9][\w.\-]{0,79}$").unwrap());

fn read_overrides(data_dir: &Path) -> (BTreeMap<String, Value>, Vec<String>) {
    let p = data_dir.join("services.json");
    if !p.is_file() {
        return (BTreeMap::new(), vec![]);
    }
    let parsed = std::fs::read_to_string(&p)
        .map_err(|e| e.to_string())
        .and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string()))
        .and_then(|v| match v.get("services").and_then(|s| s.as_object()) {
            Some(o) => Ok(o.clone()),
            None => Err("expected {\"services\": {...}}".to_string()),
        });
    match parsed {
        Ok(items) => (items.into_iter().filter(|(_, v)| v.is_object()).collect(), vec![]),
        Err(e) => {
            crate::warn!("ignoring {}: {}", p.display(), e);
            (BTreeMap::new(), vec![format!("services.json is unreadable ({e}); using config.yaml only")])
        }
    }
}

struct Svc {
    name: String,
    kind: String,
    path: String,
    enabled: bool,
    source: &'static str,
    yaml: Option<(String, String)>,
    problem: String,
}

fn ostr(o: &Value, k: &str, default: &str) -> String {
    o.get(k).filter(|v| !v.is_null()).map(vstr).unwrap_or_else(|| default.to_string())
}

fn is_git(path: &str) -> bool {
    !path.is_empty() && Path::new(path).join(".git").exists()
}

fn resolve(base: &BTreeMap<String, RepoCfg>, data_dir: &Path) -> (BTreeMap<String, Svc>, Vec<String>) {
    let (overrides, problems) = read_overrides(data_dir);
    let mut out: BTreeMap<String, Svc> = BTreeMap::new();
    for (name, r) in base {
        let o = overrides.get(name);
        let empty = json!({});
        let ov = o.unwrap_or(&empty);
        out.insert(name.clone(), Svc {
            name: name.clone(),
            kind: ostr(ov, "kind", &r.kind),
            path: ostr(ov, "path", &r.path),
            enabled: ov.get("enabled") != Some(&Value::Bool(false)),
            source: if o.is_some() { "config.yaml+settings" } else { "config.yaml" },
            yaml: Some((r.kind.clone(), r.path.clone())),
            problem: String::new(),
        });
    }
    for (name, o) in &overrides {
        out.entry(name.clone()).or_insert_with(|| Svc {
            name: name.clone(),
            kind: ostr(o, "kind", ""),
            path: ostr(o, "path", ""),
            enabled: o.get("enabled") != Some(&Value::Bool(false)),
            source: "settings",
            yaml: None,
            problem: String::new(),
        });
    }
    for s in out.values_mut() {
        s.problem = if !NAME_RE.is_match(&s.name) {
            "name may only use letters, digits, . _ -"
        } else if s.kind != "backend" && s.kind != "ui" {
            "kind must be backend or ui"
        } else if s.path.is_empty() {
            "no path set"
        } else if s.source != "config.yaml" && !is_git(&s.path) {
            "path is not a git work tree"
        } else {
            ""
        }
        .to_string();
    }
    (out, problems)
}

pub fn merge(base: &BTreeMap<String, RepoCfg>, data_dir: &Path) -> BTreeMap<String, RepoCfg> {
    let (resolved, _) = resolve(base, data_dir);
    let mut repos = BTreeMap::new();
    for (name, s) in resolved {
        if !s.enabled {
            continue;
        }
        if !s.problem.is_empty() && s.source != "config.yaml" {
            crate::warn!("service {} skipped: {}", name, s.problem);
            continue;
        }
        repos.insert(name.clone(), RepoCfg { name, kind: s.kind, path: s.path });
    }
    repos
}

/// cfg with `repos` recomputed from config.yaml + services.json (call once per loop tick).
pub fn refresh(cfg: &Config) -> Config {
    let repos = merge(&cfg.base_repos, &cfg.data_dir);
    if repos == cfg.repos { cfg.clone() } else { Config { repos, ..cfg.clone() } }
}

/// Every service (including disabled and broken ones) as JSON, plus a file-level note, for the snapshot.
pub fn describe(cfg: &Config) -> (Vec<Value>, String) {
    let (resolved, problems) = resolve(&cfg.base_repos, &cfg.data_dir);
    let mut v: Vec<Svc> = resolved.into_values().collect();
    v.sort_by_key(|s| s.name.to_lowercase());
    let rows = v.into_iter().map(|s| json!({
        "name": s.name, "kind": s.kind, "path": s.path, "enabled": s.enabled, "source": s.source,
        "yaml": s.yaml.map(|(k, p)| json!({"kind": k, "path": p})), "problem": s.problem,
    })).collect();
    (rows, problems.into_iter().next().unwrap_or_default())
}
