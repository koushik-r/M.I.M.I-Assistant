"""Runs ONE card end to end. Queue gating (which card is next, halt/resume) is Stage 5."""
from __future__ import annotations

import logging
from pathlib import Path
import uuid
from dataclasses import dataclass

from . import events, gitops
from .claude_run import (ClaudeError, ClaudeStopped, ClaudeTimeout, build_prompt, build_resume_prompt, parse_reply,
                         run_claude, session_name)
from .guard import Skip, plan_card
from .lock import RunLock
from .postchecks import evaluate
from .queue_db import now as _now

log = logging.getLogger("dispatcher")


@dataclass
class Outcome:
    state: str
    reason: str = ""
    summary: str = ""
    repo: str | None = None
    base: str | None = None
    session_id: str | None = None
    ack: bool = False        # Skipped but not a problem: do not halt the queue
    needs: str = ""          # for NeedsInput: ACCESS | CLARIFICATION | DETAILS | DECISION (what Claude said it needs)


def _refresh(cfg) -> None:
    """The dashboard shows which pipeline step a running card is in; the snapshot is otherwise only written between cards."""
    from .snapshot import write_snapshot
    write_snapshot(cfg)


def _already_handled(reason: str) -> Outcome:
    return Outcome("Skipped", reason, ack=True)


def _execute(cfg, queue, card, plan) -> Outcome:
    # your typed answer for a card that was waiting on you: continue its own Claude session instead of starting over
    resuming = bool(card["answer"] and card["session_id"])
    # 0. a card that already has a Pull Request or branch is somebody's work in progress: never touch it
    try:
        links = card["links"]
    except (KeyError, IndexError):
        links = ""
    if links:
        return _already_handled(f"Already has a {links} linked in Azure DevOps; left alone")

    # 1. snapshot every repo before the run; refuse to start on a dirty work tree
    before = {}
    for name, r in cfg.repos.items():
        err = gitops.fetch(r.path)
        if err:
            log.warning("fetch failed in %s: %s", name, err)
        existing = gitops.branches_for_card(r.path, card["number"])
        if resuming:      # the card's own branch is expected when its session continues
            existing = [b for b in existing if b not in (plan.branch, "origin/" + plan.branch)]
        if existing:
            return _already_handled(f"Already has a branch in {name}: {', '.join(existing[:3])}; left alone")
        before[name] = gitops.snapshot(r.path)
        if not before[name].clean:
            return Outcome("Failed", f"repo {name} has uncommitted changes; refusing to start")

    # 2. run Claude headless, with a pre-assigned session id so it can be resumed later
    if resuming:
        session_id, prompt = card["session_id"], build_resume_prompt(plan, card["answer"])
    else:
        session_id, prompt = str(uuid.uuid4()), build_prompt(plan, card)
    queue.set_state(card["id"], "Running", session_id=session_id, answer="" if resuming else None, phase="claude")
    _refresh(cfg)
    try:
        res = run_claude(cfg, prompt, session_id, session_name(card), resume=resuming,
                         stop_file=Path(cfg.data_dir) / "actions" / f"{card['number']}.stop")
    except ClaudeStopped as e:
        return Outcome("Failed", str(e), session_id=session_id)
    except ClaudeTimeout as e:
        return Outcome("Failed", str(e), session_id=session_id)
    except ClaudeError as e:
        return Outcome("Failed", str(e), session_id=session_id)

    queue.set_state(card["id"], "Running", output=res.text[-8000:], phase="checking")
    _refresh(cfg)   # kept for the dashboard's "what is done" panel

    # 3. parse + post-check
    reply = parse_reply(res.text)
    after = {n: gitops.snapshot(r.path) for n, r in cfg.repos.items()}
    v = evaluate(cfg, plan, reply, before, after)
    repo = reply.repo if reply else None
    if v.state == "NeedsInput":
        return Outcome("NeedsInput", summary=v.reason, repo=repo, session_id=res.session_id,
                       needs=reply.needs if reply else "")
    if v.state != "Done":
        return Outcome(v.state, v.reason, repo=repo, base=v.base, session_id=res.session_id)

    # 4. all checks passed: push exactly that one branch (never forced)
    queue.set_state(card["id"], "Running", phase="pushing")
    _refresh(cfg)
    from .postchecks import find_repo
    path = find_repo(cfg, reply.repo).path
    try:
        gitops.push_branch(path, plan.branch)
    except (gitops.GitError, OSError) as e:
        return Outcome("Failed", f"push failed: {e}", repo=repo, base=v.base, session_id=res.session_id)
    summary = reply.summary + (f" [{v.note}]" if v.note else "")
    return Outcome("Done", summary=summary, repo=repo, base=v.base, session_id=res.session_id)


def process_card(cfg, queue, card, summary_writer) -> str | None:
    """Returns the final state, or None if the card was not started (lock held / not Queued)."""
    try:
        plan = plan_card(card["type"], card["number"], card["title"], card["environment"],
                         cfg.default_environment_by_type)
    except Skip as e:
        return _finish(cfg, queue, card, None, Outcome("Skipped", str(e)), summary_writer)

    lock = RunLock(cfg.lock_path)
    if not lock.acquire():
        log.info("card %s not started: another run holds the lock", card["number"])
        return None
    try:
        if not queue.set_state(card["id"], "Running", expect="Queued",
                               branch=plan.branch, base_branch=plan.base, phase="preparing", run_at=_now()):
            return None
        events.emit(cfg, "started", number=card["number"], branch=plan.branch)
        try:
            out = _execute(cfg, queue, card, plan)
        except Exception as e:  # never leave a card Running
            log.exception("card %s crashed", card["number"])
            out = Outcome("Failed", f"internal error: {type(e).__name__}: {e}")
        return _finish(cfg, queue, card, plan, out, summary_writer)
    finally:
        lock.release()


def _finish(cfg, queue, card, plan, out: Outcome, summary_writer) -> str:
    text = out.summary if out.state in ("Done", "NeedsInput") else out.reason
    queue.set_state(card["id"], out.state, reason=out.reason or None, summary=out.summary or None,
                    repo=out.repo, base_branch=out.base, session_id=out.session_id, needs=out.needs or None, phase="")
    if out.ack:
        queue.ack_blocker(card["id"])
    raised = card["environment"] or "not set"
    worked_uat = False
    try:
        p = plan or plan_card(card["type"], card["number"], card["title"], card["environment"],
                              cfg.default_environment_by_type)
        raised, worked_uat = p.env.original, p.env.production_to_uat
    except Skip:
        pass
    summary_writer.card(type_=card["type"], number=card["number"], raised_in=raised,
                        branch=plan.branch if plan else "-", status=out.state, summary=text,
                        worked_on_uat=worked_uat)
    events.emit_result(cfg, number=card["number"], type_=card["type"], state=out.state,
                       branch=plan.branch if plan else None, summary=text, environment=raised)
    log.info("card %s -> %s %s", card["number"], out.state, text[:120])
    return out.state
