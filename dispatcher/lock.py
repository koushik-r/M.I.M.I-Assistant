"""Single-run lock. Exclusive file creation is atomic; the owner PID is stored so a
stale lock (dead process) is detected after a crash."""
import ctypes
import os
from pathlib import Path


def _pid_alive(pid: int) -> bool:
    if os.name == "nt":
        h = ctypes.windll.kernel32.OpenProcess(0x1000, False, pid)  # QUERY_LIMITED_INFORMATION
        if not h:
            return False
        code = ctypes.c_ulong()
        ctypes.windll.kernel32.GetExitCodeProcess(h, ctypes.byref(code))
        ctypes.windll.kernel32.CloseHandle(h)
        return code.value == 259  # STILL_ACTIVE
    try:
        os.kill(pid, 0)
        return True
    except OSError:
        return False


class RunLock:
    def __init__(self, path):
        self.path = Path(path)
        self._held = False

    def holder(self):
        try:
            return int(self.path.read_text().strip())
        except (OSError, ValueError):
            return None

    def is_stale(self) -> bool:
        if not self.path.exists():
            return False
        pid = self.holder()
        return pid is None or not _pid_alive(pid)

    def acquire(self) -> bool:
        if self.is_stale():
            self.path.unlink(missing_ok=True)
        try:
            fd = os.open(self.path, os.O_CREAT | os.O_EXCL | os.O_WRONLY)
        except FileExistsError:
            return False
        with os.fdopen(fd, "w") as f:
            f.write(str(os.getpid()))
        self._held = True
        return True

    def release(self) -> None:
        if self._held:
            self.path.unlink(missing_ok=True)
            self._held = False

    def __enter__(self):
        if not self.acquire():
            raise RuntimeError("another run holds the lock")
        return self

    def __exit__(self, *a):
        self.release()
