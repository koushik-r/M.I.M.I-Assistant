"""Append-only event file (JSON lines) that the read-only companion watches."""
from __future__ import annotations

import json
from datetime import datetime, timezone
from pathlib import Path


def emit(cfg, kind: str, **data) -> None:
    rec = {"ts": datetime.now(timezone.utc).isoformat(timespec="seconds"), "kind": kind, **data}
    try:
        p = Path(cfg.companion_watch_file)
        p.parent.mkdir(parents=True, exist_ok=True)
        with open(p, "a", encoding="utf-8", newline="\n") as f:
            f.write(json.dumps(rec) + "\n")
    except OSError:
        pass  # the companion is optional; never let it affect the queue
    from .snapshot import write_snapshot   # keep the companion's read-only queue view current
    write_snapshot(cfg)


STATUS_LABEL = {"Done": "Done", "NeedsInput": "Needs your input", "Failed": "Failed", "Skipped": "Skipped"}


def emit_result(cfg, *, number, type_, state, branch=None, summary="", environment=None) -> None:
    """One result line. Carries both the dispatcher's own fields (kind/number/state) and the fields the
    Mimi companion reads (status/type/card/environment/branch/summary); lines without `status` are ignored by it."""
    emit(cfg, "result", number=number, state=state, status=STATUS_LABEL.get(state, state), type=type_,
         card=str(number), environment=environment or "", branch=branch, summary=(summary or "")[:300])
