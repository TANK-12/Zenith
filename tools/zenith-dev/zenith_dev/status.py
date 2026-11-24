"""zenith-dev status: where the project stands, read from docs/STATUS.json.

The path comes from registry/docs.json ("status"), so agents can run
`bin/zenith-dev status` to find both the file and what it says: the current
phase, every item's state, and how many are verified, reasoned and planned.
"""

from __future__ import annotations

import json
from typing import Any

from .repo import Repo

COUNTED = ("verified", "reasoned", "planned")


def read(repo: Repo) -> dict[str, Any]:
    """The current phase as plain data; 'problem' is set when it cannot be read."""
    rel = repo.registry("docs")["status"]["path"]
    out: dict[str, Any] = {"path": rel}
    try:
        data = json.loads((repo.root / rel).read_text(encoding="utf-8"))
    except FileNotFoundError:
        return {**out, "problem": f"{rel} does not exist yet"}
    except (OSError, UnicodeDecodeError, json.JSONDecodeError) as exc:
        return {**out, "problem": f"{rel} does not parse: {exc}"}
    if not isinstance(data, dict):
        return {**out, "problem": f"{rel} is not a JSON object"}
    current = str(data.get("current_phase", ""))
    out.update(updated=str(data.get("updated", "")), phase=current)
    waiting = data.get("waiting_on") or []
    waiting = [waiting] if isinstance(waiting, str) else waiting
    out["waiting_on"] = [str(w) for w in waiting] if isinstance(waiting, list) else []
    phases = data.get("phases")
    if not isinstance(phases, list):
        return {**out, "problem": f"{rel}: 'phases' must be a list"}
    phase = next(
        (p for p in phases if isinstance(p, dict) and str(p.get("id")) == current),
        None,
    )
    if phase is None:
        return {**out, "problem": f"{rel} has no phase with id '{current}'"}
    raw_items = phase.get("items", [])
    if not isinstance(raw_items, list):
        return {**out, "problem": f"{rel}: phase {current}: 'items' must be a list"}
    items = [
        {
            "what": str(i.get("what", "")),
            "state": str(i.get("state", "?")),
            "evidence": str(i.get("evidence", "")),
        }
        for i in raw_items
        if isinstance(i, dict)
    ]
    counts = {state: 0 for state in COUNTED}
    for item in items:
        counts[item["state"]] = counts.get(item["state"], 0) + 1
    out.update(
        name=str(phase.get("name", "")),
        state=str(phase.get("state", "")),
        items=items,
        counts=counts,
    )
    return out


def counts_text(counts: dict[str, int]) -> str:
    main = [f"{counts.get(s, 0)} {s}" for s in COUNTED]
    rest = [f"{n} {s}" for s, n in sorted(counts.items()) if s not in COUNTED]
    return ", ".join(main) + (f"; also {', '.join(rest)}" if rest else "")


def text(status: dict[str, Any]) -> str:
    lines = [f"Status lives in {status['path']}"]
    if "phase" in status:
        updated = f" (updated {status['updated']})" if status.get("updated") else ""
        head = f"Phase {status['phase']}"
        if status.get("name"):
            head += f": {status['name']}"
        if status.get("state"):
            head += f", {status['state']}"
        lines.append(head + updated)
    if status.get("problem"):
        lines.append(f"problem: {status['problem']}")
        return "\n".join(lines)
    width = max((len(i["state"]) for i in status["items"]), default=0)
    lines += [f"  {i['state']:<{width}}  {i['what']}" for i in status["items"]]
    lines += [f"waiting on: {w}" for w in status.get("waiting_on", [])]
    lines.append(counts_text(status["counts"]))
    return "\n".join(lines)
