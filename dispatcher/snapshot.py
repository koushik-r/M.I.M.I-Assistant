"""Read-only queue view for the companion: queue_state.json, rewritten atomically.
The companion never opens the SQLite file; this is the only thing it reads about the queue."""
from __future__ import annotations

import json
import os
from datetime import datetime, timezone
from pathlib import Path

from . import gitops, services, switch
from .diagnose import explain
from .manual import get_mode, get_poll_minutes
from .queue_db import REMOVED, Queue


def _progress(cfg, r):
    """What is already done for a blocked card, read from its branch: commits, changed files, whether it was pushed."""
    branch = r["branch"]
    if not branch:
        return None
    try:
        for repo in cfg.repos.values():
            ref = f"refs/heads/{branch}"
            if not gitops.ok(repo.path, "rev-parse", "-q", "--verify", ref):
                continue
            base = next((b for b in (r["base_branch"], "develop", "staging", "master", "uat")
                         if b and gitops.ok(repo.path, "rev-parse", "-q", "--verify", f"refs/heads/{b}")), None)
            if not base:
                return {"repo": repo.name, "base": "", "commits": [], "files": [], "file_count": 0,
                        "uncommitted": 0, "pushed": False}
            base_ref = f"refs/heads/{base}"
            commits = gitops.git(repo.path, "log", "--format=%h %s", "--max-count=20", f"{base_ref}..{ref}", check=False)
            files = gitops.git(repo.path, "diff", "--name-only", f"{base_ref}...{ref}", check=False).splitlines()
            dirty = gitops.git(repo.path, "status", "--porcelain", check=False).splitlines()
            return {"repo": repo.name, "base": base, "commits": commits.splitlines(), "files": files[:30],
                    "file_count": len(files), "uncommitted": len(dirty),
                    "pushed": gitops.ok(repo.path, "rev-parse", "-q", "--verify", f"refs/remotes/origin/{branch}")}
    except Exception:
        return None
    return None


def write_snapshot(cfg) -> None:
    try:
        q = Queue(cfg.db_path)
        svc, svc_note = services.describe(cfg)
        blockers = q.blockers()
        data = {
            "ts": datetime.now(timezone.utc).isoformat(timespec="seconds"),
            "offline_switch_on": switch.is_on(cfg),
            "halted_at": blockers[0]["number"] if blockers else None,
            "mode": get_mode(cfg),
            "ado_url": cfg.ado_project_url,
            "poll_interval_minutes": get_poll_minutes(cfg),
            "work_states": list(cfg.work_states),
            "fetch_states": list(cfg.states),
            "on_block": cfg.on_block,
            "services": svc,
            "services_note": svc_note,
            "cards": [{"number": r["number"], "type": r["type"], "title": r["title"],
                       "state": r["state"], "branch": r["branch"], "repo": r["repo"],
                       "reason": r["reason"], "summary": r["summary"], "approved": bool(r["approved"]),
                       "links": r["links"], "updated_at": r["updated_at"], "session_id": r["session_id"],
                       "ado_state": r["ado_state"],
                       "output": (r["output"] or "")[-4000:], "answer_pending": bool(r["answer"]),
                       "phase": r["phase"] or "", "run_at": r["run_at"] or "",
                       "work": _progress(cfg, r) if r["state"] in ("NeedsInput", "Failed") else None,
                       "workable": (not r["ado_state"]) or r["ado_state"] in cfg.work_states,
                       "waiting_for": explain(r["state"], r["reason"], r["summary"], r["needs"])[0],
                       "action": explain(r["state"], r["reason"], r["summary"], r["needs"])[1].replace("<n>", str(r["number"])),
                       } for r in q.all() if r["reason"] != REMOVED],
        }
        p = Path(cfg.snapshot_path)
        tmp = p.with_suffix(".tmp")
        tmp.write_text(json.dumps(data), encoding="utf-8")
        os.replace(tmp, p)
    except Exception:   # the companion is optional; it must never affect the queue
        pass
