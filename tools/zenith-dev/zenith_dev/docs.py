"""Doc rules from registry/docs.json: limits, pointers, unit READMEs, ADRs,
backticked paths and the status file. Each check returns a list of problems
(empty means fine)."""

from __future__ import annotations

import json
import re
from pathlib import Path
from typing import Any

from .repo import Repo, ignore_rules, ignored

PATH_TOKEN = re.compile(r"`([^`\s]+)`")


def title_of(repo: Repo, path: Path) -> str:
    for line in repo.read(path).splitlines():
        if line.startswith("# "):
            return line[2:].strip()
    return path.stem


def headings(text: str) -> list[str]:
    return [
        m.group(1).strip() for m in re.finditer(r"^#{2,3}\s+(.+)$", text, re.MULTILINE)
    ]


def section_text(text: str, heading: str) -> str:
    """First non-empty line under a '## heading'."""
    lines = text.splitlines()
    for i, line in enumerate(lines):
        if re.match(rf"^#{{2,3}}\s+{re.escape(heading)}\s*$", line):
            for after in lines[i + 1 :]:
                if after.startswith("#"):
                    break
                if after.strip():
                    return after.strip()
    return ""


def section_paragraph(text: str, heading: str) -> list[str]:
    """The first paragraph under a '## heading', one stripped line each."""
    lines = text.splitlines()
    for i, line in enumerate(lines):
        if re.match(rf"^#{{2,3}}\s+{re.escape(heading)}\s*$", line):
            found: list[str] = []
            for after in lines[i + 1 :]:
                if after.startswith("#") or (found and not after.strip()):
                    break
                if after.strip():
                    found.append(after.strip())
            return found
    return []


def decisions(repo: Repo) -> tuple[list[dict[str, Any]], list[str]]:
    rules = repo.registry("docs")["adr"]
    folder = repo.root / rules["dir"]
    found: list[dict[str, Any]] = []
    problems: list[str] = []
    if not folder.is_dir():
        return found, [f"{rules['dir']} is missing"]
    for path in sorted(folder.glob("*.md")):
        m = re.match(rules["pattern"], path.name)
        if not m:
            problems.append(
                f"{repo.rel(path)}: name must look like ADR-001-short-name.md"
            )
            continue
        text = repo.read(path)
        missing = [h for h in rules["headings"] if h not in headings(text)]
        if missing:
            problems.append(f"{repo.rel(path)}: missing headings {', '.join(missing)}")
        status_line = section_text(text, "Status")
        status = status_line.split()[0].strip(".,:").lower() if status_line else ""
        if status not in rules["statuses"]:
            allowed = ", ".join(rules["statuses"])
            problems.append(
                f"{repo.rel(path)}: status '{status}' is not one of {allowed}"
            )
        found.append(
            {
                "id": f"ADR-{m.group(1)}",
                "title": title_of(repo, path),
                "status": status_line,
                "path": repo.rel(path),
            }
        )
    numbers = [int(d["id"][4:]) for d in found]
    if numbers != list(range(1, len(numbers) + 1)):
        problems.append(f"ADR numbers must run 1, 2, 3 ... without gaps: {numbers}")
    return found, problems


def check_limits(repo: Repo) -> list[str]:
    rules = repo.registry("docs")
    problems: list[str] = []
    for limit in rules["limits"]:
        path = repo.root / limit["path"]
        if not path.is_file():
            problems.append(f"{limit['path']} is missing")
            continue
        n = len(repo.read(path).splitlines())
        if n > limit["max_lines"]:
            problems.append(f"{limit['path']}: {n} lines, limit {limit['max_lines']}")
    ptr = rules["pointers"]
    for name in ptr["files"]:
        path = repo.root / name
        if not path.is_file():
            problems.append(f"{name} is missing")
            continue
        text = repo.read(path)
        if len(text.splitlines()) > ptr["max_lines"]:
            problems.append(
                f"{name}: a pointer file, keep it to {ptr['max_lines']} lines"
            )
        if ptr["must_mention"] not in text:
            problems.append(f"{name} must point to {ptr['must_mention']}")
    return problems


def check_units(repo: Repo) -> list[str]:
    rules = repo.registry("docs")["unit_readme"]
    seen: dict[str, str] = {}
    ids = {u.id for u in repo.units()}
    problems = list(repo.scan_problems)
    for unit in repo.units():
        problems += [f"{unit.path}: {p}" for p in unit.problems]
        if unit.id in seen:
            problems.append(f"{unit.path}: unit name also used by {seen[unit.id]}")
        seen[unit.id] = unit.path
        for used in unit.uses:
            if used not in ids:
                problems.append(f"{unit.path}: uses unknown unit '{used}'")
        if not unit.readme:
            problems.append(f"{unit.path}: no README.md")
            continue
        text = repo.read(repo.root / unit.readme)
        n = len(text.splitlines())
        if n > rules["max_lines"]:
            problems.append(f"{unit.readme}: {n} lines, limit {rules['max_lines']}")
        have = headings(text)
        for want in rules["headings"]:
            if not any(h == want or h.startswith(want + " ") for h in have):
                problems.append(f"{unit.readme}: missing heading '{want}'")
    return problems


def check_paths(repo: Repo) -> list[str]:
    rules = repo.registry("docs")["path_refs"]
    exts = tuple(rules["extensions"])
    marker = rules["planned_marker"]
    problems: list[str] = []
    rules_cache: dict[str, list[tuple[str, bool, bool]]] = {}
    for doc in repo.match(rules["docs"]):
        if "/" in doc and not any(_glob_level_ok(doc, p) for p in rules["docs"]):
            continue
        base = (repo.root / doc).parent
        for n, line in enumerate(repo.read(repo.root / doc).splitlines(), 1):
            if marker in line:
                continue
            for token in PATH_TOKEN.findall(line):
                if not looks_like_path(token, exts, (repo.root, base)):
                    continue
                clean = token.rstrip("/").split("#")[0].split(":")[0]
                if (repo.root / clean).exists() or (base / clean).exists():
                    continue
                if _git_ignored(repo, clean, base, rules_cache):
                    continue
                problems.append(f"{doc}:{n}: `{token}` does not exist")
    return problems


def _git_ignored(
    repo: Repo,
    clean: str,
    base: Path,
    cache: dict[str, list[tuple[str, bool, bool]]],
) -> bool:
    """A missing path the root .gitignore names is generated output (shots,
    build folders): a clean checkout never has it, so it is not a problem."""
    if "rules" not in cache:
        gitignore = repo.root / ".gitignore"
        text = repo.read(gitignore) if gitignore.is_file() else ""
        cache["rules"] = ignore_rules(text)
    rules = cache["rules"]
    root = repo.root.resolve()
    for start in (repo.root, base):
        try:
            rel = (start / clean).resolve().relative_to(root).as_posix()
        except ValueError:
            continue
        # Try it as a file and as a folder (folder-only rules need a child).
        if ignored(rel, rules) or ignored(rel + "/x", rules):
            return True
    return False


def _glob_level_ok(doc: str, pattern: str) -> bool:
    """fnmatch's * crosses '/', so check the folder depth matches too."""
    return doc.count("/") == pattern.count("/") and Path(doc).match(pattern)


def looks_like_path(
    token: str, exts: tuple[str, ...], bases: tuple[Path, ...] = ()
) -> bool:
    """A token ending in a known extension, or one with a '/' whose first
    part exists in one of the bases (so `application/json` and `I/O` are
    words, while `docs/gone/` is a path)."""
    if token.startswith(("~", "/", "http", "-", "$", "@")) or "*" in token:
        return False
    if any(c in token for c in "{}()<>|=,;'\"[]"):
        return False
    if token.split("#")[0].split(":")[0].endswith(exts):
        return True
    if "/" not in token:
        return False
    first = token.split("/")[0]
    return first in (".", "..") or any((base / first).exists() for base in bases)


def check_status(repo: Repo) -> list[str]:
    rules = repo.registry("docs")["status"]
    rel = rules["path"]
    path = repo.root / rel
    if not path.is_file():
        return [f"{rel} is missing"]
    try:
        data = json.loads(repo.read(path))
    except json.JSONDecodeError as exc:
        return [f"{rel} does not parse: {exc}"]
    if not isinstance(data, dict):
        return [f"{rel} must hold a JSON object"]
    problems: list[str] = []
    for key in ("project", "updated", "current_phase", "phases"):
        if key not in data:
            problems.append(f"{rel}: missing '{key}'")
    waiting = data.get("waiting_on", [])
    if not isinstance(waiting, list) or not all(isinstance(w, str) for w in waiting):
        problems.append(f"{rel}: 'waiting_on' must be a list of strings")
    phases = data.get("phases", [])
    if not isinstance(phases, list):
        return problems + [f"{rel}: 'phases' must be a list"]
    ids = []
    for p_no, phase in enumerate(phases, 1):
        if not isinstance(phase, dict):
            problems.append(f"{rel}: phase {p_no} must be an object")
            continue
        ids.append(str(phase.get("id")))
        items = phase.get("items", [])
        if not isinstance(items, list):
            problems.append(f"{rel}: phase {phase.get('id')}: 'items' must be a list")
            continue
        for i_no, item in enumerate(items, 1):
            if not isinstance(item, dict):
                problems.append(
                    f"{rel}: phase {phase.get('id')}: item {i_no} must be an object"
                )
                continue
            where = f"{rel}: phase {phase.get('id')} '{item.get('what')}'"
            state = item.get("state")
            if state not in rules["states"]:
                problems.append(f"{where}: state '{state}' is not one of the states")
            evidence = item.get("evidence", "")
            if not isinstance(evidence, str):
                problems.append(f"{where}: evidence must be a string")
                continue
            if state in rules["evidence_required_for"] and not evidence:
                problems.append(f"{where}: verified needs evidence")
            for ref in as_paths(evidence):
                if not (repo.root / ref).exists():
                    problems.append(f"{where}: evidence path {ref} does not exist")
    current = data.get("current_phase")
    if "current_phase" in data and str(current) not in ids:
        problems.append(f"{rel} has no phase with id '{current}'")
    return problems


def as_paths(text: str) -> list[str]:
    return [t for t in PATH_TOKEN.findall(text) if "/" in t and " " not in t]
