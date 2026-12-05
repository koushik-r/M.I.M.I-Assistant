"""Post-checks, run by code after Claude finishes. Claude's own claims are never trusted.

Order: (1) global safety (protected branches / other repos untouched) -> (2) STATUS QUESTION
-> (3) branch checks. Only a clean pass reaches the push.
"""
from __future__ import annotations

from dataclasses import dataclass

from . import gitops
from .guard import Skip, base_branch


@dataclass
class Verdict:
    state: str            # Done | NeedsInput | Failed | Skipped   (Done = safe to push)
    reason: str = ""
    base: str | None = None
    note: str = ""        # non-fatal remark for the summary


def find_repo(cfg, name: str):
    want = (name or "").strip().lower()
    for r in cfg.repos.values():
        if r.name.lower() == want:
            return r
    return None


def global_checks(cfg, before: dict, after: dict, chosen: str | None) -> str | None:
    """Failure reason or None. Protected branches are checked in EVERY configured repo; repos
    other than the reported one must be completely untouched."""
    for name in cfg.repos:
        b, a = before[name], after[name]
        if b.protected() != a.protected():
            changed = [k for k in b.protected() if b.protected()[k] != a.protected()[k]]
            return f"protected branch changed in {name}: {', '.join(changed)}"
        if chosen and name != chosen:
            if b.head_sha != a.head_sha or b.head_ref != a.head_ref or b.local != a.local:
                return f"unexpected change in repo {name} (not the repo reported)"
    return None


def moved_other(b, a, branch) -> list:
    """Branches other than the feature branch that were created, moved or deleted."""
    return sorted(k for k in set(a.local) | set(b.local)
                  if k != branch and a.local.get(k) != b.local.get(k))


def evaluate(cfg, plan, reply, before: dict, after: dict) -> Verdict:
    repo = find_repo(cfg, reply.repo) if reply else None
    chosen = repo.name if repo else None
    bad = global_checks(cfg, before, after, chosen)
    if bad:
        return Verdict("Failed", bad)
    if reply is None:
        return Verdict("Failed", "reply did not end with valid REPO: and STATUS: lines")
    if repo is None:
        return Verdict("Failed", f"unknown repo reported: {reply.repo!r}")
    if reply.status == "QUESTION":
        return Verdict("NeedsInput", reply.summary)

    b, a, path, branch = before[repo.name], after[repo.name], repo.path, plan.branch
    try:
        base = base_branch(plan.env.effective, repo.kind, existing_branches=set(b.local))
    except Skip as e:
        return Verdict("Skipped", str(e))
    existed = branch in b.local
    verdict = None
    if branch not in a.local:
        others = sorted(set(a.local) - set(b.local))
        verdict = f"branch '{branch}' does not exist in {repo.name}" + (
            f" (new branches found: {', '.join(others)})" if others else "")
    elif moved_other(b, a, branch):
        verdict = f"other branches changed in {repo.name}: {', '.join(moved_other(b, a, branch))}"
    elif not gitops.is_ancestor(path, b.local[base], branch):
        verdict = f"branch '{branch}' does not descend from {base} @ {b.local[base][:10]}"
    elif existed and a.local[branch] == b.local[branch]:
        verdict = f"existing branch '{branch}' received no new commits"
    elif gitops.count_commits(path, b.local[base], branch) < 1:
        verdict = f"branch '{branch}' has no commits beyond {base}"
    elif branch in b.remote and not gitops.is_ancestor(path, b.remote[branch], branch):
        verdict = f"origin/{branch} exists and has diverged from the local branch"
    if verdict:
        # an already-existing branch that no longer passes is Skipped with a note, not Failed
        return Verdict("Skipped" if existed else "Failed", verdict, base=base)

    notes = []
    if not a.clean:
        notes.append("uncommitted changes were left in the working tree")
    if b.remote.get(base) and b.remote[base] != b.local[base]:
        n = gitops.git(path, "rev-list", "--count", f"{b.local[base]}..{b.remote[base]}", check=False)
        notes.append(f"local {base} was {n} commit(s) behind origin/{base} when work started")
    return Verdict("Done", base=base, note="; ".join(notes))
