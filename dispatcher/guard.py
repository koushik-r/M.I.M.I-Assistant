"""Environment guard and branch naming. Pure functions; no I/O.

Card text never reaches this code as a command, path or branch: the title is only
turned into a [a-z0-9-] slug, and every branch/base name comes from the tables here.
Anything unknown raises Skip with a reason (the card is marked Skipped, never guessed).
"""
from __future__ import annotations

import re
from dataclasses import dataclass


class Skip(Exception):
    """The card cannot be worked on; str(e) is the reason recorded for it."""


# Field value (case-insensitive) -> effective environment. QA means staging (user decision).
ENV_ALIASES = {"dev": "Dev", "staging": "Staging", "qa": "Staging",
               "uat": "UAT", "production": "Production"}

TYPE_PREFIX = {"Story": "story", "Defect": "defect", "Bug": "bug", "Issue": "issue"}

# Effective environment -> base branch. Staging is repo dependent, see base_branch().
FIXED_BASE = {"Dev": "develop", "UAT": "uat", "Production": "uat"}
BACKEND_KIND, UI_KIND = "backend", "ui"
PROTECTED_BRANCHES = ("develop", "staging", "uat", "master")

SLUG_MAX = 40


@dataclass(frozen=True)
class EnvResolution:
    original: str            # what the summary records as "Raised in"
    effective: str           # Dev | Staging | UAT   (never Production)
    production_to_uat: bool  # card said Production; work is based on UAT
    from_type_default: bool


def resolve_environment(card_type: str, raw_env: str | None, defaults: dict) -> EnvResolution:
    """raw_env recognised -> translate it (the type never overrides it).
    raw_env empty or unrecognised -> per-type default; a type without a default = Skip."""
    if card_type not in TYPE_PREFIX:
        raise Skip(f"unknown card type: {card_type!r}")
    raw = (raw_env or "").strip()
    eff = ENV_ALIASES.get(raw.lower()) if raw else None
    if eff is not None:
        original, from_default = raw, False
    else:
        # empty OR unrecognised value -> the type default
        dflt = defaults.get(card_type)
        if not dflt:
            raise Skip(f"no usable environment ({raw!r}) and no default for type {card_type}")
        eff = ENV_ALIASES.get(str(dflt).strip().lower())
        if eff is None:
            raise Skip(f"invalid default environment {dflt!r} for type {card_type}")
        why = f"{raw!r} not recognised" if raw else "not set"
        original, from_default = f"{why} (default for {card_type}: {dflt})", True
    prod = eff == "Production"
    if prod:
        eff = "UAT"  # Production rule: Claude is never told Production
    return EnvResolution(original=original, effective=eff, production_to_uat=prod,
                         from_type_default=from_default)


def base_branch(effective_env: str, repo_kind: str | None = None,
                existing_branches=None) -> str:
    """Base branch for an effective environment.
    Staging: 'staging' in backend repos, 'master' in the UI repo (where master is Staging).
    repo_kind must then be known; if existing_branches is given the branch must exist."""
    if effective_env == "Production":
        raise Skip("internal error: Production must be translated to UAT before this point")
    if effective_env in FIXED_BASE:
        base = FIXED_BASE[effective_env]
    elif effective_env == "Staging":
        if repo_kind == BACKEND_KIND:
            base = "staging"
        elif repo_kind == UI_KIND:
            base = "master"
        else:
            raise Skip(f"cannot resolve Staging branch for repo kind {repo_kind!r}")
    else:
        raise Skip(f"unknown effective environment: {effective_env!r}")
    if existing_branches is not None and base not in existing_branches:
        raise Skip(f"base branch '{base}' does not exist in this repo")
    return base


def make_slug(title: str | None) -> str:
    s = re.sub(r"[^a-z0-9]+", "-", (title or "").lower(), flags=re.ASCII)
    return s.strip("-")[:SLUG_MAX].strip("-")


def branch_name(card_type: str, number, title: str | None) -> str:
    """<type>/<number>-<slug>, or <type>/<number> when the slug is empty."""
    prefix = TYPE_PREFIX.get(card_type)
    if prefix is None:
        raise Skip(f"unknown card type: {card_type!r}")
    if isinstance(number, bool) or not re.fullmatch(r"[0-9]+", str(number)) or int(str(number)) < 1:
        raise Skip(f"invalid card number: {number!r}")
    num = str(int(str(number)))
    slug = make_slug(title)
    return f"{prefix}/{num}-{slug}" if slug else f"{prefix}/{num}"


@dataclass(frozen=True)
class Plan:
    env: EnvResolution
    branch: str
    base: str | None   # None until the repo is known (Staging only)


def plan_card(card_type, number, title, raw_env, defaults) -> Plan:
    """Everything that can be decided before the repo is known."""
    env = resolve_environment(card_type, raw_env, defaults)
    branch = branch_name(card_type, number, title)
    base = FIXED_BASE.get(env.effective)
    return Plan(env=env, branch=branch, base=base)
