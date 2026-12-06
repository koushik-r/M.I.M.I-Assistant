"""Services (the repos the dispatcher works in) configured from Mimi's Settings window.

Settings writes `<data_dir>/services.json`. The dispatcher merges it over the `repos:` section of config.yaml
and re-reads it every tick, so adding, disabling or re-pointing a service needs no restart:

    {"version": 1, "services": {"Allstar.Billing": {"kind": "backend", "path": "C:/src/Allstar.Billing", "enabled": true}}}

A name that is also in config.yaml overrides it (any field left out keeps the config.yaml value);
a new name adds a service. `enabled: false` makes the dispatcher skip it. Entries the dispatcher cannot use are
skipped and reported (see `describe`), never fatal: a typo in Settings must not stop the queue.
"""
from __future__ import annotations

import json
import logging
import re
from dataclasses import replace
from pathlib import Path

from .config import RepoCfg

log = logging.getLogger("dispatcher.services")

KINDS = ("backend", "ui")
NAME_RE = re.compile(r"^[A-Za-z0-9][\w.\-]{0,79}$")
FILE_NAME = "services.json"


def services_path(data_dir) -> Path:
    return Path(data_dir) / FILE_NAME


def read_overrides(data_dir) -> tuple[dict, list]:
    """(overrides by name, problems). A missing file is normal; a broken one is reported and ignored."""
    p = services_path(data_dir)
    if not p.is_file():
        return {}, []
    try:
        raw = json.loads(p.read_text(encoding="utf-8"))
        items = raw.get("services") if isinstance(raw, dict) else None
        if not isinstance(items, dict):
            raise ValueError('expected {"services": {...}}')
    except (OSError, ValueError) as e:
        log.warning("ignoring %s: %s", p, e)
        return {}, [f"{FILE_NAME} is unreadable ({e}); using config.yaml only"]
    return {str(k): v for k, v in items.items() if isinstance(v, dict)}, []


def _is_git(path: str) -> bool:
    return bool(path) and (Path(path) / ".git").exists()


def resolve(base_repos: dict, data_dir) -> tuple[dict, list]:
    """Every known service as dicts: name, kind, path, enabled, source, yaml, problem ('' when usable)."""
    overrides, problems = read_overrides(data_dir)
    out: dict = {}
    for name, r in base_repos.items():
        o = overrides.get(name, {})
        out[name] = {"name": name, "kind": str(o.get("kind", r.kind)), "path": str(o.get("path", r.path)),
                     "enabled": o.get("enabled", True) is not False,
                     "source": "config.yaml+settings" if o else "config.yaml",
                     "yaml": {"kind": r.kind, "path": r.path}}
    for name, o in overrides.items():
        if name not in out:
            out[name] = {"name": name, "kind": str(o.get("kind", "")), "path": str(o.get("path", "")),
                         "enabled": o.get("enabled", True) is not False, "source": "settings", "yaml": None}
    for s in out.values():
        if not NAME_RE.match(s["name"]):
            s["problem"] = "name may only use letters, digits, . _ -"
        elif s["kind"] not in KINDS:
            s["problem"] = "kind must be backend or ui"
        elif not s["path"]:
            s["problem"] = "no path set"
        elif s["source"] != "config.yaml" and not _is_git(s["path"]):
            s["problem"] = "path is not a git work tree"
        else:
            s["problem"] = ""
    return out, problems


def merge(base_repos: dict, data_dir) -> dict:
    """The repos the dispatcher should use: enabled, valid services. Skipped ones are logged."""
    resolved, _ = resolve(base_repos, data_dir)
    repos = {}
    for name, s in resolved.items():
        if not s["enabled"]:
            continue
        if s["problem"]:
            if s["source"] != "config.yaml":     # config.yaml entries keep their strict checks in config.load_config
                log.warning("service %s skipped: %s", name, s["problem"])
                continue
        repos[name] = RepoCfg(name, s["kind"], s["path"])
    return repos


def _base(cfg) -> dict:
    """The repos config.yaml itself lists (possibly none). Objects without that field fall back to their own repos."""
    base = getattr(cfg, "base_repos", None)
    return cfg.repos if base is None else base


def refresh(cfg):
    """cfg with `repos` recomputed from config.yaml + services.json (cheap; call once per loop tick)."""
    repos = merge(_base(cfg), cfg.data_dir)
    return cfg if repos == cfg.repos else replace(cfg, repos=repos)


def describe(cfg) -> tuple[list, str]:
    """For the snapshot Settings reads: every service (including disabled and broken ones) and a file-level note."""
    resolved, problems = resolve(_base(cfg), cfg.data_dir)
    return sorted(resolved.values(), key=lambda s: s["name"].lower()), (problems[0] if problems else "")
