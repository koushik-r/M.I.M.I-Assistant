"""One-click start/stop: the dispatcher loop (background, no window) plus the Mimi companion."""
from __future__ import annotations

import os
import subprocess
import sys
import time
from pathlib import Path

from . import companion
from .lock import RunLock, _pid_alive


def loop_lock(cfg) -> RunLock:
    return RunLock(Path(cfg.data_dir) / "loop.pid")


def loop_pid(cfg) -> int | None:
    lk = loop_lock(cfg)
    pid = lk.holder()
    return pid if pid and not lk.is_stale() else None


def start(cfg, config_path: str | None) -> list[str]:
    out = []
    pid = loop_pid(cfg)
    if pid:
        out.append(f"dispatcher: already running (pid {pid})")
    else:
        exe = Path(sys.executable).with_name("pythonw.exe") if os.name == "nt" else Path(sys.executable)
        cmd = [str(exe if exe.is_file() else sys.executable), "-m", "dispatcher"]
        if config_path:
            cmd += ["--config", str(config_path)]
        cmd += ["run", "--loop"]
        flags = 0x00000008 | 0x00000200 if os.name == "nt" else 0
        subprocess.Popen(cmd, cwd=Path(__file__).resolve().parent.parent, creationflags=flags,
                         stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                         close_fds=True)
        for _ in range(20):
            time.sleep(0.5)
            pid = loop_pid(cfg)
            if pid:
                break
        out.append(f"dispatcher: started (pid {pid})" if pid else
                   "dispatcher: did not start; run `py -m dispatcher doctor` and check data\\dispatcher.log")
    out.append("companion: " + companion.launch(cfg) if not companion.is_running(cfg)
               else "companion: already running")
    return out


def stop(cfg) -> list[str]:
    """Stops the dispatcher loop, but never while Claude is working on a card."""
    out = []
    pid = loop_pid(cfg)
    if not pid:
        out.append("dispatcher: not running")
    elif RunLock(cfg.lock_path).holder() and not RunLock(cfg.lock_path).is_stale():
        out.append("dispatcher: a card is running right now; not stopping. Try again when it finishes.")
    else:
        subprocess.run(["taskkill", "/PID", str(pid), "/F"], capture_output=True) if os.name == "nt" \
            else os.kill(pid, 15)
        loop_lock(cfg).path.unlink(missing_ok=True)
        out.append(f"dispatcher: stopped (pid {pid})")
    if companion.is_running(cfg):
        companion.quit_app(cfg)
        out.append("companion: quit")
    return out
