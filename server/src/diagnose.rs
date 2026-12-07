//! Why a card is waiting on you, in plain words, and what to do about it.
use regex::Regex;
use std::sync::LazyLock;

fn label(kind: &str) -> &'static str {
    match kind {
        "ACCESS" => "Access issue",
        "CLARIFICATION" => "Needs clarification",
        "DETAILS" => "Needs more details",
        _ => "Needs a decision",
    }
}
fn hint(kind: &str) -> &'static str {
    match kind {
        "ACCESS" => "Fix the permission/credential, then press Retry (or Skip).",
        "CLARIFICATION" => "Answer in the card (or resume its session), then press Retry.",
        "DETAILS" => "Add the missing details to the card, then press Retry.",
        _ => "Pick the approach (resume its session in Claude Code), then press Retry.",
    }
}

static RULES: LazyLock<Vec<(&'static str, Regex)>> = LazyLock::new(|| {
    [
        ("ACCESS", r"\b(blocked|permission|denied|not allowed|unauthori[sz]ed|credential|authenticat|forbidden|http 40[13]|access)\b"),
        ("DETAILS", r"\b(repro steps|screenshot|not provided|missing (information|details|steps|attachment)|no (steps|details)|need(s)? more (info|details)|attachment)\b"),
        ("CLARIFICATION", r"\b(unclear|ambiguous|clarif|contradict|which one|not sure (whether|which)|please confirm|confirm whether)\b"),
        ("DECISION", r"\b(which approach|two (options|approaches)|prefer|your (call|choice)|should i|decide)\b"),
    ]
    .into_iter()
    .map(|(k, p)| (k, Regex::new(p).unwrap()))
    .collect()
});

static FAILURES: LazyLock<Vec<(Regex, &'static str, &'static str)>> = LazyLock::new(|| {
    [
        (r"uncommitted changes", "Repo not clean", "Commit or stash the changes in that repo, then press Retry."),
        (r"push failed", "Push failed", "Check the git credential / branch policy, then press Retry."),
        (r"stopped by you", "Stopped by you", "Fix it by hand in the repo, then press Retry (or Skip)."),
        (r"timed out", "Timed out", "Press Retry once; if it times out again the card is too big to run unattended."),
        (r"interrupted", "Interrupted", "The Work Manager stopped mid-card; press Retry to run it again."),
        (r"claude (exited|reported an error)|could not start claude", "Claude failed to run", "Check `claude` works in a terminal, then press Retry."),
        (r"internal error", "Work Manager error", "See data\\work-manager.log, then press Retry."),
        (r"base branch|not found|does not exist", "Branch problem", "Check the base branch exists in that repo, then press Retry."),
    ]
    .into_iter()
    .map(|(p, l, h)| (Regex::new(p).unwrap(), l, h))
    .collect()
});

fn kind_from_text(text: &str) -> &'static str {
    let t = text.to_lowercase();
    RULES.iter().find(|(_, re)| re.is_match(&t)).map_or("", |(k, _)| k)
}

/// (short label, suggested action); empty strings for states that are not waiting on the user.
pub fn explain(state: &str, reason: &str, summary: &str, needs: &str) -> (String, String) {
    let needs = needs.to_uppercase();
    let s = |a: &str, b: &str| (a.to_string(), b.to_string());
    match state {
        "NeedsInput" => {
            let kind = if ["ACCESS", "CLARIFICATION", "DETAILS", "DECISION"].contains(&needs.as_str()) {
                needs.as_str()
            } else {
                kind_from_text(if summary.is_empty() { reason } else { summary })
            };
            if kind.is_empty() {
                s("Needs your input", "Read what Claude asked (resume its session), then press Retry.")
            } else {
                s(label(kind), hint(kind))
            }
        }
        "Failed" => {
            let low = reason.to_lowercase();
            if let Some((_, l, h)) = FAILURES.iter().find(|(re, _, _)| re.is_match(&low)) {
                return s(l, h);
            }
            if kind_from_text(reason) == "ACCESS" {
                return s(label("ACCESS"), hint("ACCESS"));
            }
            s("Failed", "See the reason, fix it, then press Retry (or Skip).")
        }
        "Skipped" => {
            if reason.starts_with("Already has") {
                s("Left alone (PR/branch exists)", "")
            } else if reason == "Skipped by user" {
                s("Skipped by you", "")
            } else {
                s("Skipped", "Read the reason, then press Retry or Skip.")
            }
        }
        _ => s("", ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explains_blocked_cards() {
        assert_eq!(explain("NeedsInput", "", "", "decision").0, "Needs a decision");
        assert_eq!(explain("NeedsInput", "", "permission denied for git", "").0, "Access issue");
        assert_eq!(explain("NeedsInput", "", "hmm", "").0, "Needs your input");
        assert_eq!(explain("Failed", "repo X has uncommitted changes", "", "").0, "Repo not clean");
        assert_eq!(explain("Skipped", "Skipped by user", "", "").0, "Skipped by you");
        assert_eq!(explain("Done", "", "", ""), (String::new(), String::new()));
    }
}
