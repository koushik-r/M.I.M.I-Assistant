"""Card sources for the poller: a mock (JSON file) and the real Azure DevOps WIQL source.

Everything fetched from Azure DevOps is untrusted data. It is reduced to plain text
here and is only ever stored; nothing in it is interpreted as a command or path.
"""
from __future__ import annotations

import base64
import json
import re
import urllib.error
import urllib.request
from dataclasses import dataclass
from html.parser import HTMLParser
from pathlib import Path
from typing import Protocol

MAX_TEXT = 20_000
BLOCK_TAGS = {"p", "div", "br", "li", "ul", "ol", "tr", "h1", "h2", "h3", "h4", "table"}


@dataclass(frozen=True)
class Card:
    number: int
    revision: int
    type: str
    title: str
    description: str
    acceptance: str
    environment: str | None   # raw field value, or None when not set
    assigned_at: str          # ISO timestamp used for queue ordering
    links: str = ""           # e.g. "Pull Request, Branch" when Azure DevOps shows them linked to the card
    ado_state: str = ""       # the card's State in Azure DevOps (New, Dev Queue, Dev Doing, ...)


class _Text(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.parts: list[str] = []

    def handle_starttag(self, tag, attrs):
        if tag in BLOCK_TAGS:
            self.parts.append("\n")
        if tag == "li":
            self.parts.append("- ")

    def handle_endtag(self, tag):
        if tag in BLOCK_TAGS:
            self.parts.append("\n")

    def handle_data(self, data):
        self.parts.append(data)


def html_to_text(html: str | None) -> str:
    if not html:
        return ""
    p = _Text()
    p.feed(html)
    text = "".join(p.parts).replace("\xa0", " ")
    text = re.sub(r"[ \t]+", " ", text)
    text = re.sub(r"\n\s*\n+", "\n\n", text).strip()
    return text[:MAX_TEXT]


class CardSource(Protocol):
    def fetch(self) -> list[Card]: ...


class MockSource:
    """Reads cards from a JSON list. Same shape as Card; env/assigned_at optional."""

    def __init__(self, path):
        self.path = Path(path)

    def fetch(self) -> list[Card]:
        out = []
        for d in json.loads(self.path.read_text(encoding="utf-8")):
            out.append(Card(
                number=int(d["number"]), revision=int(d.get("revision", 1)), type=d["type"],
                title=d.get("title", ""), description=html_to_text(d.get("description", "")),
                acceptance=html_to_text(d.get("acceptance", "")),
                environment=(d.get("environment") or None),
                assigned_at=d.get("assigned_at", "1970-01-01T00:00:00Z"),
                links=str(d.get("links", "") or ""), ado_state=str(d.get("ado_state", "") or "")))
        return out


class AdoError(Exception):
    pass


def _wiql_quote(v: str) -> str:
    return "'" + str(v).replace("'", "''") + "'"


class AdoSource:
    """Real source. Auth is a PAT read from the environment; the only host contacted
    is the configured Azure DevOps org."""
    API = "7.1"
    CONTENT_FIELDS = ("System.Id", "System.Rev", "System.WorkItemType", "System.Title",
                      "System.Description", "Microsoft.VSTS.Common.AcceptanceCriteria",
                      "Microsoft.VSTS.TCM.ReproSteps", "System.ChangedDate")

    def __init__(self, cfg, http=None):
        self.cfg = cfg
        self._http = http or self._urllib_http

    # --- transport (replaceable in tests) -------------------------------------
    def _urllib_http(self, method, url, body=None):
        req = urllib.request.Request(
            url, method=method, data=None if body is None else json.dumps(body).encode(),
            headers={"Authorization": self.cfg.auth_header(), "Content-Type": "application/json",
                     "Accept": "application/json"})
        try:
            with urllib.request.urlopen(req, timeout=60) as r:
                return json.loads(r.read().decode("utf-8"))
        except urllib.error.HTTPError as e:
            raise AdoError(f"Azure DevOps returned HTTP {e.code} for {method} {url}") from None
        except (urllib.error.URLError, TimeoutError) as e:
            raise AdoError(f"Azure DevOps unreachable: {e}") from None

    def current_state(self, number: int) -> str:
        """The card's State in Azure DevOps right now ('Deleted' if it no longer exists). Raises AdoError if unreachable."""
        url = f"{self.cfg.org_url}/_apis/wit/workitems/{int(number)}?fields=System.State&api-version={self.API}"
        try:
            return str(self._http("GET", url)["fields"]["System.State"])
        except AdoError as e:
            if "HTTP 404" in str(e):
                return "Deleted"
            raise

    # --- query ---------------------------------------------------------------------
    def build_wiql(self) -> str:
        types = ", ".join(_wiql_quote(t) for t in self.cfg.work_item_types)
        states = ", ".join(_wiql_quote(s) for s in self.cfg.states)
        return ("SELECT [System.Id] FROM WorkItems WHERE [System.TeamProject] = @project "
                "AND [System.AssignedTo] = @Me "
                f"AND [System.WorkItemType] IN ({types}) AND [System.State] IN ({states}) "
                "ORDER BY [System.ChangedDate] ASC")

    def fetch(self) -> list[Card]:
        base = f"{self.cfg.org_url}/{urllib.request.quote(self.cfg.project)}"
        res = self._http("POST", f"{base}/_apis/wit/wiql?api-version={self.API}",
                         {"query": self.build_wiql()})
        ids = [w["id"] for w in res.get("workItems", [])]
        cards: list[Card] = []
        env_field = self.cfg.environment_field
        for i in range(0, len(ids), 200):
            # $expand=Relations cannot be combined with a field list; all fields come back, we pick ours.
            batch = self._http("POST",
                               f"{self.cfg.org_url}/_apis/wit/workitemsbatch?api-version={self.API}",
                               {"ids": ids[i:i + 200], "$expand": "Relations"})
            for item in batch.get("value", []):
                f = dict(item["fields"])
                f.setdefault("System.Id", item.get("id"))       # with $expand these live at the top level
                f.setdefault("System.Rev", item.get("rev"))
                cards.append(self._to_card(f, env_field, item.get("relations")))
        cards.sort(key=lambda c: (c.assigned_at, c.number))
        return cards

    @staticmethod
    def _linked(relations) -> str:
        """Names of linked Pull Requests / Branches (Azure DevOps artifact links); '' when none."""
        found = []
        for r in relations or []:
            name = str((r.get("attributes") or {}).get("name", ""))
            url = str(r.get("url", ""))
            if name in ("Pull Request", "Branch") or "/Git/PullRequestId/" in url or "/Git/Ref/" in url:
                label = "Pull Request" if ("PullRequestId" in url or name == "Pull Request") else "Branch"
                if label not in found:
                    found.append(label)
        return ", ".join(found)

    @staticmethod
    def _to_card(f: dict, env_field: str, relations=None) -> Card:
        desc = html_to_text(f.get("System.Description"))
        repro = html_to_text(f.get("Microsoft.VSTS.TCM.ReproSteps"))
        if repro:
            desc = (desc + "\n\nRepro steps:\n" + repro).strip()[:MAX_TEXT]
        env = f.get(env_field) if env_field else None
        if isinstance(env, dict):
            env = env.get("displayName")
        env = str(env).strip() if env not in (None, "") else None
        return Card(
            number=int(f["System.Id"]), revision=int(f["System.Rev"]),
            type=("Story" if str(f["System.WorkItemType"]).strip().lower() == "user story"
                  else str(f["System.WorkItemType"])),      # Azure DevOps calls them "User Story"; we call them Story
            title=str(f.get("System.Title", "")),
            description=desc,
            acceptance=html_to_text(f.get("Microsoft.VSTS.Common.AcceptanceCriteria")),
            environment=env,
            # Azure DevOps has no "assigned at" field; ChangedDate is the closest proxy.
            assigned_at=str(f.get("System.ChangedDate", "1970-01-01T00:00:00Z")),
            links=AdoSource._linked(relations),
            ado_state=str(f.get("System.State") or ""))
