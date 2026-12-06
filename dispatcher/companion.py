"""Control of the desktop companion (Mimi, the Electron app in `companion.dir`).

The app owns its own on/off state, unread alerts, tray icon and hotkey. This module only talks to
its local endpoint (127.0.0.1:<port>: GET /status, POST /power, POST /quit) and starts it when asked.
Turning it on or off never touches the queue, the offline switch, the lock or a running card.
"""
from __future__ import annotations

import json
import os
import subprocess
import time
import urllib.error
import urllib.request
from pathlib import Path

APP_DATA_NAME = "Mimi"     # Electron productName -> %APPDATA%\<this>


class CompanionError(Exception):
    pass


def _call(cfg, method: str, path: str, body: dict | None = None, timeout: float = 3.0) -> dict:
    url = f"http://127.0.0.1:{cfg.companion_port}{path}"
    data = None if body is None else json.dumps(body).encode()
    req = urllib.request.Request(url, method=method, data=data,
                                 headers={"content-type": "application/json"} if data else {})
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            return json.loads(r.read().decode("utf-8") or "{}")
    except urllib.error.HTTPError as e:
        raise CompanionError(f"companion returned HTTP {e.code}") from None
    except (urllib.error.URLError, TimeoutError, ConnectionError, OSError):
        raise CompanionError("the companion is not running") from None


def status(cfg) -> dict | None:
    """{'on': bool, 'unread': int}, or None when the app is not running."""
    try:
        return _call(cfg, "GET", "/status")
    except CompanionError:
        return None


def is_running(cfg) -> bool:
    return status(cfg) is not None


def set_enabled(cfg, enabled: bool) -> dict:
    return _call(cfg, "POST", "/power", {"on": bool(enabled)})


MUSIC_ACTIONS = ("play", "pause", "toggle", "next", "prev")


def music(cfg, action: str) -> dict:
    """Play / pause / skip the companion's music player. Same local endpoint as set_enabled; never touches the queue."""
    if action not in MUSIC_ACTIONS:
        raise CompanionError(f"unknown music action: {action}")
    return _call(cfg, "POST", "/music", {"action": action})


def quit_app(cfg) -> None:
    _call(cfg, "POST", "/quit", {})


def electron_exe(cfg) -> Path:
    return Path(cfg.companion_dir) / "node_modules" / "electron" / "dist" / "electron.exe"


def launch(cfg) -> str:
    """Start the app (hidden: it is a tray app) if it is not already running."""
    if is_running(cfg):
        return "already running"
    if not cfg.companion_dir:
        return "not running, and no companion folder is configured: start Mimi.exe (or `npm start` in mimi/) yourself"
    exe = electron_exe(cfg)
    if not exe.is_file():
        return f"not running and Electron is missing ({exe}); run `npm ci` in {cfg.companion_dir}"
    flags = 0x00000008 | 0x00000200 if os.name == "nt" else 0      # DETACHED_PROCESS | NEW_PROCESS_GROUP
    subprocess.Popen([str(exe), "."], cwd=cfg.companion_dir, creationflags=flags,
                     stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                     close_fds=True)
    for _ in range(40):                                              # wait up to ~20 s for the endpoint
        time.sleep(0.5)
        if is_running(cfg):
            return "started"
    return "launched, but its endpoint did not answer in 20 s"


def app_config_path() -> Path:
    return Path(os.environ.get("APPDATA", str(Path.home()))) / APP_DATA_NAME / "config.json"


def setup_config(cfg, name: str | None = None, hotkey: str | None = None) -> tuple[Path, dict]:
    """Point the app at the dispatcher's event file (`eventsFile`). Keeps every other setting; creates
    the file from the app's own defaults if it does not exist yet. Restart the app to apply."""
    path = app_config_path()
    current: dict = {}
    if path.exists():
        try:
            current = json.loads(path.read_text(encoding="utf-8"))
        except ValueError:
            raise CompanionError(f"{path} is not valid JSON; fix or delete it first") from None
    else:
        ex = Path(cfg.companion_dir) / "config.example.json"
        if ex.is_file():
            current = json.loads(ex.read_text(encoding="utf-8"))
    changes = {"eventsFile": cfg.companion_watch_file, "port": cfg.companion_port}
    if name:
        changes["name"] = name
    if hotkey:
        changes["hotkey"] = hotkey
    current.update(changes)
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(".tmp")
    tmp.write_text(json.dumps(current, indent=2), encoding="utf-8")
    os.replace(tmp, path)
    return path, changes
