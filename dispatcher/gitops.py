"""Thin, shell-free git helpers. Every argument is a list element, never a shell string."""
from __future__ import annotations

import os
import re
import subprocess
from dataclasses import dataclass, field

from .guard import PROTECTED_BRANCHES

_ENV = {**os.environ, "GIT_TERMINAL_PROMPT": "0", "GCM_INTERACTIVE": "never"}
BRANCH_RE = re.compile(r"^(story|defect|bug|issue)/[0-9]+(-[a-z0-9]+(-[a-z0-9]+)*)?$")


class GitError(Exception):
    pass


def scrub(text: str) -> str:
    """Remove credentials embedded in URLs from git output before it is logged/stored."""
    return re.sub(r"(://)[^/@\s]+@", r"\1***@", text or "")


def git(path, *args, check=True, timeout=300) -> str:
    p = subprocess.run(["git", "-C", str(path), *args], capture_output=True, text=True,
                       encoding="utf-8", errors="replace", timeout=timeout, env=_ENV)
    if check and p.returncode != 0:
        raise GitError(scrub((p.stderr or p.stdout).strip().splitlines()[-1] if (p.stderr or p.stdout).strip()
                             else f"git {args[0]} failed ({p.returncode})"))
    return p.stdout.strip()


def ok(path, *args) -> bool:
    return subprocess.run(["git", "-C", str(path), *args], capture_output=True, env=_ENV).returncode == 0


@dataclass
class Snapshot:
    head_ref: str = ""
    head_sha: str = ""
    local: dict = field(default_factory=dict)     # branch -> sha
    remote: dict = field(default_factory=dict)    # origin/<branch> -> sha
    clean: bool = True

    def protected(self) -> dict:
        d = {}
        for b in PROTECTED_BRANCHES:
            d[f"local:{b}"] = self.local.get(b)
            d[f"origin:{b}"] = self.remote.get(b)
        return d


def branches_for_card(path, number) -> list[str]:
    """Local or origin branches whose name carries this card number (e.g. bug/283806-fix-x, origin/story/283806-y).
    The number must stand alone (not inside a longer digit run)."""
    pat = re.compile(rf"(?<![0-9]){int(number)}(?![0-9])")
    out = git(path, "for-each-ref", "--format=%(refname)", "refs/heads", "refs/remotes/origin", check=False)
    found = []
    for ref in out.splitlines():
        name = ref.split("/", 2)[2] if ref.count("/") >= 2 else ref
        if ref.startswith("refs/remotes/origin/"):
            name = ref[len("refs/remotes/origin/"):]
            if name == "HEAD":
                continue
            name = "origin/" + name
        else:
            name = ref[len("refs/heads/"):]
        if pat.search(name):
            found.append(name)
    return found


def fetch(path) -> str | None:
    """Best-effort `git fetch origin` (download only). Returns an error string or None."""
    try:
        git(path, "fetch", "--quiet", "origin", timeout=300)
        return None
    except (GitError, subprocess.TimeoutExpired) as e:
        return str(e) or "fetch timed out"


def snapshot(path) -> Snapshot:
    s = Snapshot()
    s.head_ref = git(path, "symbolic-ref", "-q", "HEAD", check=False)
    s.head_sha = git(path, "rev-parse", "-q", "--verify", "HEAD", check=False)
    out = git(path, "for-each-ref", "--format=%(refname)%09%(objectname)", "refs/heads", "refs/remotes/origin")
    for line in out.splitlines():
        ref, sha = line.split("\t")
        if ref.startswith("refs/heads/"):
            s.local[ref[len("refs/heads/"):]] = sha
        elif ref.startswith("refs/remotes/origin/") and not ref.endswith("/HEAD"):
            s.remote[ref[len("refs/remotes/origin/"):]] = sha
    s.clean = git(path, "status", "--porcelain") == ""
    return s


def is_ancestor(path, ancestor, descendant) -> bool:
    return ok(path, "merge-base", "--is-ancestor", ancestor, descendant)


def count_commits(path, base_sha, branch) -> int:
    return int(git(path, "rev-list", "--count", f"{base_sha}..refs/heads/{branch}"))


def push_branch(path, branch) -> None:
    """Push exactly one feature branch, explicit refspec, never forced."""
    if not BRANCH_RE.match(branch) or branch in PROTECTED_BRANCHES:
        raise GitError(f"refusing to push unexpected branch name: {branch!r}")
    ref = f"refs/heads/{branch}"
    git(path, "push", "--no-verify", "origin", f"{ref}:{ref}", timeout=600)
