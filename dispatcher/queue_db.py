"""Persistent SQLite queue. Strict one-at-a-time ordering by assignment time."""
from __future__ import annotations

import sqlite3
from contextlib import contextmanager
from datetime import datetime, timezone

REMOVED = "Removed by user"
BLOCKING = ("NeedsInput", "Failed", "Skipped")
STATES = ("Queued", "Running", "Done", "NeedsInput", "Failed", "Skipped")

SCHEMA = """
CREATE TABLE IF NOT EXISTS cards (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  number INTEGER NOT NULL,
  revision INTEGER NOT NULL,
  type TEXT NOT NULL,
  title TEXT NOT NULL DEFAULT '',
  description TEXT NOT NULL DEFAULT '',
  acceptance TEXT NOT NULL DEFAULT '',
  environment TEXT,
  assigned_at TEXT NOT NULL,
  state TEXT NOT NULL DEFAULT 'Queued'
    CHECK (state IN ('Queued','Running','Done','NeedsInput','Failed','Skipped')),
  branch TEXT,
  base_branch TEXT,
  repo TEXT,
  session_id TEXT,
  reason TEXT,
  summary TEXT,
  enqueued_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  UNIQUE (number, revision)
);
CREATE INDEX IF NOT EXISTS ix_cards_order ON cards (assigned_at, id);
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
"""


# Strict processing order: Story, Bug, Defect, Issue; then oldest first within a type.
ORDER_BY = ("CASE type WHEN 'Story' THEN 1 WHEN 'Bug' THEN 2 WHEN 'Defect' THEN 3 "
            "WHEN 'Issue' THEN 4 ELSE 99 END, assigned_at, id")


def now() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="seconds")


class Queue:
    def __init__(self, path):
        self.path = str(path)
        with self._conn() as c:
            c.executescript(SCHEMA)
            have = {r["name"] for r in c.execute("PRAGMA table_info(cards)")}
            if "approved" not in have:      # you chose this card to run while in manual mode
                c.execute("ALTER TABLE cards ADD COLUMN approved INTEGER NOT NULL DEFAULT 0")
            if "ado_state" not in have:     # the card's State in Azure DevOps at the last poll
                c.execute("ALTER TABLE cards ADD COLUMN ado_state TEXT NOT NULL DEFAULT ''")
            if "needs" not in have:         # what Claude says it needs: ACCESS / CLARIFICATION / DETAILS / DECISION
                c.execute("ALTER TABLE cards ADD COLUMN needs TEXT NOT NULL DEFAULT ''")
            if "links" not in have:         # linked Pull Request / Branch seen in Azure DevOps
                c.execute("ALTER TABLE cards ADD COLUMN links TEXT NOT NULL DEFAULT ''")
            if "output" not in have:        # Claude's last message for the card: what it did, or what it asked
                c.execute("ALTER TABLE cards ADD COLUMN output TEXT NOT NULL DEFAULT ''")
            if "phase" not in have:         # while Running: preparing / claude / checking / pushing (shown as a pipeline)
                c.execute("ALTER TABLE cards ADD COLUMN phase TEXT NOT NULL DEFAULT ''")
            if "run_at" not in have:        # when the current run started (for the dashboard's elapsed timer)
                c.execute("ALTER TABLE cards ADD COLUMN run_at TEXT NOT NULL DEFAULT ''")
            if "answer" not in have:        # your typed answer, waiting to be sent to the card's Claude session
                c.execute("ALTER TABLE cards ADD COLUMN answer TEXT NOT NULL DEFAULT ''")

    @contextmanager
    def _conn(self):
        c = sqlite3.connect(self.path, timeout=30, isolation_level=None)
        c.row_factory = sqlite3.Row
        c.execute("PRAGMA journal_mode=WAL")
        try:
            yield c
        finally:
            c.close()

    def enqueue(self, number, revision, type_, title, description, acceptance,
                environment, assigned_at, links="", ado_state="") -> bool:
        """Returns False if (number, revision) is already known (dedupe)."""
        t = now()
        with self._conn() as c:
            try:
                c.execute(
                    "INSERT INTO cards (number,revision,type,title,description,acceptance,"
                    "environment,assigned_at,enqueued_at,updated_at,links,ado_state) VALUES (?,?,?,?,?,?,?,?,?,?,?,?)",
                    (number, revision, type_, title, description, acceptance,
                     environment, assigned_at, t, t, links or "", ado_state or ""))
                return True
            except sqlite3.IntegrityError:
                return False

    def ingest(self, number, revision, type_, title, description, acceptance,
               environment, assigned_at, links="", ado_state="") -> str:
        """Poller entry point. Returns 'new', 'updated' or 'known'.

        - same (number, revision): 'known' (dedupe).
        - number seen before in any state other than Queued: 'known'. A finished or
          blocked card is never silently re-run because someone edited it.
        - number still Queued with an older revision: refresh its content in place.
        """
        if self.enqueue(number, revision, type_, title, description, acceptance,
                        environment, assigned_at, links, ado_state):
            # a new row was inserted; undo it if an older row for this number exists
            with self._conn() as c:
                rows = c.execute("SELECT id, revision, state FROM cards WHERE number=? "
                                 "AND revision<? ORDER BY revision DESC", (number, revision)).fetchall()
                if rows:
                    c.execute("DELETE FROM cards WHERE number=? AND revision=?", (number, revision))
                    old = rows[0]
                    if old["state"] == "Queued":
                        c.execute(
                            "UPDATE cards SET revision=?,type=?,title=?,description=?,acceptance=?,"
                            "environment=?,assigned_at=?,updated_at=?,links=?,ado_state=? WHERE id=?",
                            (revision, type_, title, description, acceptance, environment,
                             assigned_at, now(), links or "", ado_state or "", old["id"]))
                        return "updated"
                    if ado_state:                  # an edited finished/blocked card is not re-run, but its ADO state is current
                        c.execute("UPDATE cards SET ado_state=? WHERE number=?", (ado_state, number))
                    return "known"
            return "new"
        # same revision seen again: a Pull Request/branch may have been linked since; keep that current
        with self._conn() as c:
            c.execute("UPDATE cards SET links=? WHERE number=? AND revision=? AND state='Queued' AND links<>?",
                      (links or "", number, revision, links or ""))
            if ado_state:                      # the card's Azure DevOps state is shown for every card
                c.execute("UPDATE cards SET ado_state=? WHERE number=? AND ado_state<>?", (ado_state, number, ado_state))
        return "known"

    def get(self, number):
        with self._conn() as c:
            return c.execute("SELECT * FROM cards WHERE number=? ORDER BY revision DESC LIMIT 1",
                             (number,)).fetchone()

    def mark_off_board(self, seen_numbers) -> int:
        """After a successful poll: a Queued, halted or skipped card Azure DevOps no longer returns (reassigned, closed, moved to another
        state) is flagged: it is never worked on and cannot be retried. It comes back by itself if it shows up again."""
        seen = set(seen_numbers)
        n = 0
        with self._conn() as c:
            for r in c.execute("SELECT id, number FROM cards WHERE state IN ('Queued','NeedsInput','Failed','Skipped') AND ado_state != 'Not on board'").fetchall():
                if r["number"] not in seen:
                    c.execute("UPDATE cards SET ado_state='Not on board', approved=0 WHERE id=?", (r["id"],))
                    n += 1
        return n

    def all(self):
        with self._conn() as c:
            return c.execute("SELECT * FROM cards ORDER BY " + ORDER_BY).fetchall()

    def next_queued(self, approved_only: bool = False, work_states=None):
        """Next card to work on. In manual mode only cards you approved are eligible. With work_states, a card whose
        Azure DevOps state is known and not in that list (e.g. Dev Doing: someone is on it) is never picked."""
        sql, args = "SELECT * FROM cards WHERE state='Queued' ", []
        if approved_only:
            sql += "AND approved=1 "
        if work_states:
            sql += "AND (ado_state='' OR ado_state IN (" + ",".join("?" * len(work_states)) + ")) "
            args += list(work_states)
        with self._conn() as c:
            return c.execute(sql + "ORDER BY " + ORDER_BY + " LIMIT 1", args).fetchone()

    def approve(self, number, on: bool = True, work_states=None) -> None:
        """Mark a Queued card as the one(s) you want worked on (used in manual mode)."""
        r = self.get(number)
        if r is None:
            raise ValueError(f"no card {number}")
        if r["state"] != "Queued":
            raise ValueError(f"card {number} is {r['state']}; only Queued cards can be approved "
                             "(use `queue retry` for a NeedsInput/Failed/Skipped card first)")
        if on and work_states and r["ado_state"] and r["ado_state"] not in work_states:
            raise ValueError(f"card {number} is in '{r['ado_state']}' in Azure DevOps; it is shown, not worked on")
        if on and r["links"]:
            raise ValueError(f"card {number} already has a {r['links']} linked in Azure DevOps; it is left alone")
        with self._conn() as c:
            c.execute("UPDATE cards SET approved=? WHERE id=?", (1 if on else 0, r["id"]))

    def running(self):
        with self._conn() as c:
            return c.execute("SELECT * FROM cards WHERE state='Running'").fetchall()

    def blocker(self):
        """Oldest unresolved blocking card (halts the queue), or None."""
        with self._conn() as c:
            return c.execute(
                "SELECT * FROM cards WHERE state IN ('NeedsInput','Failed','Skipped') "
                "AND id NOT IN (SELECT CAST(value AS INTEGER) FROM meta WHERE key LIKE 'acked:%') "
                "ORDER BY " + ORDER_BY + " LIMIT 1").fetchone()

    def set_state(self, card_id, state, *, reason=None, summary=None, branch=None,
                  base_branch=None, repo=None, session_id=None, expect=None, needs=None,
                  output=None, answer=None, phase=None, run_at=None) -> bool:
        """Atomic transition; with expect=, only applies if the card is in that state."""
        if state not in STATES:
            raise ValueError(state)
        sets, args = ["state=?", "updated_at=?"], [state, now()]
        for col, val in (("reason", reason), ("summary", summary), ("branch", branch),
                         ("base_branch", base_branch), ("repo", repo), ("session_id", session_id),
                         ("needs", needs), ("output", output), ("answer", answer),
                         ("phase", phase), ("run_at", run_at)):
            if val is not None:
                sets.append(f"{col}=?")
                args.append(val)
        sql = f"UPDATE cards SET {', '.join(sets)} WHERE id=?"
        args.append(card_id)
        if expect:
            sql += " AND state=?"
            args.append(expect)
        with self._conn() as c:
            changed = c.execute(sql, args).rowcount == 1
            if changed and state in BLOCKING:   # a fresh block must not inherit an old acknowledgement
                c.execute("DELETE FROM meta WHERE key=?", (f"acked:{card_id}",))
            return changed

    def blockers(self):
        """All unresolved blocking cards (NeedsInput/Failed/Skipped not yet acknowledged)."""
        with self._conn() as c:
            return c.execute(
                "SELECT * FROM cards WHERE state IN ('NeedsInput','Failed','Skipped') "
                "AND id NOT IN (SELECT CAST(value AS INTEGER) FROM meta WHERE key LIKE 'acked:%') "
                "ORDER BY " + ORDER_BY).fetchall()

    def resume(self) -> int:
        """Acknowledge every current blocker so the queue continues. Cards keep their state."""
        rows = self.blockers()
        for r in rows:
            self.ack_blocker(r["id"])
        return len(rows)

    def user_skip(self, number) -> str:
        """Mark a card Skipped by the user. It never runs and never halts the queue."""
        r = self.get(number)
        if r is None:
            raise ValueError(f"no card {number}")
        if r["state"] in ("Running", "Done"):
            raise ValueError(f"card {number} is {r['state']}; cannot skip")
        if r["reason"] == REMOVED:           # already removed: a stale Skip must not bring it back into view
            return r["state"]
        self.set_state(r["id"], "Skipped", reason="Skipped by user")
        self.ack_blocker(r["id"])
        return r["state"]

    def set_ado_state(self, number, ado_state: str) -> None:
        with self._conn() as c:
            c.execute("UPDATE cards SET ado_state=?, approved=0 WHERE number=?", (ado_state, number))

    def remove(self, number) -> str:
        """Take a card off the dashboard for good: parked as Skipped ('Removed by user') and hidden. Nothing in Azure DevOps
        or in the repos changes, and the card only comes back if someone edits it there (a new revision)."""
        r = self.get(number)
        if r is None:
            raise ValueError(f"no card {number}")
        if r["state"] in ("Running", "Done"):
            raise ValueError(f"card {number} is {r['state']}; cannot remove")
        self.set_state(r["id"], "Skipped", reason=REMOVED)
        self.ack_blocker(r["id"])
        return r["state"]

    def requeue(self, number, work_states=None) -> None:
        """Put a NeedsInput/Failed/Skipped card back in the queue (keeps its session id)."""
        r = self.get(number)
        if r is None:
            raise ValueError(f"no card {number}")
        if r["state"] not in BLOCKING:
            raise ValueError(f"card {number} is {r['state']}; only NeedsInput/Failed/Skipped can be retried")
        st = r["ado_state"]
        if st == "Not on board" or (work_states and st and st not in work_states):
            raise ValueError(f"card {number} is no longer open for you in Azure DevOps ({st}); it cannot be retried")
        with self._conn() as c:
            c.execute("UPDATE cards SET state='Queued', reason=NULL, summary=NULL, needs='', updated_at=? WHERE id=?",
                      (now(), r["id"]))
            c.execute("DELETE FROM meta WHERE key=?", (f"acked:{r['id']}",))

    def give_answer(self, number, text, work_states=None) -> None:
        """Your typed answer for a NeedsInput/Failed card. The card goes back in the queue (chosen, even in manual mode) and the
        worker resumes its Claude session with the text. Cards still run one at a time, so several answers simply queue up."""
        text = (text or "").strip()
        if not text:
            raise ValueError("the answer is empty")
        r = self.get(number)
        if r is None:
            raise ValueError(f"no card {number}")
        if r["state"] not in ("NeedsInput", "Failed"):
            raise ValueError(f"card {number} is {r['state']}; only a NeedsInput/Failed card can be answered")
        if not r["session_id"]:
            raise ValueError(f"card {number} has no Claude session to continue; use Retry instead")
        st = r["ado_state"]
        if st == "Not on board" or (work_states and st and st not in work_states):
            raise ValueError(f"card {number} is no longer open for you in Azure DevOps ({st}); it cannot be continued")
        with self._conn() as c:
            c.execute("UPDATE cards SET state='Queued', reason=NULL, summary=NULL, needs='', answer=?, approved=1, "
                      "updated_at=? WHERE id=?", (text[:4000], now(), r["id"]))
            c.execute("DELETE FROM meta WHERE key=?", (f"acked:{r['id']}",))

    def ack_blocker(self, card_id) -> None:
        with self._conn() as c:
            c.execute("INSERT OR REPLACE INTO meta (key,value) VALUES (?,?)",
                      (f"acked:{card_id}", str(card_id)))

    def recover_crashed(self) -> int:
        """Cards left Running after a crash become Failed (which halts the queue)."""
        n = 0
        for r in self.running():
            if self.set_state(r["id"], "Failed", expect="Running",
                              reason="Interrupted: dispatcher stopped while card was Running"):
                n += 1
        return n
