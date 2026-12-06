"""Preflight checks: `py -m dispatcher doctor [--online]`. Read-only."""
from __future__ import annotations

import json
import os
import shutil
from pathlib import Path

from . import gitops
from .config import ConfigError

EXPECTED = {"backend": ("develop", "staging", "uat"), "ui": ("develop", "master", "uat")}


def run_doctor(cfg, online: bool = False) -> list:
    out: list = []

    def add(level, msg):
        out.append((level, msg))

    from . import services
    rows, note = services.describe(cfg)
    if note:
        add("WARN", f"services: {note}")
    for s in rows:
        if s["problem"] and s["enabled"]:
            add("WARN", f"service {s['name']} (from {s['source']}) is skipped: {s['problem']}")
        elif not s["enabled"]:
            add("OK", f"service {s['name']}: disabled in Settings")
    for r in cfg.repos.values():
        p = Path(r.path)
        if not (p / ".git").exists():
            add("FAIL", f"{r.name}: not a git work tree: {r.path}")
            continue
        try:
            remotes = gitops.git(p, "remote").split()
            if "origin" not in remotes:
                add("FAIL", f"{r.name}: no 'origin' remote (push would fail)")
            snap = gitops.snapshot(p)
            missing = [b for b in EXPECTED[r.kind] if b not in snap.local and b not in snap.remote]
            if missing:
                add("WARN", f"{r.name} ({r.kind}): expected branch(es) not found: {', '.join(missing)}")
            if not snap.clean:
                add("FAIL", f"{r.name}: uncommitted changes (every run refuses to start while dirty)")
            if not missing and snap.clean and "origin" in remotes:
                add("OK", f"{r.name}: ok")
        except gitops.GitError as e:
            add("FAIL", f"{r.name}: git error: {e}")

    exe = shutil.which(cfg.claude_command[0])
    add("OK" if exe else "FAIL", f"claude command {'found: ' + exe if exe else 'not found on PATH: ' + cfg.claude_command[0]}")
    if cfg.auth == "az":
        from .azauth import az_token
        try:
            az_token()
            add("OK", "auth: Microsoft sign-in via Azure CLI (az) works")
        except ConfigError as e:
            add("FAIL", f"auth: {e}")
    elif cfg.auth != "pat":
        add("FAIL", f"auth: unknown azure_devops.auth '{cfg.auth}' (use 'pat' or 'az')")
    else:
        add("OK" if os.environ.get(cfg.pat_env_var) else "FAIL",
            f"PAT environment variable {cfg.pat_env_var} is {'set' if os.environ.get(cfg.pat_env_var) else 'NOT set'}")
    for label, d in (("data_dir", cfg.data_dir), ("summary folder", Path(cfg.summary_file).parent)):
        try:
            d.mkdir(parents=True, exist_ok=True)
            t = d / ".doctor"
            t.write_text("x")
            t.unlink()
            add("OK", f"{label} writable: {d}")
        except OSError as e:
            add("FAIL", f"{label} not writable: {d} ({e})")
    if cfg.companion_dir:
        from . import companion as comp
        if not comp.electron_exe(cfg).is_file():
            add("WARN", f"companion: Electron missing in {cfg.companion_dir} (run `npm ci` there, then `node node_modules/electron/install.js`)")
        else:
            try:
                ev = json.loads(comp.app_config_path().read_text(encoding="utf-8")).get("eventsFile", "")
            except (OSError, ValueError):
                ev = ""
            if os.path.normcase(os.path.normpath(ev or "x")) != os.path.normcase(os.path.normpath(cfg.companion_watch_file)):
                add("WARN", "companion: its eventsFile does not point at the dispatcher's events.jsonl (run `py -m dispatcher companion setup`)")
            else:
                add("OK", "companion: installed and pointed at the dispatcher's event file")
    if online:
        from .sources import AdoError, AdoSource
        try:
            cards = AdoSource(cfg).fetch()
            add("OK", f"Azure DevOps reachable; {len(cards)} card(s) currently match the query")
        except (AdoError, ConfigError) as e:
            add("FAIL", f"Azure DevOps query failed: {e}")
    return out
