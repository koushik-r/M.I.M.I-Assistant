"""Manual mode: you decide which queued card gets worked on.

auto   = every Queued card runs, in the usual order (the original behaviour).
manual = only cards you approved run. Nothing else is started, however long it waits.

The mode lives in data/mode.txt (written by `py -m dispatcher mode` or the companion); when that file is
missing, config `queue.mode` applies. The companion approves a card by dropping a file named after the card
number into data/approve/; the loop picks those up on its next tick and deletes them.
"""
from __future__ import annotations

import logging
import os
from pathlib import Path

log = logging.getLogger("dispatcher")


def get_mode(cfg) -> str:
    try:
        v = Path(cfg.mode_path).read_text(encoding="utf-8").strip().lower()
        if v in ("auto", "manual"):
            return v
    except OSError:
        pass
    return cfg.queue_mode


def set_mode(cfg, mode: str) -> None:
    if mode not in ("auto", "manual"):
        raise ValueError("mode must be auto or manual")
    p = Path(cfg.mode_path)
    p.parent.mkdir(parents=True, exist_ok=True)
    tmp = p.with_suffix(".tmp")
    tmp.write_text(mode + "\n", encoding="utf-8")
    os.replace(tmp, p)


def get_poll_minutes(cfg) -> int:
    """Poll interval: data/poll_minutes.txt (set from Mimi's Settings) wins over config queue.poll_interval_minutes."""
    try:
        v = int(Path(cfg.data_dir, "poll_minutes.txt").read_text(encoding="utf-8").strip())
        if 1 <= v <= 1440:
            return v
    except (OSError, ValueError):
        pass
    return cfg.poll_interval_minutes


def consume_actions(cfg, queue) -> list[tuple[int, str]]:
    """Retry/skip requests from the companion: files named <card number>.retry or <card number>.skip."""
    done = []
    d = Path(cfg.data_dir) / "actions"
    if not d.is_dir():
        return done
    for f in sorted(d.iterdir()):
        stem, _, kind = f.name.partition(".")
        try:
            n = int(stem)
        except ValueError:
            f.unlink(missing_ok=True)
            continue
        try:
            if kind == "remove":
                queue.remove(n)
            elif kind == "stop":
                continue                  # picked up by the running Claude call itself; leave the file for it
            elif kind == "answer":        # your typed answer: resume the card's Claude session with it
                queue.give_answer(n, f.read_text(encoding="utf-8", errors="replace"), work_states=cfg.work_states)
            elif kind == "retry":
                queue.requeue(n, work_states=cfg.work_states)
            elif kind == "skip":
                queue.user_skip(n)
            else:
                f.unlink(missing_ok=True)
                continue
            done.append((n, kind))
            log.info("card %s: %s requested by you", n, kind)
        except ValueError as e:
            log.info("%s for card %s ignored: %s", kind, n, e)
        f.unlink(missing_ok=True)
    return done


def consume_approvals(cfg, queue) -> list[int]:
    """Apply approval files from the companion. A file for a card that cannot be approved is just dropped."""
    done = []
    d = Path(cfg.approve_dir)
    if not d.is_dir():
        return done
    for f in sorted(d.iterdir()):
        try:
            n = int(f.name.split(".")[0])
        except ValueError:
            f.unlink(missing_ok=True)
            continue
        try:
            queue.approve(n, on=(f.suffix != ".off"), work_states=cfg.work_states)
            done.append(n)
            log.info("card %s %s by you", n, "unapproved" if f.suffix == ".off" else "approved")
        except ValueError as e:
            log.info("approval for card %s ignored: %s", n, e)
        f.unlink(missing_ok=True)
    return done
