"""The unit dependency graph and its boundary rules (registry/boundaries.json).

Edges come from each unit's declared `uses` plus the imports found in its
source files (relative paths for JS and CSS, crate paths for Rust). Comments
and strings are blanked out first (import_scan 'strip'), so text that only
looks like an import is not one. A violation is an import into another unit
that is not declared, a use the kind rules do not allow, or a cycle.
"""

from __future__ import annotations

import posixpath
import re
from typing import Any

from .repo import Repo, Unit

# A string right after one of these is an import's target, so it is kept.
IMPORT_LEAD = re.compile(r"(?:\bfrom|\bimport|\bimport\s*\(|@import|\burl\s*\()\s*$")
# Before a '/' that starts a JavaScript regex literal (not a division).
REGEX_LEAD = re.compile(r"(?:^|[(,=:\[!&|?{};+\-*%<>~^]|\breturn|\btypeof)\s*$")
TAIL = 40


def blank(text: str) -> str:
    """Spaces for everything but newlines, so line numbers stay put."""
    return re.sub(r"[^\n]", " ", text)


def strip_code(text: str, style: str) -> str:
    """The text with comments blanked and string contents blanked, keeping
    the strings that follow an import keyword. style is 'js', 'css' or
    'rust' (import_scan 'strip'); any other value leaves the text as it is."""
    if style not in ("js", "css", "rust"):
        return text
    out: list[str] = []
    i, n = 0, len(text)

    def lead() -> str:
        return "".join(out[-TAIL:])[-TAIL:]

    while i < n:
        c = text[i]
        two = text[i : i + 2]
        if two == "//" and style != "css":
            end = text.find("\n", i)
            end = n if end < 0 else end
        elif two == "/*":
            end = block_end(text, i, nested=style == "rust")
        elif style == "rust" and (m := re.match(r'r(#*)"', text[i:])):
            if i and (text[i - 1].isalnum() or text[i - 1] == "_"):
                out.append(c)
                i += 1
                continue
            close = '"' + m.group(1)
            found = text.find(close, i + len(m.group(0)))
            end = n if found < 0 else found + len(close)
        elif style == "rust" and c == "'":
            m = re.match(r"'(?:\\.[^']*|[^\\'\n])'", text[i:])
            end = i + len(m.group(0)) if m else i + 1
            if not m:
                out.append(c)
                i = end
                continue
        elif c == '"' or (c in "'`" and style != "rust"):
            end = string_end(text, i, multiline=c == "`" or style == "rust")
            if IMPORT_LEAD.search(lead()):
                out.append(text[i:end])
                i = end
                continue
            out.append(c + blank(text[i + 1 : end - 1]) + text[end - 1 : end])
            i = end
            continue
        elif c == "/" and style == "js" and REGEX_LEAD.search(lead()):
            end = regex_end(text, i)
        else:
            out.append(c)
            i += 1
            continue
        out.append(blank(text[i:end]))
        i = end
    return "".join(out)


def block_end(text: str, start: int, nested: bool) -> int:
    depth, i = 0, start
    while i < len(text):
        if text.startswith("/*", i):
            depth = depth + 1 if nested or depth == 0 else depth
            i += 2
        elif text.startswith("*/", i):
            depth -= 1
            i += 2
            if depth == 0:
                return i
        else:
            i += 1
    return len(text)


def string_end(text: str, start: int, multiline: bool) -> int:
    """The index just past the string that opens at start (or the end of
    its line, when the string may not span lines and is left open)."""
    quote, i = text[start], start + 1
    while i < len(text):
        if text[i] == "\\":
            i += 2
            continue
        if text[i] == quote:
            return i + 1
        if text[i] == "\n" and not multiline:
            return i
        i += 1
    return len(text)


def regex_end(text: str, start: int) -> int:
    """The index just past a JavaScript regex literal (and its flags)."""
    i, in_class = start + 1, False
    while i < len(text) and text[i] != "\n":
        if text[i] == "\\":
            i += 2
            continue
        if text[i] == "[":
            in_class = True
        elif text[i] == "]":
            in_class = False
        elif text[i] == "/" and not in_class:
            i += 1
            while i < len(text) and text[i].isalpha():
                i += 1
            return i
        i += 1
    return i


def imports(repo: Repo) -> list[tuple[str, str, str]]:
    """(source file, target unit, import text) for every cross-unit import,
    each said once per file."""
    scan = repo.registry("boundaries")["import_scan"]
    found: dict[tuple[str, str, str], None] = {}
    for spec in scan.values():
        pattern = re.compile(spec["pattern"], re.MULTILINE)
        resolve = spec.get("resolve", "path")
        for rel in repo.match(spec["match"]):
            here = repo.unit_of(rel)
            if here is None:
                continue
            text = strip_code(repo.read(repo.root / rel), spec.get("strip", ""))
            for m in pattern.finditer(text):
                target = next((g for g in m.groups() if g), "")
                there = resolve_import(repo, rel, target, resolve)
                if there is not None and there.id != here.id:
                    found[(rel, there.id, target)] = None
    return list(found)


def resolve_import(repo: Repo, rel: str, target: str, how: str) -> Unit | None:
    """The unit an import points at: by relative path or by module name."""
    if how == "module":
        return repo.unit_by_module(target)
    if not target.startswith("."):
        return None
    joined = posixpath.normpath(posixpath.join(posixpath.dirname(rel), target))
    return repo.unit_of(joined)


def build(repo: Repo) -> dict[str, Any]:
    units = {u.id: u for u in repo.units()}
    rules = {r["kind"]: r for r in repo.registry("boundaries")["rules"]}
    edges: dict[str, set[str]] = {u: set(units[u].uses) for u in units}
    problems: list[str] = []
    for src, target, text in imports(repo):
        owner = repo.unit_of(src)
        assert owner is not None
        if target not in owner.uses:
            problems.append(
                f"{src} imports '{text}' from {target}, but {owner.manifest} does not list it in uses"
            )
        edges[owner.id].add(target)
    for name, unit in units.items():
        rule = rules.get(unit.kind)
        for target in sorted(edges[name]):
            if target not in units:
                continue
            if rule is None:
                problems.append(f"{name}: no boundary rule for kind '{unit.kind}'")
                break
            if units[target].kind not in rule["may_use"]:
                problems.append(
                    f"{name} ({unit.kind}) uses {target} ({units[target].kind}): "
                    f"not allowed, {rule['why']}"
                )
    problems += [f"cycle: {' -> '.join(c)}" for c in cycles(edges)]
    return {
        "units": {
            name: {"kind": units[name].kind, "uses": sorted(edges[name])}
            for name in sorted(units)
        },
        "problems": problems,
    }


def cycles(edges: dict[str, set[str]]) -> list[list[str]]:
    found: list[list[str]] = []
    state: dict[str, int] = {}

    def visit(node: str, path: list[str]) -> None:
        state[node] = 1
        for nxt in sorted(edges.get(node, ())):
            if state.get(nxt) == 1:
                found.append(path[path.index(nxt) :] + [nxt])
            elif nxt in edges and state.get(nxt) is None:
                visit(nxt, path + [nxt])
        state[node] = 2

    for node in sorted(edges):
        if state.get(node) is None:
            visit(node, [node])
    return found


def text(graph: dict[str, Any]) -> str:
    lines = []
    for name, info in graph["units"].items():
        uses = ", ".join(info["uses"]) or "nothing"
        lines.append(f"{name} ({info['kind']}) uses {uses}")
    if graph["problems"]:
        lines.append("")
        lines += [f"problem: {p}" for p in graph["problems"]]
    else:
        lines.append("no boundary problems")
    return "\n".join(lines)
