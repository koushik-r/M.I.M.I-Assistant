//! Environment guard and branch naming. Pure functions; no I/O.
//! Card text never reaches a command, path or branch except as a [a-z0-9-] slug; every base name comes from the tables here.
use crate::util::quoted;
use regex::Regex;
use std::collections::BTreeMap;
use std::collections::HashSet;
use std::sync::LazyLock;

/// The card cannot be worked on; the string is the reason recorded for it.
#[derive(Debug)]
pub struct Skip(pub String);
impl std::fmt::Display for Skip {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { f.write_str(&self.0) }
}
impl std::error::Error for Skip {}

pub const PROTECTED_BRANCHES: [&str; 4] = ["develop", "staging", "uat", "master"];
const SLUG_MAX: usize = 40;

fn env_alias(s: &str) -> Option<&'static str> {
    match s {
        "dev" => Some("Dev"), "staging" => Some("Staging"), "qa" => Some("Staging"),
        "uat" => Some("UAT"), "production" => Some("Production"), _ => None,
    }
}

fn type_prefix(t: &str) -> Option<&'static str> {
    match t { "Story" => Some("story"), "Defect" => Some("defect"), "Bug" => Some("bug"), "Issue" => Some("issue"), _ => None }
}

fn fixed_base(env: &str) -> Option<&'static str> {
    match env { "Dev" => Some("develop"), "UAT" | "Production" => Some("uat"), _ => None }
}

#[derive(Clone, Debug)]
pub struct EnvResolution {
    pub original: String,
    pub effective: String,
    pub production_to_uat: bool,
}

pub fn resolve_environment(card_type: &str, raw_env: Option<&str>, defaults: &BTreeMap<String, String>) -> Result<EnvResolution, Skip> {
    if type_prefix(card_type).is_none() {
        return Err(Skip(format!("unknown card type: {}", quoted(card_type))));
    }
    let raw = raw_env.unwrap_or("").trim();
    let found = if raw.is_empty() { None } else { env_alias(&raw.to_lowercase()) };
    let (mut eff, original) = match found {
        Some(e) => (e, raw.to_string()),
        None => {
            // empty OR unrecognised value -> the type default
            let dflt = defaults.get(card_type).filter(|d| !d.is_empty())
                .ok_or_else(|| Skip(format!("no usable environment ({}) and no default for type {card_type}", quoted(raw))))?;
            let e = env_alias(&dflt.trim().to_lowercase())
                .ok_or_else(|| Skip(format!("invalid default environment {} for type {card_type}", quoted(dflt))))?;
            let why = if raw.is_empty() { "not set".to_string() } else { format!("{} not recognised", quoted(raw)) };
            (e, format!("{why} (default for {card_type}: {dflt})"))
        }
    };
    let prod = eff == "Production";
    if prod {
        eff = "UAT"; // Claude is never told Production
    }
    Ok(EnvResolution { original, effective: eff.to_string(), production_to_uat: prod })
}

pub fn base_branch(effective_env: &str, repo_kind: &str, existing: Option<&HashSet<String>>) -> Result<String, Skip> {
    if effective_env == "Production" {
        return Err(Skip("internal error: Production must be translated to UAT before this point".into()));
    }
    let base = if let Some(b) = fixed_base(effective_env) {
        b
    } else if effective_env == "Staging" {
        match repo_kind {
            "backend" => "staging",
            "ui" => "master",
            k => return Err(Skip(format!("cannot resolve Staging branch for repo kind {}", quoted(k)))),
        }
    } else {
        return Err(Skip(format!("unknown effective environment: {}", quoted(effective_env))));
    };
    if let Some(ex) = existing {
        if !ex.contains(base) {
            return Err(Skip(format!("base branch '{base}' does not exist in this repo")));
        }
    }
    Ok(base.to_string())
}

static NON_SLUG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^a-z0-9]+").unwrap());

pub fn make_slug(title: &str) -> String {
    let lower = title.to_lowercase();
    let s = NON_SLUG.replace_all(&lower, "-");
    let s = s.trim_matches('-');
    crate::util::head_chars(s, SLUG_MAX).trim_matches('-').to_string()
}

pub fn branch_name(card_type: &str, number: i64, title: &str) -> Result<String, Skip> {
    let prefix = type_prefix(card_type).ok_or_else(|| Skip(format!("unknown card type: {}", quoted(card_type))))?;
    if number < 1 {
        return Err(Skip(format!("invalid card number: {number}")));
    }
    let slug = make_slug(title);
    Ok(if slug.is_empty() { format!("{prefix}/{number}") } else { format!("{prefix}/{number}-{slug}") })
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub env: EnvResolution,
    pub branch: String,
    pub base: Option<String>, // None until the repo is known (Staging only)
}

pub fn plan_card(card_type: &str, number: i64, title: &str, raw_env: Option<&str>, defaults: &BTreeMap<String, String>) -> Result<Plan, Skip> {
    let env = resolve_environment(card_type, raw_env, defaults)?;
    let branch = branch_name(card_type, number, title)?;
    let base = fixed_base(&env.effective).map(String::from);
    Ok(Plan { env, branch, base })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defaults() -> BTreeMap<String, String> {
        [("Story", "Dev"), ("Bug", "QA")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
    }

    #[test]
    fn slug_and_branch_names() {
        assert_eq!(make_slug("  Fix  Login -- crash!! "), "fix-login-crash");
        assert_eq!(make_slug("!!!"), "");
        assert_eq!(branch_name("Bug", 101, "Fix Login").unwrap(), "bug/101-fix-login");
        assert_eq!(branch_name("Story", 7, "").unwrap(), "story/7");
        assert!(branch_name("Epic", 7, "x").is_err());
        assert!(branch_name("Bug", 0, "x").is_err());
        assert!(make_slug(&"a".repeat(100)).len() <= 40);
    }

    #[test]
    fn environment_resolution() {
        let r = resolve_environment("Bug", Some("qa"), &defaults()).unwrap();
        assert_eq!(r.effective, "Staging");
        let r = resolve_environment("Bug", Some("Production"), &defaults()).unwrap();
        assert!(r.production_to_uat && r.effective == "UAT");
        // empty or unrecognised -> the type default; no default -> Skip
        assert_eq!(resolve_environment("Story", None, &defaults()).unwrap().effective, "Dev");
        assert_eq!(resolve_environment("Story", Some("nonsense"), &defaults()).unwrap().effective, "Dev");
        assert!(resolve_environment("Issue", None, &defaults()).is_err());
    }

    #[test]
    fn base_branches() {
        assert_eq!(base_branch("Dev", "backend", None).unwrap(), "develop");
        assert_eq!(base_branch("Staging", "backend", None).unwrap(), "staging");
        assert_eq!(base_branch("Staging", "ui", None).unwrap(), "master");
        assert!(base_branch("Production", "ui", None).is_err());
        let have: HashSet<String> = ["develop".to_string()].into();
        assert!(base_branch("UAT", "backend", Some(&have)).is_err());
    }
}
