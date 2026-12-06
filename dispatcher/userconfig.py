"""Per-user dispatcher settings, written by Mimi's Settings window (Dispatcher tab) and read here.

`%APPDATA%\\Mimi\\dispatcher.json` has the same shape as config.yaml, so a user needs no YAML file:

    {"azure_devops": {"org_url": "...", "project": "...", "auth": "pat" | "az", "pat_env_var": "MIMI_ADO_PAT", ...},
     "paths": {"data_dir": "...", "claude_project_dir": "<folder that holds the repos>", ...},
     "queue": {"on_block": "continue", "poll_interval_minutes": 300, "card_timeout_minutes": 45}}

When a config.yaml also exists, values in this file win. The repos themselves live in services.json (services.py).
Secrets are never stored here: the PAT is kept in the user's Windows environment (see `user_env`)."""
from __future__ import annotations

import json
import os
from pathlib import Path

FILE_NAME = "dispatcher.json"
DEFAULT_PAT_VAR = "MIMI_ADO_PAT"


def user_dir() -> Path:
    """The same folder Mimi uses for its own settings (%APPDATA%\\Mimi). MIMI_USER_DIR overrides it (tests, portable use)."""
    return Path(os.environ.get("MIMI_USER_DIR") or (Path(os.environ.get("APPDATA") or Path.home()) / "Mimi"))


def config_path() -> Path:
    return user_dir() / FILE_NAME


def default_data_dir() -> Path:
    base = os.environ.get("LOCALAPPDATA") or str(Path.home() / "AppData" / "Local")
    return Path(base) / "Mimi" / "data"


def default_summary_file() -> Path:
    return default_data_dir().parent / "summary" / "summary.txt"


def read() -> dict:
    """The user's settings, or {} when there is no file. A broken file raises ValueError so it is not silently ignored."""
    p = config_path()
    if not p.is_file():
        return {}
    data = json.loads(p.read_text(encoding="utf-8-sig"))
    if not isinstance(data, dict):
        raise ValueError(f"{p} must hold a JSON object")
    return data


def merge(base: dict, over: dict) -> dict:
    """Deep merge: values in `over` win; nested dicts merge key by key."""
    out = dict(base)
    for k, v in over.items():
        out[k] = merge(out[k], v) if isinstance(v, dict) and isinstance(out.get(k), dict) else v
    return out


def user_env(name: str) -> str | None:
    """A user-level Windows environment variable read straight from the registry, so a token saved in Mimi's Settings
    works in an already-running dispatcher (a process's own environment never updates after it starts)."""
    try:
        import winreg
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, "Environment") as k:
            value, _ = winreg.QueryValueEx(k, name)
        return str(value) if value else None
    except (ImportError, OSError):
        return None
