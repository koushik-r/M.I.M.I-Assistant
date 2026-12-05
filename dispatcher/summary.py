"""Summary file writer. ONE .txt, appended to, written only by the dispatcher.

Crash safety: each write rebuilds the file in a temp file next to it and swaps it in with
os.replace (atomic), under a lock file, so a crash leaves either the old or the new file,
never a half-written block. Monthly archive: when the file was last written in an earlier
month it is renamed to <name>-YYYY-MM<ext> and a new file is started.
"""
from __future__ import annotations

import os
import time
from datetime import datetime
from pathlib import Path

STATUS_TEXT = {"Done": "Done", "NeedsInput": "Needs your input", "Failed": "Failed",
               "Skipped": "Skipped"}


class SummaryWriter:
    def __init__(self, path, now=datetime.now):
        self.path = Path(path)
        self.now = now
        self._n = 0
        self.last_label = ""
        self.path.parent.mkdir(parents=True, exist_ok=True)

    # --- locking + atomic append ----------------------------------------------------
    def _locked(self):
        lock = self.path.with_suffix(self.path.suffix + ".lock")
        deadline = time.time() + 30
        while True:
            try:
                fd = os.open(lock, os.O_CREAT | os.O_EXCL | os.O_WRONLY)
                os.close(fd)
                return lock
            except FileExistsError:
                if time.time() - lock.stat().st_mtime > 60:  # stale lock from a crash
                    lock.unlink(missing_ok=True)
                elif time.time() > deadline:
                    raise TimeoutError("summary file lock busy")
                time.sleep(0.05)

    def _archive_if_new_month(self) -> None:
        if not self.path.exists():
            return
        last = datetime.fromtimestamp(self.path.stat().st_mtime)
        cur = self.now()
        if (last.year, last.month) != (cur.year, cur.month):
            arch = self.path.with_name(f"{self.path.stem}-{last:%Y-%m}{self.path.suffix}")
            i = 1
            while arch.exists():
                i += 1
                arch = self.path.with_name(f"{self.path.stem}-{last:%Y-%m}-{i}{self.path.suffix}")
            os.replace(self.path, arch)

    def append(self, text: str) -> None:
        lock = self._locked()
        try:
            self._archive_if_new_month()
            old = self.path.read_text(encoding="utf-8") if self.path.exists() else ""
            tmp = self.path.with_suffix(self.path.suffix + ".tmp")
            with open(tmp, "wb") as f:
                f.write((old + text).encode("utf-8"))
                f.flush()
                os.fsync(f.fileno())
            self._replace_with_retry(tmp, self.path)
        finally:
            lock.unlink(missing_ok=True)

    @staticmethod
    def _replace_with_retry(src, dst, attempts: int = 20) -> None:
        """Windows can briefly lock a freshly written file (antivirus, indexer); retry instead of losing the block."""
        for i in range(attempts):
            try:
                os.replace(src, dst)
                return
            except PermissionError:
                if i == attempts - 1:
                    raise
                time.sleep(0.1)

    # --- records ---------------------------------------------------------------------
    def _ts(self) -> str:
        return self.now().strftime("%Y-%m-%d %H:%M:%S")

    def run_started(self) -> None:
        self._n = 0
        self.append(f"=== Run started: {self._ts()} ===\n")

    def run_ended(self) -> None:
        self.append(f"=== Run ended: {self._ts()} ===\n\n")

    def card(self, *, type_, number, raised_in, branch, status, summary, worked_on_uat=False) -> None:
        self._n += 1
        self.last_label = f"Card{self._n}"
        raised = f"{raised_in} (worked on UAT branch)" if worked_on_uat else raised_in
        self.append(self._block(f"Card{self._n}", type_, number, raised, branch,
                                STATUS_TEXT.get(status, status), summary))

    def not_started(self, *, type_, number, raised_in, halted_at) -> None:
        self._n += 1
        self.append(self._block(f"Card{self._n}", type_, number, raised_in, "-",
                                f"Not started (queue halted at {halted_at})", "-"))

    @staticmethod
    def _block(label, type_, number, raised, branch, status, summary) -> str:
        summary = " ".join(str(summary or "-").split())
        return (f"{label}:\n  Type: {type_}\n  Number: {number}\n  Raised in: {raised}\n"
                f"  Branch: {branch or '-'}\n  Status: {status}\n  Summary: {summary}\n\n")
