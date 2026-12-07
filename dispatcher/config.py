"""Load and validate the dispatcher config: config.yaml (optional) overlaid by the per-user settings Mimi writes
(userconfig.py), then the repos from services.py. Secrets come from environment variables only."""
from __future__ import annotations

import os
from dataclasses import dataclass, field
from pathlib import Path

from . import userconfig


class ConfigError(Exception):
    pass


@dataclass(frozen=True)
class RepoCfg:
    name: str
    kind: str   # "backend" | "ui"
    path: str


DEFAULT_ALLOWED_TOOLS = (
    "Read", "Glob", "Grep", "Edit", "Write",
    "Bash(git status*)", "Bash(git diff*)", "Bash(git log*)", "Bash(git show*)",
    "Bash(git add*)", "Bash(git commit*)", "Bash(git rev-parse*)",
    "Bash(git checkout -b *)", "Bash(git switch -c *)",
    "Bash(dotnet build*)", "Bash(dotnet test*)",
    # the session starts in the folder that holds all repos, so git is run as `git -C <repo> ...`
    "Bash(git -C * status*)", "Bash(git -C * diff*)", "Bash(git -C * log*)", "Bash(git -C * show*)",
    "Bash(git -C * add*)", "Bash(git -C * commit*)", "Bash(git -C * rev-parse*)",
    "Bash(git -C * checkout -b *)", "Bash(git -C * switch -c *)",
)
# Deny rules win over allow rules. Nothing may push, rewrite history or reach the network.
DEFAULT_DISALLOWED_TOOLS = (
    "Bash(git push*)", "Bash(git remote*)", "Bash(git config*)", "Bash(git reset*)",
    "Bash(git branch -D*)", "Bash(git branch -d*)", "Bash(git fetch*)", "Bash(git pull*)",
    "Bash(git -C * push*)", "Bash(git -C * remote*)", "Bash(git -C * config*)", "Bash(git -C * reset*)",
    "Bash(git -C * branch -D*)", "Bash(git -C * branch -d*)", "Bash(git -C * fetch*)", "Bash(git -C * pull*)",
    "Bash(git -c *)", "Bash(git --git-dir*)", "Bash(git --exec-path*)",
    "Bash(curl*)", "Bash(wget*)", "Bash(Invoke-WebRequest*)", "WebFetch", "WebSearch",
)


@dataclass(frozen=True)
class Config:
    repos: dict
    claude_command: tuple
    allowed_tools: tuple
    disallowed_tools: tuple
    org_url: str
    project: str
    pat_env_var: str
    environment_field: str
    work_item_types: tuple
    states: tuple
    default_environment_by_type: dict
    data_dir: Path
    claude_project_dir: str
    summary_file: str
    companion_watch_file: str
    on_block: str
    poll_interval_minutes: int
    card_timeout_minutes: int
    start_state: str
    hotkey: str
    companion_exe: str
    companion_dir: str
    companion_port: int
    auth: str = "pat"          # "pat" (env var) or "az" (Microsoft Entra token from `az login`)
    queue_mode: str = "auto"   # default when mode.txt is absent: auto = work every queued card, manual = only approved ones
    # Azure DevOps states the dispatcher may work on. Other fetched states (Dev Doing, Dev Testing) are only shown.
    work_states: tuple = ("New", "Dev Queue")
    # repos exactly as config.yaml lists them. `repos` above is this merged with Settings' services.json (see services.py).
    base_repos: dict = field(default_factory=dict)

    @property
    def ado_project_url(self) -> str:
        return f"{self.org_url}/{self.project}" if self.org_url and self.project else ""

    @property
    def mode_path(self) -> Path:               # runtime override written by `mode` / the companion
        return self.data_dir / "mode.txt"

    @property
    def approve_dir(self) -> Path:             # companion drops <card number> files here to approve a card
        return self.data_dir / "approve"

    def auth_header(self) -> str:
        """Authorization header value for Azure DevOps. Raises ConfigError with a plain reason."""
        if self.auth == "az":
            from .azauth import az_token
            return f"Bearer {az_token()}"
        import base64
        return "Basic " + base64.b64encode(f":{self.pat()}".encode()).decode()

    @property
    def db_path(self) -> Path:
        return self.data_dir / "queue.db"

    @property
    def lock_path(self) -> Path:
        return self.data_dir / "claude.lock"

    @property
    def switch_path(self) -> Path:
        return self.data_dir / "offline.flag"

    @property
    def companion_switch_path(self) -> Path:   # companion ON/OFF (independent of the offline switch)
        return self.data_dir / "companion_switch.json"

    @property
    def snapshot_path(self) -> Path:           # read-only queue view written for the companion
        return self.data_dir / "queue_state.json"

    @property
    def companion_config_path(self) -> Path:
        return self.data_dir / "companion_config.json"

    @property
    def log_path(self) -> Path:
        return self.data_dir / "dispatcher.log"

    def pat(self) -> str:
        v = os.environ.get(self.pat_env_var) or userconfig.user_env(self.pat_env_var)
        if not v:
            raise ConfigError(f"no Azure DevOps token found ({self.pat_env_var}): enter it in Mimi's Settings > Dispatcher")
        return v


_MISSING = object()


def _get(d: dict, *keys, default=_MISSING):
    cur = d
    for k in keys:
        if not isinstance(cur, dict) or k not in cur or cur[k] is None:
            if default is _MISSING:
                raise ConfigError(f"missing config key: {'.'.join(keys)}")
            return default
        cur = cur[k]
    return cur


def load_config(path=None, strict: bool = False) -> Config:
    """strict=True also requires the ADO/Claude values (poller/worker).
    Stage-1 commands (switch, queue) only need paths.data_dir."""
    explicit = path or os.environ.get("DISPATCHER_CONFIG")
    default_yaml = Path(__file__).resolve().parent.parent / "config.yaml"
    raw: dict = {}
    if explicit and not Path(explicit).is_file():
        raise ConfigError(f"config file not found: {explicit}")
    yaml_file = Path(explicit) if explicit else default_yaml if default_yaml.is_file() else None
    if yaml_file:                          # config.yaml is optional: Mimi's Settings can supply everything
        import yaml
        raw = yaml.safe_load(yaml_file.read_text(encoding="utf-8")) or {}
    try:
        raw = userconfig.merge(raw, userconfig.read())
    except ValueError as e:
        raise ConfigError(f"{userconfig.config_path()} is not valid ({e}); fix it in Mimi's Settings or delete it") from None
    pat_name = str(_get(raw, "azure_devops", "pat_env_var", default="ADO_PAT"))
    if len(pat_name) > 40 or not pat_name.replace("_", "").isalnum():
        # never echo the value: it is probably a token pasted into the wrong place
        raise ConfigError("azure_devops.pat_env_var must be the NAME of an environment variable (e.g. ADO_PAT), "
                          "not the token itself. Put the token in with scripts\\set-pat.ps1, not in this file")
    data_dir = Path(_get(raw, "paths", "data_dir", default=str(userconfig.default_data_dir())))
    watch = _get(raw, "paths", "companion_watch_file", default="") or str(data_dir / "events.jsonl")
    repos = {}
    for name, r in (_get(raw, "repos", default={}) or {}).items():
        repos[str(name)] = RepoCfg(str(name), str(r.get("kind", "")), str(r.get("path", "")))
    from .services import merge   # local import: services.py needs RepoCfg from this module
    effective = merge(repos, data_dir)
    cfg = Config(
        repos=effective,
        base_repos=repos,
        claude_command=tuple(_get(raw, "claude", "command", default=["claude"])),
        allowed_tools=tuple(_get(raw, "claude", "allowed_tools", default=list(DEFAULT_ALLOWED_TOOLS))),
        disallowed_tools=tuple(_get(raw, "claude", "disallowed_tools", default=list(DEFAULT_DISALLOWED_TOOLS))),
        org_url=str(_get(raw, "azure_devops", "org_url", default="")).rstrip("/"),
        project=str(_get(raw, "azure_devops", "project", default="")),
        pat_env_var=str(_get(raw, "azure_devops", "pat_env_var", default="ADO_PAT")),
        auth=str(_get(raw, "azure_devops", "auth", default="pat")).lower(),
        environment_field=str(_get(raw, "azure_devops", "environment_field", default="")),
        work_item_types=tuple(_get(raw, "azure_devops", "wiql", "work_item_types",
                                   default=["Story", "Defect", "Bug", "Issue"])),
        states=tuple(_get(raw, "azure_devops", "wiql", "states", default=["New"])),
        default_environment_by_type=dict(_get(
            raw, "azure_devops", "default_environment_by_type",
            default={"Story": "Dev", "Defect": "UAT", "Bug": "QA", "Issue": "UAT"})),
        data_dir=data_dir,
        claude_project_dir=str(_get(raw, "paths", "claude_project_dir", default="")),
        summary_file=str(_get(raw, "paths", "summary_file", default=str(userconfig.default_summary_file()))),
        companion_watch_file=str(watch),
        on_block=str(_get(raw, "queue", "on_block", default="halt")),
        poll_interval_minutes=int(_get(raw, "queue", "poll_interval_minutes", default=300)),
        card_timeout_minutes=int(_get(raw, "queue", "card_timeout_minutes", default=45)),
        start_state=str(_get(raw, "companion", "start_state", default="last")),
        hotkey=str(_get(raw, "companion", "hotkey", default="Control+I")),
        companion_exe=str(_get(raw, "companion", "exe_path", default="")),
        companion_dir=str(_get(raw, "companion", "dir", default="")),
        companion_port=int(_get(raw, "companion", "port", default=47800)),
        queue_mode=str(_get(raw, "queue", "mode", default="auto")).lower(),
        work_states=tuple(_get(raw, "azure_devops", "wiql", "work_states", default=["New", "Dev Queue"])),
    )
    if cfg.queue_mode not in ("auto", "manual"):
        raise ConfigError("queue.mode must be auto or manual")
    if cfg.on_block not in ("halt", "continue"):
        raise ConfigError("queue.on_block must be 'halt' (stop the queue at a blocked card) or "
                          "'continue' (leave the blocked card for you and work on the others)")
    if cfg.start_state not in ("last", "on", "off"):
        raise ConfigError("companion.start_state must be last|on|off")
    if cfg.poll_interval_minutes < 1 or cfg.card_timeout_minutes < 1:
        raise ConfigError("poll interval and card timeout must be >= 1 minute")
    for r in cfg.repos.values():
        if r.kind not in ("backend", "ui"):
            raise ConfigError(f"repos.{r.name}.kind must be backend or ui")
    if strict:
        if not cfg.repos:
            raise ConfigError("at least one repo is required: add them in Mimi's Settings > Services")
        for r in cfg.repos.values():
            if not (Path(r.path) / ".git").exists():
                raise ConfigError(f"repos.{r.name}.path is not a git work tree: {r.path}")
        if not Path(cfg.claude_project_dir).is_dir():
            raise ConfigError(f"the repos folder does not exist: {cfg.claude_project_dir!r} (set it in Mimi's Settings > Dispatcher)")
        sf = Path(cfg.summary_file).resolve()
        for parent in [sf.parent, *sf.parent.parents]:
            if (parent / ".git").exists():
                raise ConfigError(f"summary_file must be outside any git repo (inside {parent})")
        for name in ("org_url", "project", "environment_field", "claude_project_dir", "summary_file"):
            if not getattr(cfg, name):
                raise ConfigError(f"required setting is empty: {name} (set it in Mimi's Settings > Dispatcher)")
    cfg.data_dir.mkdir(parents=True, exist_ok=True)
    return cfg
