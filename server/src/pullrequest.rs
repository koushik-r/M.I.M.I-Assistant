//! Optional last step of a card: open an Azure Repos pull request for the branch that was just pushed.
//! Off unless `queue.open_pr` is set. It runs only after the push verified clean, never changes git,
//! and a failure here never turns a finished card into a failed one: the reason is added to the summary.

use crate::config::Config;
use crate::gitops;
use crate::util::head_chars;
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::time::Duration;

/// An Azure Repos repository, parsed from the `origin` URL. `project` and `repo` stay percent-encoded
/// so they can go straight into a URL.
#[derive(Debug, PartialEq)]
pub struct Remote {
    pub base: String,
    pub project: String,
    pub repo: String,
}

pub fn parse_remote(url: &str) -> Option<Remote> {
    let url = url.trim();
    // git@ssh.dev.azure.com:v3/<org>/<project>/<repo>
    if let Some(rest) = url.strip_prefix("git@ssh.dev.azure.com:v3/") {
        let p: Vec<&str> = rest.trim_end_matches('/').split('/').collect();
        if let [org, project, repo] = p[..] {
            return Some(Remote { base: format!("https://dev.azure.com/{org}"), project: project.into(), repo: repo.into() });
        }
        return None;
    }
    let rest = url.strip_prefix("https://")?;
    let (host_part, path) = rest.split_once('/')?;
    let host = host_part.rsplit('@').next()?.to_lowercase();   // drop a "user@" prefix
    let path = path.split(['?', '#']).next()?;
    let segs: Vec<&str> = path.trim_end_matches('/').split('/').collect();
    let git = segs.iter().position(|s| *s == "_git")?;
    let repo = *segs.get(git + 1)?;
    if repo.is_empty() || segs.len() != git + 2 { return None; }
    if host == "dev.azure.com" {
        // https://dev.azure.com/<org>/<project>/_git/<repo>  (the project is omitted when it has the repo's name)
        let org = segs.first().filter(|_| git >= 1)?;
        let project = if git >= 2 { segs[git - 1] } else { repo };
        return Some(Remote { base: format!("https://dev.azure.com/{org}"), project: project.into(), repo: repo.into() });
    }
    if host.ends_with(".visualstudio.com") {
        // https://<org>.visualstudio.com/[DefaultCollection/]<project>/_git/<repo>
        let org = host.trim_end_matches(".visualstudio.com");
        let project = if git >= 1 { segs[git - 1] } else { repo };
        let project = if project.eq_ignore_ascii_case("DefaultCollection") { repo } else { project };
        return Some(Remote { base: format!("https://{org}.visualstudio.com"), project: project.into(), repo: repo.into() });
    }
    None
}

pub fn pr_body(branch: &str, base: &str, number: i64, title: &str, summary: &str) -> Value {
    let base = base.strip_prefix("origin/").unwrap_or(base);
    json!({
        "sourceRefName": format!("refs/heads/{branch}"),
        "targetRefName": format!("refs/heads/{base}"),
        "title": head_chars(&format!("#{number} {}", title.trim()), 400),
        "description": head_chars(&format!("Opened by the Work Management app for card #{number}.\n\n{}", summary.trim()), 4000),
        "workItemRefs": [{ "id": number.to_string() }],
    })
}

/// Open the pull request. Returns a short note for the card summary ("PR: <url>" or "a pull request already exists").
pub fn open(cfg: &Config, path: &str, branch: &str, base: &str, number: i64, title: &str, summary: &str) -> Result<String> {
    let origin = gitops::git(path, &["remote", "get-url", "origin"], true)?;
    let r = parse_remote(&origin).ok_or_else(|| anyhow!("origin is not an Azure Repos remote ({})", gitops::scrub(origin.trim())))?;
    let url = format!("{}/{}/_apis/git/repositories/{}/pullrequests?api-version=7.1", r.base, r.project, r.repo);
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(60)).build();
    let resp = agent.post(&url)
        .set("Authorization", &cfg.auth_header()?)
        .set("Accept", "application/json")
        .send_json(pr_body(branch, base, number, title, summary));
    match resp {
        Ok(r2) => {
            let v: Value = r2.into_json()?;
            let id = v["pullRequestId"].as_i64().ok_or_else(|| anyhow!("Azure DevOps did not return a pull request id"))?;
            Ok(format!("PR: {}/{}/_git/{}/pullrequest/{}", r.base, r.project, r.repo, id))
        }
        Err(ureq::Error::Status(409, _)) => Ok("a pull request for this branch already exists".into()),
        Err(ureq::Error::Status(c @ (401 | 403), _)) => bail!("HTTP {c}: the token or sign-in needs Code (Read & write) permission to open pull requests"),
        Err(ureq::Error::Status(code, _)) => bail!("Azure DevOps returned HTTP {code}"),
        Err(e) => bail!("Azure DevOps unreachable: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_azure_remotes() {
        let want = |b: &str, p: &str, r: &str| Some(Remote { base: b.into(), project: p.into(), repo: r.into() });
        assert_eq!(parse_remote("https://dev.azure.com/acme/Proj/_git/Api"), want("https://dev.azure.com/acme", "Proj", "Api"));
        assert_eq!(parse_remote("https://acme@dev.azure.com/acme/My%20Proj/_git/Web%20App\n"), want("https://dev.azure.com/acme", "My%20Proj", "Web%20App"));
        assert_eq!(parse_remote("https://dev.azure.com/acme/_git/Solo"), want("https://dev.azure.com/acme", "Solo", "Solo"));
        assert_eq!(parse_remote("https://acme.visualstudio.com/DefaultCollection/Proj/_git/Api"), want("https://acme.visualstudio.com", "Proj", "Api"));
        assert_eq!(parse_remote("https://acme.visualstudio.com/Proj/_git/Api"), want("https://acme.visualstudio.com", "Proj", "Api"));
        assert_eq!(parse_remote("git@ssh.dev.azure.com:v3/acme/Proj/Api"), want("https://dev.azure.com/acme", "Proj", "Api"));
    }

    #[test]
    fn rejects_other_hosts() {
        assert_eq!(parse_remote("https://github.com/acme/api.git"), None);
        assert_eq!(parse_remote("git@github.com:acme/api.git"), None);
        assert_eq!(parse_remote("https://evil.example/dev.azure.com/acme/Proj/_git/Api"), None);
        assert_eq!(parse_remote("https://dev.azure.com/acme/Proj/_git/Api/extra"), None);
        assert_eq!(parse_remote(""), None);
    }

    #[test]
    fn body_links_the_card_and_limits_length() {
        let b = pr_body("bug/12-fix", "origin/develop", 12, "  Fix it ", "Done.");
        assert_eq!((b["sourceRefName"].as_str(), b["targetRefName"].as_str()), (Some("refs/heads/bug/12-fix"), Some("refs/heads/develop")));
        assert_eq!((b["title"].as_str(), b["workItemRefs"][0]["id"].as_str()), (Some("#12 Fix it"), Some("12")));
        let long = pr_body("b", "main", 1, &"t".repeat(900), &"s".repeat(9000));
        assert!(long["title"].as_str().unwrap().chars().count() <= 400 && long["description"].as_str().unwrap().chars().count() <= 4000);
    }
}
