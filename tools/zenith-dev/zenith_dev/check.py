"""zenith-dev check: the docs rules, the index, the graph, every file and repo
check in registry/checks.json and (with --tests) the units' own tests, in one go.

Prints one line per check ("ok", "fail" or "skip"), the problems under a
failed one, and one summary line at the end ("check: 0 problems" or
"check: 3 problems in 2 checks"); exits 0 only when there are no problems.
"""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
from collections.abc import Callable
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from . import docs, graph, index
from .repo import Repo

TIMEOUT = 900
QUIET_ENV = {"NO_COLOR": "1", "CARGO_TERM_COLOR": "never"}


@dataclass
class Result:
    """One check's outcome. ok is None when the check was skipped; count is
    how many problems it found and lines is what to show under it."""

    name: str
    ok: bool | None
    count: int = 0
    lines: list[str] = field(default_factory=list)
    note: str = ""


def found(name: str, problems: list[str], note: str = "") -> Result:
    """A check whose problems are already one line each."""
    return Result(name, not problems, len(problems), problems, note)


def skipped(name: str, why: str) -> Result:
    return Result(name, None, note=why)


def commands_for(cmd: list[str], files: list[str]) -> list[list[str]]:
    """The command lines to run: once per file for {file}, once for {files}."""
    if "{file}" in cmd:
        return [[f if part == "{file}" else part for part in cmd] for f in files]
    out: list[str] = []
    for part in cmd:
        out += files if part == "{files}" else [part]
    return [out]


def run(cmd: list[str], cwd: str | Path) -> tuple[int, str]:
    try:
        proc = subprocess.run(
            cmd,
            cwd=cwd,
            capture_output=True,
            text=True,
            timeout=TIMEOUT,
            check=False,
            env={**os.environ, **QUIET_ENV},
        )
    except subprocess.TimeoutExpired:
        return 1, f"timed out after {TIMEOUT} s: {' '.join(cmd)}"
    except OSError as exc:
        return 1, f"could not run {cmd[0]}: {exc}"
    return proc.returncode, (proc.stdout + proc.stderr).strip()


def tail(text: str, n: int = 12) -> list[str]:
    lines = [line.rstrip() for line in text.splitlines() if line.strip()]
    return lines[-n:]


def gist(text: str, n: int = 12) -> list[str]:
    """A long tool output cut to its head and tail: errors such as a Node
    stack trace say what went wrong at the top, linters sum up at the end."""
    lines = [line.rstrip() for line in text.splitlines() if line.strip()]
    if len(lines) <= n:
        return lines
    head = n - n // 3
    return (
        lines[:head]
        + [f"... ({plural(len(lines) - n, 'more line')})"]
        + lines[head - n :]
    )


def flagged(repo: Repo, files: list[str], out: str) -> int:
    """How many of the files a tool's output names (at least one problem)."""
    named = [f for f in files if f in out or str(repo.root / f) in out]
    return max(1, len(named))


PASS_PATTERNS = (
    re.compile(r"test result: \w+\. (\d+) passed; (\d+) failed"),
    re.compile(r"^\S*\s*pass (\d+)$", re.MULTILINE),
    re.compile(r"^\S*\s*fail (\d+)$", re.MULTILINE),
    re.compile(r"^Ran (\d+) tests?", re.MULTILINE),
)


def test_summary(out: str) -> str:
    """'N passed, M failed' from cargo, node --test or unittest output."""
    cargo, node_pass, node_fail, unittest = PASS_PATTERNS
    if runs := cargo.findall(out):
        passed, failed = (sum(int(r[i]) for r in runs) for i in (0, 1))
    elif node_pass.search(out):
        passed = sum(int(n) for n in node_pass.findall(out))
        failed = sum(int(n) for n in node_fail.findall(out))
    elif m := unittest.search(out):
        group = re.search(r"FAILED \(([^)]*)\)", out)
        counts = re.findall(
            r"(?:failures|errors)=(\d+)", group.group(1) if group else ""
        )
        failed = sum(int(c) for c in counts)
        passed = int(m.group(1)) - failed
    else:
        last = tail(out, 1)
        return last[0] if last else "no output"
    return f"{passed} passed, {failed} failed"


def file_check(repo: Repo, spec: dict[str, Any], pool: list[str], fix: bool) -> Result:
    name = spec["id"]
    files = repo.match(spec["match"], pool)
    if not files:
        return skipped(name, "no matching files")
    note = plural(len(files), "file")
    if spec.get("builtin") == "json":
        bad = []
        for f in files:
            try:
                json.loads((repo.root / f).read_bytes().decode("utf-8"))
            except (json.JSONDecodeError, UnicodeDecodeError) as exc:
                bad.append(f"{f}: {exc}")
        return found(name, bad, note)
    tool = spec.get("tool")
    if tool and shutil.which(tool) is None:
        if spec.get("optional"):
            return skipped(name, f"{tool} is not installed")
        return found(name, [f"{tool} is not installed (needed for {note})"])
    if fix and spec.get("fix"):
        for cmd in commands_for(spec["fix"], files):
            run(cmd, repo.root)
    if "{file}" in spec["cmd"]:
        count, lines = 0, []
        for f, cmd in zip(files, commands_for(spec["cmd"], files), strict=True):
            code, out = run(cmd, repo.root)
            if code:
                count += 1
                lines += [f"{f}:"] + [f"  {line}" for line in gist(out, 6)]
        return Result(name, not count, count, lines, note)
    code, out = run(commands_for(spec["cmd"], files)[0], repo.root)
    if not code:
        return Result(name, True, note=note)
    return Result(name, False, flagged(repo, files, out), gist(out), note)


def repo_check(
    repo: Repo, spec: dict[str, Any], pool: list[str] | None, fix: bool
) -> Result:
    name = spec["id"]
    needs = spec.get("when_exists")
    if needs and not (repo.root / needs).exists():
        return skipped(name, f"{needs} does not exist yet")
    if pool is not None and spec.get("match") and not repo.match(spec["match"], pool):
        return skipped(name, "none of the given files concern it")
    tool = spec.get("tool")
    if tool and shutil.which(tool) is None:
        if spec.get("optional"):
            return skipped(name, f"{tool} is not installed")
        return found(name, [f"{tool} is not installed"])
    if fix and spec.get("fix"):
        run(spec["fix"], repo.root)
    code, out = run(spec["cmd"], repo.root)
    return Result(name, not code, 1 if code else 0, gist(out) if code else [])


def unit_tests(repo: Repo, pool: list[str] | None) -> list[Result]:
    """Each unit's tests command, run inside the unit's folder."""
    touched = None
    if pool is not None:
        touched = {u.id for f in pool if (u := repo.unit_of(f))}
    results = []
    for unit in repo.units():
        if touched is not None and unit.id not in touched:
            continue
        name = f"tests: {unit.id}"
        if not unit.tests:
            results.append(skipped(name, "declares no tests"))
            continue
        code, out = run(unit.tests, repo.root / unit.path)
        lines = gist(out) if code else []
        results.append(
            Result(name, not code, 1 if code else 0, lines, test_summary(out))
        )
    return results


def wanted_path(repo: Repo, given: str) -> str:
    """A file or folder named on the command line, as a repo-relative path."""
    path = Path(given).expanduser()
    if not path.is_absolute():
        path = path if path.exists() else repo.root / given
    try:
        return repo.rel(path)
    except ValueError:
        raise SystemExit(f"{given} is not inside {repo.root}") from None


def plural(n: int, word: str) -> str:
    return f"{n} {word}" if n == 1 else f"{n} {word}s"


def summary_line(results: list[Result]) -> str:
    bad = [r for r in results if r.ok is False]
    problems = sum(max(1, r.count) for r in bad)
    fine = sum(1 for r in results if r.ok)
    skips = sum(1 for r in results if r.ok is None)
    head = f"check: {plural(problems, 'problem')}"
    if bad:
        head += f" in {plural(len(bad), 'check')}"
    return f"{head} ({fine} fine, {skips} skipped)"


def report(results: list[Result], say: Callable[[str], None]) -> None:
    for r in results:
        word = "ok  " if r.ok else ("skip" if r.ok is None else "fail")
        extra = []
        if r.note:
            extra.append(r.note)
        if r.ok is False:
            extra.append(plural(max(1, r.count), "problem"))
        say(f"{word}  {r.name}" + (f" ({'; '.join(extra)})" if extra else ""))
        if r.ok is False:
            for line in r.lines:
                say(f"      {line}")
    say("")
    say(summary_line(results))


def run_all(
    repo: Repo,
    files: list[str] | None,
    tests: bool,
    fix: bool,
    commands: list[tuple[str, str]],
    say: Callable[[str], None] = print,
) -> int:
    if fix:
        index.write(repo, commands)
    pool = repo.files()
    limited: list[str] | None = None
    named: list[str] = []
    if files:
        wanted = {wanted_path(repo, f) for f in files}
        named = [
            f"{w} does not exist"
            for w in sorted(wanted)
            if not (repo.root / w).exists()
        ]
        limited = [
            f
            for f in pool
            if f in wanted or any(f.startswith(w.rstrip("/") + "/") for w in wanted)
        ]
        pool = limited
    _, adr_problems = docs.decisions(repo)
    results: list[Result] = (
        [found("files named on the command line", named)] if files else []
    )
    results += [
        found("units have a manifest and a README", docs.check_units(repo)),
        found("doc size limits and pointer files", docs.check_limits(repo)),
        found("decision records", adr_problems),
        found("paths named in docs exist", docs.check_paths(repo)),
        found("status file", docs.check_status(repo)),
        found("index is fresh", index.stale(repo, commands)),
        found("boundaries", graph.build(repo)["problems"]),
    ]
    registry = repo.registry("checks")
    results += [file_check(repo, s, pool, fix) for s in registry["file_checks"]]
    results += [
        repo_check(repo, s, limited, fix) for s in registry.get("repo_checks", [])
    ]
    if tests:
        results += unit_tests(repo, limited)
    results.append(
        found("file names and the text read are UTF-8", list(repo.read_problems))
    )
    report(results, say)
    return 1 if any(r.ok is False for r in results) else 0
