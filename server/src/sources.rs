use crate::config::{vstr, Config};
use anyhow::{anyhow, bail, Result};
use regex::Regex;
use serde_json::{json, Value};
use std::sync::LazyLock;
use std::time::Duration;

const MAX_TEXT: usize = 20_000;
const BLOCK_TAGS: [&str; 12] = ["p", "div", "br", "li", "ul", "ol", "tr", "h1", "h2", "h3", "h4", "table"];

#[derive(Clone, Debug)]
pub struct Card {
    pub number: i64,
    pub revision: i64,
    pub ty: String,
    pub title: String,
    pub description: String,
    pub acceptance: String,
    pub environment: Option<String>,
    pub assigned_at: String,
    pub links: String,
    pub ado_state: String,
    /// Everything else the board shows for the card (tags, pull requests, branches, attachments, links, related items, comments) as compact JSON.
    pub info: String,
}

static WS_RUN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[ \t]+").unwrap());
static BLANKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\n\s*\n+").unwrap());

fn named_entity(n: &str) -> Option<&'static str> {
    Some(match n {
        "amp" => "&", "lt" => "<", "gt" => ">", "quot" => "\"", "apos" => "'", "nbsp" => "\u{a0}",
        "copy" => "©", "reg" => "®", "trade" => "™", "ndash" => "–", "mdash" => "—", "hellip" => "…",
        "lsquo" => "‘", "rsquo" => "’", "ldquo" => "“", "rdquo" => "”", "bull" => "•", "middot" => "·",
        "laquo" => "«", "raquo" => "»", "euro" => "€", "times" => "×", "rarr" => "→", "larr" => "←",
        _ => return None,
    })
}

fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 1..];
        let end = tail.find(';').filter(|&e| e <= 10);
        let decoded = end.and_then(|e| {
            let name = &tail[..e];
            let ch = if let Some(num) = name.strip_prefix('#') {
                let n = if let Some(h) = num.strip_prefix(['x', 'X']) { u32::from_str_radix(h, 16).ok() } else { num.parse().ok() };
                n.and_then(char::from_u32).map(|c| c.to_string())
            } else {
                named_entity(name).map(String::from)
            };
            ch.map(|c| (c, e))
        });
        match decoded {
            Some((c, e)) => { out.push_str(&c); rest = &tail[e + 1..]; }
            None => { out.push('&'); rest = tail; }
        }
    }
    out.push_str(rest);
    out
}

pub fn html_to_text(html: &str) -> String {
    if html.is_empty() {
        return String::new();
    }
    let mut parts = String::new();
    let mut rest = html;
    while let Some(i) = rest.find('<') {
        parts.push_str(&decode_entities(&rest[..i]));
        let tail = &rest[i..];
        if tail.starts_with("<!--") {
            rest = tail.find("-->").map_or("", |e| &tail[e + 3..]);
            continue;
        }
        let next = tail[1..].chars().next();
        if !next.map_or(false, |c| c.is_ascii_alphabetic() || c == '/') {
            parts.push('<');
            rest = &tail[1..];
            continue;
        }
        let mut q: Option<char> = None;
        let mut end = None;
        for (j, c) in tail.char_indices().skip(1) {
            match (q, c) {
                (None, '"') | (None, '\'') => q = Some(c),
                (Some(x), c) if x == c => q = None,
                (None, '>') => { end = Some(j); break; }
                _ => {}
            }
        }
        let Some(end) = end else {
            parts.push_str(&decode_entities(tail));
            rest = "";
            break;
        };
        let inner = &tail[1..end];
        let closing = inner.starts_with('/');
        let self_closing = inner.ends_with('/');
        let name: String = inner.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_lowercase();
        let block = BLOCK_TAGS.contains(&name.as_str());
        if closing {
            if block { parts.push('\n'); }
        } else {
            if block { parts.push('\n'); }
            if name == "li" { parts.push_str("- "); }
            if self_closing && block { parts.push('\n'); }
        }
        rest = &tail[end + 1..];
    }
    parts.push_str(&decode_entities(rest));
    let text = parts.replace('\u{a0}', " ");
    let text = WS_RUN.replace_all(&text, " ");
    let text = BLANKS.replace_all(&text, "\n\n");
    crate::util::head_chars(text.trim(), MAX_TEXT)
}

fn unescape_slashes(s: &str) -> String { s.replace("%2F", "/").replace("%2f", "/") }

fn who(v: Option<&Value>) -> String {
    match v { Some(Value::Object(o)) => o.get("displayName").map(vstr).unwrap_or_default(), Some(Value::Null) | None => String::new(), Some(x) => vstr(x) }
}

/// Pulls what the board shows for a work item out of its fields and relations. Pure and size-capped: it ends up in summary.txt and in the page.
pub fn build_info(f: &Value, relations: Option<&Value>, comments: &[Value]) -> String {
    let (mut prs, mut branches, mut commits, mut attachments, mut hyperlinks, mut related) = (vec![], vec![], vec![], vec![], vec![], vec![]);
    for r in relations.and_then(Value::as_array).into_iter().flatten() {
        let rel = r.get("rel").map(vstr).unwrap_or_default();
        let url = r.get("url").map(vstr).unwrap_or_default();
        let attr = |k: &str| r.get("attributes").and_then(|a| a.get(k)).map(vstr).unwrap_or_default();
        if rel == "ArtifactLink" {
            let tail = |marker: &str| url.split(marker).nth(1).map(unescape_slashes);
            if let Some(t) = tail("/Git/PullRequestId/") {
                let parts: Vec<&str> = t.split('/').collect();
                if let Some(id) = parts.last() { prs.push(json!({ "id": id, "repo": parts.get(1).copied().unwrap_or("") })); }
            } else if let Some(t) = tail("/Git/Ref/") {
                let name = t.rsplit('/').next().unwrap_or("");
                let joined = t.split('/').skip(2).collect::<Vec<_>>().join("/");
                let b = if joined.starts_with("GB") { joined[2..].to_string() } else { name.to_string() };
                if !b.is_empty() { branches.push(json!(b)); }
            } else if let Some(t) = tail("/Git/Commit/") {
                if let Some(sha) = t.rsplit('/').next() { commits.push(json!(sha.chars().take(8).collect::<String>())); }
            }
        } else if rel == "AttachedFile" {
            attachments.push(json!({ "name": attr("name"), "size": attr("resourceSize").parse::<i64>().unwrap_or(0), "url": crate::util::head_chars(&url, 300) }));
        } else if rel == "Hyperlink" {
            hyperlinks.push(json!({ "url": crate::util::head_chars(&url, 300), "comment": crate::util::head_chars(&attr("comment"), 200) }));
        } else if rel.contains("LinkTypes") {
            let id = url.rsplit('/').next().and_then(|s| s.parse::<i64>().ok());
            if let Some(id) = id {
                let kind = if rel.contains("Hierarchy-Forward") { "Child" } else if rel.contains("Hierarchy-Reverse") { "Parent" } else if rel.contains("Related") { "Related" } else if rel.contains("Dependency-Forward") { "Successor" } else if rel.contains("Dependency-Reverse") { "Predecessor" } else { "Linked" };
                related.push(json!({ "kind": kind, "id": id }));
            }
        }
    }
    let cs: Vec<Value> = comments.iter().rev().take(15).rev().map(|c| json!({
        "by": who(c.get("createdBy")), "at": c.get("createdDate").map(vstr).unwrap_or_default(),
        "text": crate::util::head_chars(&html_to_text(&c.get("text").map(vstr).unwrap_or_default()), 800),
    })).collect();
    let cap = |v: Vec<Value>, n: usize| -> Vec<Value> { v.into_iter().take(n).collect() };
    // More of what the board card shows. Only fields that have a value are kept, so a Bug and a Story each show their own.
    let extra: Vec<Value> = [
        ("Story points", "Microsoft.VSTS.Scheduling.StoryPoints"), ("Effort", "Microsoft.VSTS.Scheduling.Effort"), ("Size", "Microsoft.VSTS.Scheduling.Size"),
        ("Original estimate", "Microsoft.VSTS.Scheduling.OriginalEstimate"), ("Completed work", "Microsoft.VSTS.Scheduling.CompletedWork"), ("Remaining work", "Microsoft.VSTS.Scheduling.RemainingWork"),
        ("Severity", "Microsoft.VSTS.Common.Severity"), ("Risk", "Microsoft.VSTS.Common.Risk"), ("Value area", "Microsoft.VSTS.Common.ValueArea"),
        ("Business value", "Microsoft.VSTS.Common.BusinessValue"), ("Time criticality", "Microsoft.VSTS.Common.TimeCriticality"),
        ("Start date", "Microsoft.VSTS.Scheduling.StartDate"), ("Target date", "Microsoft.VSTS.Scheduling.TargetDate"), ("Due date", "Microsoft.VSTS.Scheduling.DueDate"),
        ("State changed", "System.StateChangeDate"), ("Activated", "Microsoft.VSTS.Common.ActivatedDate"), ("Resolved", "Microsoft.VSTS.Common.ResolvedDate"), ("Closed", "Microsoft.VSTS.Common.ClosedDate"),
        ("Resolved reason", "Microsoft.VSTS.Common.ResolvedReason"), ("Found in", "Microsoft.VSTS.Build.FoundIn"), ("Integration build", "Microsoft.VSTS.Build.IntegrationBuild"),
        ("Board column", "System.BoardColumn"), ("Revision", "System.Rev"),
    ].iter().filter_map(|(label, key)| {
        let v = jstr(f, key);
        if v.trim().is_empty() { None } else { Some(json!([label, crate::util::head_chars(&v, 200)])) }
    }).collect();
    json!({
        "extra": extra,
        "tags": jstr(f, "System.Tags"), "priority": f.get("Microsoft.VSTS.Common.Priority").cloned().unwrap_or(Value::Null),
        "area": jstr(f, "System.AreaPath"), "iteration": jstr(f, "System.IterationPath"),
        "assigned_to": who(f.get("System.AssignedTo")), "created_by": who(f.get("System.CreatedBy")),
        "created": jstr(f, "System.CreatedDate"), "changed": jstr(f, "System.ChangedDate"), "reason": jstr(f, "System.Reason"),
        "prs": cap(prs, 10), "branches": cap(branches, 10), "commits": cap(commits, 10), "attachments": cap(attachments, 20),
        "hyperlinks": cap(hyperlinks, 20), "related": cap(related, 30), "comment_count": f.get("System.CommentCount").and_then(Value::as_i64).unwrap_or(cs.len() as i64), "comments": cs,
    }).to_string()
}

pub trait CardSource: Sync {
    fn fetch(&self) -> Result<Vec<Card>>;
    fn current_state(&self, _number: i64) -> Option<Result<String>> { None }
}

pub struct MockSource(pub String);

fn jstr(d: &Value, k: &str) -> String { d.get(k).filter(|v| !v.is_null()).map(vstr).unwrap_or_default() }
fn jint(d: &Value, k: &str, default: i64) -> Result<i64> {
    match d.get(k) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).ok_or_else(|| anyhow!("{k} must be a number")),
    }
}

impl CardSource for MockSource {
    fn fetch(&self) -> Result<Vec<Card>> {
        let v: Value = serde_json::from_str(std::fs::read_to_string(&self.0)?.trim_start_matches('\u{feff}'))?;
        let arr = v.as_array().ok_or_else(|| anyhow!("mock file must hold a JSON list"))?;
        arr.iter().map(|d| Ok(Card {
            number: jint(d, "number", -1).and_then(|n| if n < 0 { Err(anyhow!("number is required")) } else { Ok(n) })?,
            revision: jint(d, "revision", 1)?,
            ty: jstr(d, "type"),
            title: jstr(d, "title"),
            description: html_to_text(&jstr(d, "description")),
            acceptance: html_to_text(&jstr(d, "acceptance")),
            environment: Some(jstr(d, "environment")).filter(|s| !s.is_empty()),
            assigned_at: Some(jstr(d, "assigned_at")).filter(|s| !s.is_empty()).unwrap_or_else(|| "1970-01-01T00:00:00Z".into()),
            links: jstr(d, "links"),
            ado_state: jstr(d, "ado_state"),
            info: jstr(d, "info"),
        })).collect()
    }
}

pub fn describe_query(cfg: &Config) -> String {
    format!("POST {}/{}/_apis/wit/wiql\n  {}", cfg.org_url, url_quote(&cfg.project), AdoSource::new(cfg).build_wiql())
}

fn wiql_quote(v: &str) -> String { format!("'{}'", v.replace('\'', "''")) }

fn url_quote(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"_.-~/".contains(&b) { o.push(b as char) } else { o.push_str(&format!("%{b:02X}")) }
    }
    o
}

pub struct AdoSource {
    cfg: Config,
    agent: ureq::Agent,
}

const API: &str = "7.1";

impl AdoSource {
    pub fn new(cfg: &Config) -> Self {
        AdoSource { cfg: cfg.clone(), agent: ureq::AgentBuilder::new().timeout(Duration::from_secs(60)).build() }
    }

    fn http(&self, method: &str, url: &str, body: Option<Value>) -> Result<Value> {
        let req = self.agent.request(method, url)
            .set("Authorization", &self.cfg.auth_header()?)
            .set("Accept", "application/json");
        let resp = match body {
            Some(b) => req.send_json(b),
            None => req.call(),
        };
        match resp {
            Ok(r) => {
                let text = r.into_string()?;
                serde_json::from_str(&text).map_err(|_| {
                    let signin = text.to_lowercase().contains("sign in") || text.contains("<html");
                    anyhow!("Azure DevOps did not return JSON for {method} {url}{}\nResponse starts: {}",
                        if signin { ": it sent a sign-in page, so the token or sign-in was not accepted (wrong, expired, or for another organization)" } else { "" },
                        crate::util::head_chars(text.trim(), 300))
                })
            }
            Err(ureq::Error::Status(code, r)) => {
                let body = r.into_string().unwrap_or_default();
                let msg = serde_json::from_str::<Value>(&body).ok().and_then(|v| v.get("message").map(vstr)).unwrap_or_else(|| crate::util::head_chars(body.trim(), 300));
                let hint = match code {
                    401 | 203 => "the token is missing, wrong or expired; save a new one in Settings > Work Manager",
                    403 => "the token or account lacks permission (needs Work Items: Read)",
                    404 => "the organization URL or project name is wrong, or the token cannot see it",
                    _ => "",
                };
                bail!("Azure DevOps returned HTTP {code} for {method} {url}{}{}",
                    if hint.is_empty() { String::new() } else { format!(": {hint}") },
                    if msg.is_empty() { String::new() } else { format!("\nAzure DevOps said: {msg}") })
            }
            Err(e) => bail!("Azure DevOps unreachable ({method} {url}): {e}"),
        }
    }

    pub fn build_wiql(&self) -> String {
        let types = self.cfg.work_item_types.iter().map(|t| wiql_quote(t)).collect::<Vec<_>>().join(", ");
        let states = self.cfg.states.iter().map(|t| wiql_quote(t)).collect::<Vec<_>>().join(", ");
        format!("SELECT [System.Id] FROM WorkItems WHERE [System.TeamProject] = @project AND [System.AssignedTo] = @Me \
                 AND [System.WorkItemType] IN ({types}) AND [System.State] IN ({states}) ORDER BY [System.ChangedDate] ASC")
    }

    fn linked(relations: Option<&Value>) -> String {
        let mut found: Vec<&str> = vec![];
        for r in relations.and_then(|r| r.as_array()).into_iter().flatten() {
            let name = r.get("attributes").and_then(|a| a.get("name")).map(vstr).unwrap_or_default();
            let url = r.get("url").map(vstr).unwrap_or_default();
            if name == "Pull Request" || name == "Branch" || url.contains("/Git/PullRequestId/") || url.contains("/Git/Ref/") {
                let label = if url.contains("PullRequestId") || name == "Pull Request" { "Pull Request" } else { "Branch" };
                if !found.contains(&label) { found.push(label); }
            }
        }
        found.join(", ")
    }

    fn to_card(f: &Value, env_field: &str, relations: Option<&Value>, comments: &[Value]) -> Result<Card> {
        let mut desc = html_to_text(&jstr(f, "System.Description"));
        let repro = html_to_text(&jstr(f, "Microsoft.VSTS.TCM.ReproSteps"));
        if !repro.is_empty() {
            desc = crate::util::head_chars(format!("{desc}\n\nRepro steps:\n{repro}").trim(), MAX_TEXT);
        }
        let env = if env_field.is_empty() {
            None
        } else {
            match f.get(env_field) {
                Some(Value::Object(o)) => o.get("displayName").map(vstr),
                Some(Value::Null) | None => None,
                Some(v) => Some(vstr(v)),
            }
        }
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
        let wit = jstr(f, "System.WorkItemType");
        Ok(Card {
            number: jint(f, "System.Id", -1)?,
            revision: jint(f, "System.Rev", 0)?,
            ty: if wit.trim().eq_ignore_ascii_case("user story") { "Story".into() } else { wit },
            title: jstr(f, "System.Title"),
            description: desc,
            acceptance: html_to_text(&jstr(f, "Microsoft.VSTS.Common.AcceptanceCriteria")),
            environment: env,
            assigned_at: Some(jstr(f, "System.ChangedDate")).filter(|s| !s.is_empty()).unwrap_or_else(|| "1970-01-01T00:00:00Z".into()),
            links: Self::linked(relations),
            ado_state: jstr(f, "System.State"),
            info: build_info(f, relations, comments),
        })
    }

    /// The discussion on a work item, oldest first. Never fatal: a card without its comments is still a card.
    fn comments(&self, number: i64) -> Vec<Value> {
        let url = format!("{}/{}/_apis/wit/workItems/{number}/comments?api-version=7.1-preview.4", self.cfg.org_url, url_quote(&self.cfg.project));
        match self.http("GET", &url, None) {
            Ok(v) => v.get("comments").and_then(Value::as_array).cloned().unwrap_or_default(),
            Err(_) => vec![],
        }
    }
}

impl CardSource for AdoSource {
    fn current_state(&self, number: i64) -> Option<Result<String>> {
        let url = format!("{}/_apis/wit/workitems/{number}?fields=System.State&api-version={API}", self.cfg.org_url);
        Some(match self.http("GET", &url, None) {
            Ok(v) => v.pointer("/fields/System.State").map(vstr).ok_or_else(|| anyhow!("unexpected Azure DevOps response")),
            Err(e) if e.to_string().contains("HTTP 404") => Ok("Deleted".into()),
            Err(e) => Err(e),
        })
    }

    fn fetch(&self) -> Result<Vec<Card>> {
        let base = format!("{}/{}", self.cfg.org_url, url_quote(&self.cfg.project));
        let res = self.http("POST", &format!("{base}/_apis/wit/wiql?api-version={API}"), Some(json!({"query": self.build_wiql()})))?;
        let ids: Vec<Value> = res.get("workItems").and_then(|w| w.as_array())
            .map(|a| a.iter().filter_map(|w| w.get("id").cloned()).collect()).unwrap_or_default();
        let mut cards = vec![];
        for chunk in ids.chunks(200) {
            let batch = self.http("POST", &format!("{}/_apis/wit/workitemsbatch?api-version={API}", self.cfg.org_url),
                                  Some(json!({"ids": chunk, "$expand": "Relations"})))?;
            for item in batch.get("value").and_then(|v| v.as_array()).into_iter().flatten() {
                let mut f = item.get("fields").cloned().unwrap_or_else(|| json!({}));
                let o = f.as_object_mut().ok_or_else(|| anyhow!("unexpected work item shape"))?;
                if let Some(id) = item.get("id") { o.entry("System.Id").or_insert(id.clone()); }
                if let Some(rev) = item.get("rev") { o.entry("System.Rev").or_insert(rev.clone()); }
                let n = jint(&f, "System.Id", -1)?;
                let comments = if jint(&f, "System.CommentCount", 0).unwrap_or(0) > 0 { self.comments(n) } else { vec![] };
                cards.push(Self::to_card(&f, &self.cfg.environment_field, item.get("relations"), &comments)?);
            }
        }
        cards.sort_by(|a, b| (&a.assigned_at, a.number).cmp(&(&b.assigned_at, b.number)));
        Ok(cards)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_becomes_plain_text() {
        let t = html_to_text("<p>Steps:</p><ul><li>open &amp; click</li><li>boom&nbsp;now</li></ul><!-- c --><br/>done &#65;&#x42;");
        assert_eq!(t, "Steps:

- open & click

- boom now

done AB");
        assert_eq!(html_to_text(""), "");
        assert_eq!(html_to_text("1 < 2 & 3"), "1 < 2 & 3");
    }

    #[test]
    fn info_lists_what_the_board_shows() {
        let f = json!({ "System.Tags": "a; b", "System.AssignedTo": { "displayName": "Ann" }, "System.CommentCount": 2 });
        let rel = json!([
            { "rel": "ArtifactLink", "url": "vstfs:///Git/PullRequestId/p%2Fr%2F42", "attributes": { "name": "Pull Request" } },
            { "rel": "ArtifactLink", "url": "vstfs:///Git/Ref/p%2Fr%2FGBstory%2F1-x", "attributes": { "name": "Branch" } },
            { "rel": "AttachedFile", "url": "https://x/a", "attributes": { "name": "shot.png", "resourceSize": 2048 } },
            { "rel": "Hyperlink", "url": "https://example.com/x", "attributes": { "comment": "spec" } },
            { "rel": "System.LinkTypes.Hierarchy-Reverse", "url": "https://dev/_apis/wit/workItems/7" },
        ]);
        let cs = [json!({ "text": "<p>hi &amp; bye</p>", "createdBy": { "displayName": "Bob" }, "createdDate": "2026-01-01T00:00:00Z" })];
        let v: Value = serde_json::from_str(&build_info(&f, Some(&rel), &cs)).unwrap();
        assert_eq!(v["prs"][0]["id"], "42");
        assert_eq!(v["branches"][0], "story/1-x");
        assert_eq!((v["attachments"][0]["name"].as_str(), v["attachments"][0]["size"].as_i64()), (Some("shot.png"), Some(2048)));
        assert_eq!(v["hyperlinks"][0]["comment"], "spec");
        assert_eq!((v["related"][0]["kind"].as_str(), v["related"][0]["id"].as_i64()), (Some("Parent"), Some(7)));
        assert_eq!((v["comments"][0]["by"].as_str(), v["comments"][0]["text"].as_str()), (Some("Bob"), Some("hi & bye")));
        assert_eq!((v["assigned_to"].as_str(), v["comment_count"].as_i64()), (Some("Ann"), Some(2)));
    }

    #[test]
    fn wiql_escapes_quotes() {
        assert_eq!(wiql_quote("O'Brien"), "'O''Brien'");
    }
}
