"""Queue gating: strict one-at-a-time processing, halt on any non-Done card, crash recovery."""
from __future__ import annotations

import logging
import time
from pathlib import Path

from . import events, switch
from .guard import Skip, plan_card
from .lock import RunLock
from .manual import consume_actions, consume_approvals, get_mode, get_poll_minutes
from .poller import poll_once
from .worker import process_card

log = logging.getLogger("dispatcher")


def _raised_in(cfg, card) -> str:
    try:
        return plan_card(card["type"], card["number"], card["title"], card["environment"],
                         cfg.default_environment_by_type).env.original
    except Skip:
        return card["environment"] or "not set"


def startup_recovery(cfg, queue, writer) -> int:
    """A card left Running by a crash becomes Failed (and so halts the queue).
    Never touches a card whose run is genuinely alive (lock held by a live process)."""
    running = queue.running()
    if not running:
        return 0
    lock = RunLock(cfg.lock_path)
    if lock.path.exists() and not lock.is_stale():
        log.info("a run is active (PID %s); crash recovery skipped", lock.holder())
        return 0
    lock.path.unlink(missing_ok=True)
    writer.run_started()
    n = 0
    for r in running:
        if queue.set_state(r["id"], "Failed", expect="Running",
                           reason="Interrupted: dispatcher stopped while card was Running"):
            n += 1
            writer.card(type_=r["type"], number=r["number"], raised_in=_raised_in(cfg, r),
                        branch=r["branch"], status="Failed",
                        summary="Interrupted: dispatcher stopped while card was Running")
            events.emit_result(cfg, number=r["number"], type_=r["type"], state="Failed", branch=r["branch"],
                               summary="Interrupted: dispatcher stopped while card was Running",
                               environment=_raised_in(cfg, r))
            log.warning("card %s was Running after a crash -> Failed", r["number"])
    writer.run_ended()
    return n


def drain(cfg, queue, writer, process=process_card, check=None) -> dict:
    """Process queued cards strictly one at a time until the queue is empty, halted or switched off."""
    if not switch.is_on(cfg):
        return {"idle": "switch off"}
    startup_recovery(cfg, queue, writer)
    result = {"processed": [], "halted_at": None}
    started = False
    while True:
        if not switch.is_on(cfg):          # the card that was running has finished; now stop
            result["stopped"] = "switch off"
            break
        consume_actions(cfg, queue)        # your Retry/Skip clicks from the companion
        blocker = queue.blockers()
        if blocker and cfg.on_block == "halt":
            b = blocker[0]
            result["halted_at"] = b["number"]
            if not started:
                log.info("queue halted: card %s is %s; use 'queue resume', 'queue retry %s' or 'queue skip %s'",
                         b["number"], b["state"], b["number"], b["number"])
            break
        consume_approvals(cfg, queue)
        row = queue.next_queued(approved_only=(get_mode(cfg) == "manual"), work_states=cfg.work_states)
        if row is None:
            break
        if check is not None:              # last look at Azure DevOps: never start a card that was closed or taken meanwhile
            try:
                st = check(row["number"])
            except Exception as e:
                log.warning("could not confirm card %s in Azure DevOps (%s); not starting it", row["number"], e)
                result["stopped"] = "state check failed"
                break
            if st and st not in cfg.work_states:
                queue.set_ado_state(row["number"], st)
                log.info("card %s is now '%s' in Azure DevOps; not starting it", row["number"], st)
                continue
        if not started:
            writer.run_started()
            started = True
        state = process(cfg, queue, row, writer)
        if state is None:                  # lock held elsewhere / card no longer Queued
            result["stopped"] = "lock busy"
            break
        result["processed"].append((row["number"], state))
        if state != "Done" and queue.blockers() and cfg.on_block == "continue":
            # the blocked card waits for you (Retry / Skip); the other cards carry on
            result["blocked"] = result.get("blocked", []) + [row["number"]]
            events.emit(cfg, "blocked", number=row["number"], state=state)
            continue
        if state != "Done" and queue.blockers():     # a card left alone (already has a PR/branch) blocks nothing
            result["halted_at"] = row["number"]
            halted_label = writer.last_label
            for r in queue.all():
                if r["state"] == "Queued":
                    writer.not_started(type_=r["type"], number=r["number"],
                                       raised_in=_raised_in(cfg, r), halted_at=halted_label)
            events.emit(cfg, "halted", number=row["number"], state=state)
            break
    if started:
        writer.run_ended()
    return result


def write_loop_state(cfg, next_poll: float, last_poll: dict | None = None) -> None:
    """Heartbeat for the companion: is the loop alive, and when does it poll next. Best effort."""
    import json
    import os
    from pathlib import Path
    path = Path(cfg.data_dir) / "loop_state.json"
    tmp = path.with_suffix(".tmp")
    try:
        tmp.write_text(json.dumps({"pid": os.getpid(), "next_poll": next_poll, "updated": time.time(),
                                   "interval_s": get_poll_minutes(cfg) * 60,
                                   "last_poll": last_poll}), encoding="utf-8")
        os.replace(tmp, path)
    except OSError:
        log.debug("could not write loop_state.json", exc_info=True)


def run_loop(cfg, queue, source, writer, stop=lambda: False, tick_seconds=30) -> None:
    """Poll every poll_interval_minutes, drain whenever the switch is ON and the queue is not halted."""
    next_poll = 0.0
    last_poll = None
    interval = get_poll_minutes(cfg)
    from .services import refresh
    while not stop():
        cfg = refresh(cfg)                   # services added/disabled in Mimi's Settings apply on the next tick
        new_iv = get_poll_minutes(cfg)
        if new_iv != interval:               # changed in Settings: count from the last poll
            interval = new_iv
            base = last_poll["at"] if last_poll else time.time()
            next_poll = max(base + interval * 60, time.time()) if next_poll else next_poll
        poll_flag = Path(cfg.data_dir) / "poll_now"          # your 'Poll now' click in Mimi
        if poll_flag.exists():
            poll_flag.unlink(missing_ok=True)
            try:
                res = poll_once(cfg, queue, source, force=True)
                last_poll = {"at": time.time(), "ok": "error" not in res, "error": res.get("error"),
                             "new": res.get("new", 0), "updated": res.get("updated", 0)}
                if switch.is_on(cfg):
                    next_poll = time.time() + get_poll_minutes(cfg) * 60
            except Exception:
                log.exception("manual poll error")
        try:                                 # your clicks only change bookkeeping, so they apply even when the dispatcher is off
            consume_actions(cfg, queue)
            consume_approvals(cfg, queue)
        except Exception:
            log.exception("could not apply your clicks")
        if switch.is_on(cfg):
            try:
                if time.time() >= next_poll:
                    next_poll = time.time() + get_poll_minutes(cfg) * 60
                    res = poll_once(cfg, queue, source)
                    last_poll = {"at": time.time(), "ok": "error" not in res, "error": res.get("error"),
                                 "new": res.get("new", 0), "updated": res.get("updated", 0)}
                drain(cfg, queue, writer, check=getattr(source, "current_state", None))
            except Exception:   # an unexpected error must not kill the loop; try again next tick
                log.exception("run loop error")
        write_loop_state(cfg, next_poll, last_poll)
        from .snapshot import write_snapshot
        write_snapshot(cfg)
        for _ in range(tick_seconds):
            if stop():
                return
            time.sleep(1)

