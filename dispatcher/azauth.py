"""Microsoft Entra access token for Azure DevOps via the Azure CLI (`az login` once; no PAT).

The token is short-lived, held in memory only and never written to disk or logs. The resource id below is
Azure DevOps' own well-known application id."""
from __future__ import annotations

import json
import shutil
import subprocess
import time

from .config import ConfigError

ADO_RESOURCE = "499b84ac-1321-427f-aa17-267ca6975798"
_cache: dict = {"token": None, "exp": 0.0}


def az_token(runner=subprocess.run, now=time.time) -> str:
    if _cache["token"] and now() < _cache["exp"] - 300:
        return _cache["token"]
    exe = shutil.which("az")
    if not exe:
        raise ConfigError("auth is 'az' but the Azure CLI (az) is not installed or not on PATH")
    try:
        r = runner([exe, "account", "get-access-token", "--resource", ADO_RESOURCE, "--output", "json"],
                   capture_output=True, text=True, timeout=60)
    except (OSError, subprocess.TimeoutExpired) as e:
        raise ConfigError(f"could not run az: {e}") from None
    if r.returncode != 0:
        lines = (r.stderr or "").strip().splitlines()
        raise ConfigError("az could not get a token; run `az login`" + (f" ({lines[-1][:160]})" if lines else ""))
    try:
        d = json.loads(r.stdout)
        token = d["accessToken"]
    except (ValueError, KeyError):
        raise ConfigError("az returned an unreadable token response") from None
    exp = d.get("expires_on")
    _cache["token"] = token
    _cache["exp"] = float(exp) if exp else now() + 1800
    return token
