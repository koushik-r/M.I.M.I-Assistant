"""Why a card is waiting on you, in plain words, and what to do about it.

Claude states the kind itself (NEEDS: ACCESS | CLARIFICATION | DETAILS | DECISION). For everything the dispatcher
itself decides (failures, skips) and for older answers without that line, a few conservative text rules are used;
anything they do not recognise is reported as a generic 'Needs your input' with the original text, never guessed at.
"""
from __future__ import annotations

import re

LABELS = {
    "ACCESS": "Access issue",
    "CLARIFICATION": "Needs clarification",
    "DETAILS": "Needs more details",
    "DECISION": "Needs a decision",
}
HINTS = {
    "ACCESS": "Fix the permission/credential, then press Retry (or Skip).",
    "CLARIFICATION": "Answer in the card (or resume its session), then press Retry.",
    "DETAILS": "Add the missing details to the card, then press Retry.",
    "DECISION": "Pick the approach (resume its session in Claude Code), then press Retry.",
}

# (kind, pattern) tried in order; first match wins
_RULES = (
    ("ACCESS", r"\b(blocked|permission|denied|not allowed|unauthori[sz]ed|credential|authenticat|forbidden|http 40[13]|"
               r"access)\b"),
    ("DETAILS", r"\b(repro steps|screenshot|not provided|missing (information|details|steps|attachment)|no (steps|details)|"
                r"need(s)? more (info|details)|attachment)\b"),
    ("CLARIFICATION", r"\b(unclear|ambiguous|clarif|contradict|which one|not sure (whether|which)|please confirm|confirm whether)\b"),
    ("DECISION", r"\b(which approach|two (options|approaches)|prefer|your (call|choice)|should i|decide)\b"),
)

_FAILURES = (
    (r"uncommitted changes", ("Repo not clean", "Commit or stash the changes in that repo, then press Retry.")),
    (r"push failed", ("Push failed", "Check the git credential / branch policy, then press Retry.")),
    (r"stopped by you", ("Stopped by you", "Fix it by hand in the repo, then press Retry (or Skip).")),
    (r"timed out", ("Timed out", "Press Retry once; if it times out again the card is too big to run unattended.")),
    (r"interrupted", ("Interrupted", "The dispatcher stopped mid-card; press Retry to run it again.")),
    (r"claude (exited|reported an error)|could not start claude", ("Claude failed to run", "Check `claude` works in a terminal, then press Retry.")),
    (r"internal error", ("Dispatcher error", "See data\\dispatcher.log, then press Retry.")),
    (r"base branch|not found|does not exist", ("Branch problem", "Check the base branch exists in that repo, then press Retry.")),
)


def kind_from_text(text: str) -> str:
    t = (text or "").lower()
    for kind, pat in _RULES:
        if re.search(pat, t):
            return kind
    return ""


def explain(state: str, reason: str | None, summary: str | None, needs: str | None) -> tuple[str, str]:
    """(short label, suggested action). ('', '') for states that are not waiting on the user."""
    reason, summary, needs = reason or "", summary or "", (needs or "").upper()
    if state == "NeedsInput":
        kind = needs if needs in LABELS else kind_from_text(summary or reason)
        if kind:
            return LABELS[kind], HINTS[kind]
        return "Needs your input", "Read what Claude asked (resume its session), then press Retry."
    if state == "Failed":
        low = reason.lower()
        for pat, (label, hint) in _FAILURES:
            if re.search(pat, low):
                return label, hint
        kind = kind_from_text(reason)
        if kind == "ACCESS":
            return LABELS["ACCESS"], HINTS["ACCESS"]
        return "Failed", "See the reason, fix it, then press Retry (or Skip)."
    if state == "Skipped":
        if reason.startswith("Already has"):
            return "Left alone (PR/branch exists)", ""
        if reason == "Skipped by user":
            return "Skipped by you", ""
        return "Skipped", "Read the reason, then press Retry or Skip."
    return "", ""
