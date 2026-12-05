"""Poller: enqueue only, never start work. Does nothing when the offline switch is OFF."""
from __future__ import annotations

import logging
import time

from . import events, switch
from .config import ConfigError
from .sources import AdoError, CardSource

log = logging.getLogger("dispatcher")


def poll_once(cfg, queue, source: CardSource, force: bool = False) -> dict:
    """Fetch the cards and queue them (never starts work). `force` is for your manual 'Poll now': it ignores the
    offline switch, because reading cards from Azure DevOps changes nothing there."""
    if not force and not switch.is_on(cfg):
        log.info("poll skipped: offline switch is OFF")
        return {"skipped": "switch off"}
    try:
        cards = source.fetch()
    except (AdoError, ConfigError) as e:
        log.warning("poll failed: %s", e)
        return {"error": str(e)}
    counts = {"new": 0, "updated": 0, "known": 0}
    for c in cards:
        r = queue.ingest(c.number, c.revision, c.type, c.title, c.description,
                         c.acceptance, c.environment, c.assigned_at, c.links, c.ado_state)
        counts[r] += 1
        if r != "known":
            log.info("card %s r%s %s: %s", c.number, c.revision, c.type, r)
            events.emit(cfg, "queued", number=c.number, type=c.type, change=r)
    gone = queue.mark_off_board(c.number for c in cards)
    if gone:
        log.info("%d queued card(s) no longer on the board; left alone", gone)
    return counts


def poll_forever(cfg, queue, source: CardSource, stop=lambda: False) -> None:
    while not stop():
        poll_once(cfg, queue, source)
        for _ in range(cfg.poll_interval_minutes * 60):
            if stop():
                return
            time.sleep(1)
