"""zenith-dev: one command for finding your way around Zenith and checking it.

bin/zenith-dev map [--json]        the whole repo in one screen
bin/zenith-dev info UNIT           one unit: entry points, tests, README
bin/zenith-dev index               regenerate zenith.index.json and INDEX.md
bin/zenith-dev graph [--json]      unit dependencies and boundary problems
bin/zenith-dev check [FILES] [--tests] [--fix]
bin/zenith-dev new KIND NAME --summary TEXT
bin/zenith-dev status [--json]     the current phase from docs/STATUS.json
bin/zenith-dev release ...         audit and package release archives
"""

from __future__ import annotations

import argparse
import json
import re
import sys
import tomllib
import unicodedata
from pathlib import Path
from typing import Any

from . import check, docs, graph, index, release, status
from .repo import SKIP_DIRS, Repo

# Lower-case ASCII words joined by single hyphens, starting with a letter:
# what Cargo, npm and Python all accept as a package name.
UNIT_NAME = re.compile(r"[a-z][a-z0-9]*(?:-[a-z0-9]+)*")
# Control characters, line breaks and lone surrogates: a summary is one line.
NOT_IN_SUMMARY = {"Cc", "Cs", "Zl", "Zp"}

DESCRIPTION = "One command for finding your way around Zenith and checking it."


def parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(prog="zenith-dev", description=DESCRIPTION)
    p.add_argument("--root", type=Path, help="repo root (default: this checkout)")
    sub = p.add_subparsers(dest="command", required=True)
    m = sub.add_parser("map", help="Show the whole repo map in one compact screen")
    m.add_argument("--json", action="store_true")
    i = sub.add_parser("info", help="Show one unit: entry points, tests, README, users")
    i.add_argument("unit")
    sub.add_parser(
        "index", help="Regenerate zenith.index.json and the table in INDEX.md"
    )
    g = sub.add_parser(
        "graph", help="Print the unit dependency graph and flag boundary problems"
    )
    g.add_argument("--json", action="store_true")
    c = sub.add_parser(
        "check",
        help="Run docs, index, boundary, format, lint, type and (with --tests) test checks",
    )
    c.add_argument("files", nargs="*", help="limit file checks and tests to these")
    c.add_argument("--tests", action="store_true", help="also run the units' tests")
    c.add_argument(
        "--fix", action="store_true", help="format files and regenerate the index first"
    )
    n = sub.add_parser(
        "new", help="Start a new unit from its area's template, then reindex"
    )
    n.add_argument("kind")
    n.add_argument("name")
    n.add_argument("--summary", required=True)
    s = sub.add_parser(
        "status", help="Show where status lives and the current phase from it"
    )
    s.add_argument("--json", action="store_true")
    r = sub.add_parser(
        "release",
        help="Audit, stage, pack and verify Zenith release bundles and external installers",
    )
    r.add_argument(
        "--audit-repo", action="store_true", help="scan git files and history"
    )
    r.add_argument(
        "--target", help="target or external_target from registry/release.json"
    )
    r.add_argument(
        "--stage-target",
        help="stage a target or external_target (e.g. windows-x86_64-setup, macos-universal) with provenance",
    )
    r.add_argument("--bin-dir", type=Path, help="folder holding built release binaries")
    r.add_argument(
        "--stage-dir",
        type=Path,
        help="empty or new folder for --stage-target output (e.g. stage/Zenith or stage/Zenith.app)",
    )
    r.add_argument(
        "--verify-stage",
        type=Path,
        help="verify a staged bundle directory (pre- or post-signing) against --target",
    )
    r.add_argument(
        "--verify-asset",
        type=Path,
        help="verify a built archive, Windows Setup .exe or macOS .dmg against --target",
    )
    r.add_argument(
        "--register-asset",
        type=Path,
        help="verify and register an external Windows Setup .exe or macOS .dmg into --out",
    )
    r.add_argument(
        "--out", type=Path, help="output folder (default outputs/release/<ver>)"
    )
    r.add_argument(
        "--channel",
        default=None,
        help="release channel stored in zenith-release.json (stable or private)",
    )
    r.add_argument(
        "--visibility",
        default=None,
        help="release visibility stored in manifest/provenance (public or private)",
    )
    r.add_argument(
        "--manifest-url",
        help="explicit https:// update manifest URL (private builds only)",
    )
    r.add_argument(
        "--version",
        help="override expected release version when verifying historical assets",
    )
    r.add_argument(
        "--verify-dir",
        type=Path,
        help="verify release-manifest.json, SHA256SUMS and archives in DIR",
    )
    r.add_argument(
        "--allow-partial",
        action="store_true",
        help="with --verify-dir, allow subset of listed archives (still requires >= 1)",
    )
    r.add_argument(
        "--verify-manifest",
        type=Path,
        help="verify a standalone release-manifest.json file",
    )
    return p


def commands() -> list[tuple[str, str]]:
    sub = next(
        a for a in parser()._actions if isinstance(a, argparse._SubParsersAction)
    )
    return [(f"bin/zenith-dev {c.dest}", c.help or "") for c in sub._choices_actions]


def show_map(repo: Repo, as_json: bool) -> int:
    idx = index.build(repo, commands())
    now = status.read(repo)
    if as_json:
        print(json.dumps({"index": idx, "status": now}, indent=2, ensure_ascii=False))
        return 0
    print(f"Zenith at {repo.root}")
    if "counts" in now:
        print(
            f"Phase {now['phase']}: {now.get('name', '')} ({now.get('state', '')}; "
            f"{status.counts_text(now['counts'])})"
        )
        for wait in now.get("waiting_on", []):
            print(f"  waiting on: {wait}")
    elif now.get("problem"):
        print(f"Status: {now['problem']}")
    print(
        "Start: AGENTS.md, this map, the unit's README, docs/STATUS.json,"
        " docs/CREED.md\n"
    )
    for area in idx["areas"]:
        print(f"{area['path']}/  {area['about']}")
        for u in (u for u in idx["units"] if u["area"] == area["path"]):
            tests = " ".join(u["tests"]) if u["tests"] else "no tests"
            print(f"  {u['id']:<14} {u['summary']}")
            print(
                f"  {'':<14} entry: {', '.join(u['entry']) or 'none'} | tests: {tests}"
            )
    print("\nDecisions:")
    for d in idx["decisions"]:
        print(f"  {d['id']} {decision_line(d)}")
    print("Docs: " + ", ".join(d["path"] for d in idx["docs"]))
    if idx["plans"]:
        print("Plans: " + ", ".join(Path(d["path"]).name for d in idx["plans"]))
    print("Commands: " + ", ".join(c.split()[-1] for c, _ in commands()))
    return 0


def decision_line(decision: dict[str, Any]) -> str:
    """'One rule file: accepted (2026-11-24, Phase 0)' from an ADR's title and
    Status line, without the id the title repeats or the closing full stop."""
    title = re.sub(r"^ADR-\d+:\s*", "", decision["title"])
    status = decision["status"].strip().rstrip(".")
    status = status[:1].lower() + status[1:]
    return f"{title}: {status}" if status else title


def show_info(repo: Repo, key: str) -> int:
    unit = repo.unit(key)
    if unit is None:
        names = ", ".join(u.id for u in repo.units())
        print(f"no unit '{key}'; units: {names}", file=sys.stderr)
        return 1
    used_by = [u.id for u in repo.units() if unit.id in u.uses]
    print(f"{unit.id} ({unit.kind}) at {unit.path}")
    print(f"  {unit.summary}")
    manifest = f"{unit.path}/{unit.manifest}" if unit.manifest else "missing"
    print(f"  manifest: {manifest}")
    print(f"  readme:   {unit.readme or 'missing'}")
    print(f"  entry:    {', '.join(unit.entry) or 'none'}")
    print(
        f"  tests:    {' '.join(unit.tests) if unit.tests else 'none'} (run in {unit.path})"
    )
    print(f"  check:    bin/zenith-dev check {unit.path} --tests")
    print(
        f"  uses:     {', '.join(unit.uses) or 'nothing'}; used by: {', '.join(used_by) or 'nothing'}"
    )
    if unit.readme:
        text = repo.read(repo.root / unit.readme)
        owns = docs.section_paragraph(text, "What it owns")
        if owns:
            print("  owns:     " + "\n            ".join(owns))
    for problem in unit.problems:
        print(f"  problem:  {problem}")
    return 0


def fill(value: Any, name: str, summary: str) -> Any:
    """Put the name and summary into a template (strings, lists and dicts)."""
    if isinstance(value, str):
        return value.replace("{name}", name).replace("{summary}", summary)
    if isinstance(value, list):
        return [fill(v, name, summary) for v in value]
    if isinstance(value, dict):
        return {k: fill(v, name, summary) for k, v in value.items()}
    return value


def new_unit(repo: Repo, kind: str, name: str, summary: str) -> int:
    areas = [a for a in repo.registry("areas")["areas"] if a["kind"] == kind]
    if not areas:
        kinds = ", ".join(a["kind"] for a in repo.registry("areas")["areas"])
        print(
            f"no area for kind '{kind}' (kinds: {kinds}); add one to areas.json",
            file=sys.stderr,
        )
        return 1
    if not UNIT_NAME.fullmatch(name) or name in SKIP_DIRS:
        print(
            "unit names are lower-case words of letters and digits joined by single "
            "hyphens, starting with a letter (not a name the scan skips, such as target)",
            file=sys.stderr,
        )
        return 1
    if not summary.strip() or any(
        unicodedata.category(c) in NOT_IN_SUMMARY for c in summary
    ):
        print(
            "the summary must be one line of text, with no tabs or control characters",
            file=sys.stderr,
        )
        return 1
    if repo.unit(name):
        print(f"a unit called {name} already exists", file=sys.stderr)
        return 1
    area = areas[0]
    folder = repo.root / area["path"] / name
    if folder.exists() or folder.is_symlink():
        print(f"{area['path']}/{name} already exists", file=sys.stderr)
        return 1
    template = area["new"]
    raw = template["content"]
    # A string template is TOML or JSON text, so the summary goes in escaped.
    # TOML takes raw UTF-8, so only quotes and backslashes need escaping.
    content = fill(
        raw,
        name,
        (
            json.dumps(summary, ensure_ascii=False)[1:-1]
            if isinstance(raw, str)
            else summary
        ),
    )
    text = content if isinstance(content, str) else json.dumps(content, indent=2) + "\n"
    spec = next(
        (
            m
            for m in repo.registry("manifests")["manifests"]
            if m["file"] == template["manifest"]
        ),
        None,
    )
    if spec is not None:
        try:
            if spec["format"] == "toml":
                tomllib.loads(text)
            else:
                json.loads(text)
        except (ValueError, tomllib.TOMLDecodeError) as exc:
            print(
                f"the {template['manifest']} template for {kind} did not give a valid "
                f"file ({exc}); nothing was written",
                file=sys.stderr,
            )
            return 1
    folder.mkdir(parents=True)
    (folder / template["manifest"]).write_text(text, encoding="utf-8")
    for rel, body in fill(template.get("files", {}), name, summary).items():
        (folder / rel).parent.mkdir(parents=True, exist_ok=True)
        (folder / rel).write_text(body, encoding="utf-8")
    heads = repo.registry("docs")["unit_readme"]["headings"]
    readme = [f"# {name}", "", summary, ""]
    for h in heads:
        readme += [f"## {h}", "", "To write.", ""]
    (folder / "README.md").write_text("\n".join(readme), encoding="utf-8")
    fresh = Repo(repo.root)
    index.write(fresh, commands())
    print(
        f"made {fresh.rel(folder)}; fill in its README, then run bin/zenith-dev check"
    )
    if template.get("note"):
        print("note: " + fill(template["note"], name, summary))
    return 0


def main(argv: list[str] | None = None) -> int:
    args = parser().parse_args(argv)
    repo = Repo(args.root)
    if args.command == "map":
        return show_map(repo, args.json)
    if args.command == "info":
        return show_info(repo, args.unit)
    if args.command == "index":
        changed = index.write(repo, commands())
        print("updated: " + ", ".join(changed) if changed else "index already fresh")
        return 0
    if args.command == "graph":
        g = graph.build(repo)
        print(json.dumps(g, indent=2) if args.json else graph.text(g))
        return 1 if g["problems"] else 0
    if args.command == "check":
        return check.run_all(repo, args.files, args.tests, args.fix, commands())
    if args.command == "new":
        return new_unit(repo, args.kind, args.name, args.summary)
    if args.command == "status":
        now = status.read(repo)
        print(
            json.dumps(now, indent=2, ensure_ascii=False)
            if args.json
            else status.text(now)
        )
        return 1 if now.get("problem") else 0
    if args.command == "release":
        return run_release(repo, args)
    return 2


def run_release(repo: Repo, args: argparse.Namespace) -> int:
    has_pack = bool(args.target) and not any(
        [args.verify_stage, args.verify_asset, args.register_asset]
    )
    if not any(
        [
            args.audit_repo,
            has_pack,
            args.stage_target,
            args.verify_stage is not None,
            args.verify_asset is not None,
            args.register_asset is not None,
            args.verify_dir is not None,
            args.verify_manifest is not None,
        ]
    ):
        print(
            "give --audit-repo, --target TARGET --bin-dir DIR, --stage-target TARGET --bin-dir DIR --stage-dir DIR, "
            "--verify-stage DIR --target TARGET, --verify-asset FILE --target TARGET, "
            "--register-asset FILE --target TARGET, --verify-dir DIR or --verify-manifest FILE",
            file=sys.stderr,
        )
        return 2
    if args.audit_repo:
        problems = release.audit_repo(repo)
        if problems:
            for p in problems:
                print(f"problem: {p}", file=sys.stderr)
            return 1
        print("ok repo and git history pass release audit")
    if args.stage_target:
        if args.bin_dir is None or args.stage_dir is None:
            print(
                "--stage-target requires --bin-dir DIR and --stage-dir DIR",
                file=sys.stderr,
            )
            return 2
        problems = release.stage_target(
            repo,
            args.stage_target,
            args.bin_dir,
            args.stage_dir,
            channel=args.channel or "stable",
            visibility=args.visibility or "public",
            manifest_url=args.manifest_url,
        )
        if problems:
            for p in problems:
                print(f"problem: {p}", file=sys.stderr)
            return 1
        print(f"staged {args.stage_target} -> {args.stage_dir}")
    if has_pack:
        if args.bin_dir is None:
            print("--target requires --bin-dir", file=sys.stderr)
            return 2
        archive, problems = release.pack_target(
            repo,
            args.target,
            args.bin_dir,
            args.out,
            channel=args.channel or "stable",
            visibility=args.visibility or "public",
            manifest_url=args.manifest_url,
        )
        if problems or archive is None:
            for p in problems:
                print(f"problem: {p}", file=sys.stderr)
            return 1
        print(f"packed {archive}")
    if args.verify_stage is not None:
        if not args.target:
            print("--verify-stage requires --target TARGET", file=sys.stderr)
            return 2
        problems = release.verify_stage(
            repo,
            args.verify_stage,
            args.target,
            expected_version=args.version,
            expected_visibility=args.visibility,
            expected_channel=args.channel,
        )
        if problems:
            for p in problems:
                print(f"problem: {p}", file=sys.stderr)
            return 1
        print(f"ok staged bundle verified ({args.target}): {args.verify_stage}")
    if args.verify_asset is not None:
        if not args.target:
            print("--verify-asset requires --target TARGET", file=sys.stderr)
            return 2
        problems = release.verify_asset(
            repo,
            args.verify_asset,
            args.target,
            expected_version=args.version,
            expected_visibility=args.visibility,
        )
        if problems:
            for p in problems:
                print(f"problem: {p}", file=sys.stderr)
            return 1
        print(f"ok release asset verified ({args.target}): {args.verify_asset}")
    if args.register_asset is not None:
        if not args.target:
            print("--register-asset requires --target TARGET", file=sys.stderr)
            return 2
        dest, problems = release.register_asset(
            repo,
            args.register_asset,
            args.target,
            args.out,
            channel=args.channel or "stable",
            visibility=args.visibility or "public",
            expected_version=args.version,
        )
        if problems or dest is None:
            for p in problems:
                print(f"problem: {p}", file=sys.stderr)
            return 1
        print(f"registered {dest}")
    if args.verify_dir is not None:
        problems = release.verify_manifest(
            repo,
            args.verify_dir / "release-manifest.json",
            check_files=True,
            allow_partial=args.allow_partial,
            expected_version=args.version,
        )
        if problems:
            for p in problems:
                print(f"problem: {p}", file=sys.stderr)
            return 1
        print(f"ok release folder verified: {args.verify_dir}")
    if args.verify_manifest is not None:
        problems = release.verify_manifest(
            repo,
            args.verify_manifest,
            check_files=False,
            expected_version=args.version,
        )
        if problems:
            for p in problems:
                print(f"problem: {p}", file=sys.stderr)
            return 1
        print(f"ok release manifest verified: {args.verify_manifest}")
    return 0
