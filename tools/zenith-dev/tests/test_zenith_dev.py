"""Tests for zenith-dev against small throwaway repos built in a temp folder.

Each repo gets a copy of the real registries, so these tests also prove the
registries themselves drive the behaviour.
"""

from __future__ import annotations

import io
import json
import shutil
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))

from zenith_dev import cli, docs, graph, index
from zenith_dev.repo import REGISTRY_REL, Repo

REAL_REGISTRY = HERE.parent / "registry"
HEADINGS = [
    "What it owns",
    "Public entry points",
    "Key files",
    "Tests & checks",
    "Boundaries",
]


def readme(name: str) -> str:
    body = [f"# {name}", ""]
    for h in HEADINGS:
        body += [f"## {h}", "", "Something.", ""]
    return "\n".join(body)


def package(
    root: Path,
    name: str,
    uses: list[str] | None = None,
    files: dict[str, str] | None = None,
) -> Path:
    folder = root / "packages" / name
    folder.mkdir(parents=True)
    manifest = {
        "name": f"@zenith/{name}",
        "description": f"{name} package",
        "zenith": {"entry": [], "tests": [], "uses": uses or []},
    }
    (folder / "package.json").write_text(json.dumps(manifest))
    (folder / "README.md").write_text(readme(name))
    for rel, text in (files or {}).items():
        (folder / rel).parent.mkdir(parents=True, exist_ok=True)
        (folder / rel).write_text(text)
    return folder


class TempRepo(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        shutil.copytree(REAL_REGISTRY, self.root / REGISTRY_REL)
        tool = (self.root / REGISTRY_REL).parent
        (tool / "pyproject.toml").write_text(
            '[project]\nname = "zenith-dev"\ndescription = "d"\n[tool.zenith]\ntests = []\n'
        )
        (tool / "README.md").write_text(readme("zenith-dev"))
        (self.root / "AGENTS.md").write_text("# Agents\n")
        for name in ("CLAUDE.md", "GEMINI.md", "CODEX.md"):
            (self.root / name).write_text("Read AGENTS.md first.\n")
        (self.root / "README.md").write_text("# Zenith\n")
        (self.root / "INDEX.md").write_text(
            "# Index\n\n"
            "<!-- zenith-dev index: begin (generated, do not edit by hand) -->\n"
            "<!-- zenith-dev index: end -->\n"
        )
        (self.root / "docs" / "DECISIONS").mkdir(parents=True)
        (self.root / "docs" / "MAP.md").write_text("# Map\n")

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def repo(self) -> Repo:
        return Repo(self.root)


class Units(TempRepo):
    def test_reads_manifest_fields(self) -> None:
        package(self.root, "alpha", files={"src/a.js": ""})
        unit = self.repo().unit("alpha")
        assert unit is not None
        self.assertEqual(unit.kind, "package")
        self.assertEqual(unit.name, "@zenith/alpha")
        self.assertEqual(unit.summary, "alpha package")
        self.assertEqual(unit.tests, [])
        self.assertEqual(docs.check_units(self.repo()), [])

    def test_missing_manifest_and_readme_are_problems(self) -> None:
        (self.root / "packages" / "bare").mkdir(parents=True)
        problems = docs.check_units(self.repo())
        self.assertTrue(any("no manifest" in p for p in problems))
        self.assertTrue(any("no README.md" in p for p in problems))

    def test_readme_needs_all_headings_and_line_cap(self) -> None:
        folder = package(self.root, "beta")
        (folder / "README.md").write_text("# beta\n\n## What it owns\n" + "x\n" * 70)
        problems = docs.check_units(self.repo())
        self.assertTrue(any("missing heading 'Key files'" in p for p in problems))
        self.assertTrue(any("limit 60" in p for p in problems))

    def test_unknown_use_is_a_problem(self) -> None:
        package(self.root, "gamma", uses=["nope"])
        self.assertTrue(
            any("unknown unit 'nope'" in p for p in docs.check_units(self.repo()))
        )


class Index(TempRepo):
    def test_write_then_fresh_then_stale_after_change(self) -> None:
        package(self.root, "alpha")
        cmds = cli.commands()
        index.write(self.repo(), cmds)
        self.assertEqual(index.stale(self.repo(), cmds), [])
        text = (self.root / "INDEX.md").read_text()
        self.assertIn("`packages/alpha`", text)
        package(self.root, "beta")
        stale = index.stale(self.repo(), cmds)
        self.assertEqual(len(stale), 2)

    def test_index_is_deterministic(self) -> None:
        package(self.root, "alpha")
        a, _ = index.render(self.repo(), cli.commands())
        b, _ = index.render(self.repo(), cli.commands())
        self.assertEqual(a, b)


class Graph(TempRepo):
    def test_undeclared_import_is_flagged(self) -> None:
        package(self.root, "base", files={"src/x.js": "export const x = 1;\n"})
        package(
            self.root,
            "top",
            files={"src/y.js": "import { x } from '../../base/src/x.js';\n"},
        )
        problems = graph.build(self.repo())["problems"]
        self.assertTrue(
            any("does not list it in uses" in p for p in problems), problems
        )

    def test_declared_import_is_fine(self) -> None:
        package(self.root, "base", files={"src/x.js": "export const x = 1;\n"})
        package(
            self.root,
            "top",
            uses=["base"],
            files={"src/y.js": "import '../../base/src/x.js';\n"},
        )
        self.assertEqual(graph.build(self.repo())["problems"], [])

    def test_kind_rule_and_cycle(self) -> None:
        package(self.root, "one", uses=["two"])
        package(self.root, "two", uses=["one"])
        tool = self.root / "tools" / "helper"
        tool.mkdir(parents=True)
        (tool / "pyproject.toml").write_text(
            '[project]\nname = "helper"\ndescription = "h"\n[tool.zenith]\ntests = []\nuses = []\n'
        )
        (tool / "README.md").write_text(readme("helper"))
        man = json.loads((self.root / "packages/one/package.json").read_text())
        man["zenith"]["uses"].append("helper")
        (self.root / "packages/one/package.json").write_text(json.dumps(man))
        problems = graph.build(self.repo())["problems"]
        self.assertTrue(any("not allowed" in p for p in problems), problems)
        self.assertTrue(any(p.startswith("cycle:") for p in problems), problems)


class Docs(TempRepo):
    def test_paths_in_docs_must_exist_unless_planned(self) -> None:
        (self.root / "docs" / "real.json").write_text("{}")
        (self.root / "docs" / "MAP.md").write_text(
            "# Map\n`docs/real.json` is here.\n`docs/gone.json` is not.\n"
            "`crates/core/` comes later (planned).\n`bin/zenith-dev check` has a space.\n"
        )
        problems = docs.check_paths(self.repo())
        self.assertEqual(len(problems), 1, problems)
        self.assertIn("docs/gone.json", problems[0])

    def test_missing_paths_git_ignores_are_generated_not_problems(self) -> None:
        (self.root / ".gitignore").write_text("/docs/shots/\ntarget/\n")
        (self.root / "packages" / "one").mkdir(parents=True, exist_ok=True)
        (self.root / "packages" / "one" / "README.md").write_text(
            "# One\nShots go in `../../docs/shots/`.\n"
        )
        (self.root / "docs" / "MAP.md").write_text(
            "# Map\n`docs/shots/` and `target/debug/` are made by the build.\n"
            "`docs/shotz/` is a typo.\n"
        )
        problems = docs.check_paths(self.repo())
        self.assertEqual(len(problems), 1, problems)
        self.assertIn("docs/shotz/", problems[0])

    def test_adr_numbers_status_and_headings(self) -> None:
        d = self.root / "docs" / "DECISIONS"
        good = "# ADR-001: A\n\n## Status\n\nAccepted 2026-11-24\n\n## Context\n\n## Decision\n\n## Consequences\n"
        (d / "ADR-001-a.md").write_text(good)
        (d / "ADR-003-c.md").write_text(good.replace("Accepted", "Maybe"))
        found, problems = docs.decisions(self.repo())
        self.assertEqual([f["id"] for f in found], ["ADR-001", "ADR-003"])
        self.assertTrue(any("without gaps" in p for p in problems))
        self.assertTrue(any("status 'maybe'" in p for p in problems))

    def test_pointer_files_must_point_to_agents(self) -> None:
        (self.root / "GEMINI.md").write_text("Hello.\n")
        problems = docs.check_limits(self.repo())
        self.assertEqual(problems, ["GEMINI.md must point to AGENTS.md"])

    def test_status_needs_evidence_for_verified(self) -> None:
        status = {
            "project": "zenith",
            "updated": "2026-11-24",
            "current_phase": "0",
            "phases": [
                {
                    "id": "0",
                    "items": [
                        {"what": "a", "state": "verified"},
                        {
                            "what": "b",
                            "state": "verified",
                            "evidence": "see `docs/nope.txt`",
                        },
                        {"what": "c", "state": "sort of"},
                        {"what": "d", "state": "planned"},
                    ],
                }
            ],
        }
        (self.root / "docs" / "STATUS.json").write_text(json.dumps(status))
        problems = docs.check_status(self.repo())
        self.assertEqual(len(problems), 3, problems)


class New(TempRepo):
    def test_new_unit_is_valid_and_indexed(self) -> None:
        out = io.StringIO()
        with redirect_stdout(out):
            code = cli.main(
                [
                    "--root",
                    str(self.root),
                    "new",
                    "package",
                    "zenith-thing",
                    "--summary",
                    "A thing",
                ]
            )
        self.assertEqual(code, 0)
        repo = self.repo()
        unit = repo.unit("zenith-thing")
        assert unit is not None
        self.assertEqual(unit.summary, "A thing")
        self.assertEqual(docs.check_units(repo), [])
        self.assertEqual(index.stale(repo, cli.commands()), [])

    def test_new_refuses_bad_names_and_kinds(self) -> None:
        with redirect_stdout(io.StringIO()), _quiet():
            self.assertEqual(
                cli.main(
                    [
                        "--root",
                        str(self.root),
                        "new",
                        "package",
                        "Bad Name",
                        "--summary",
                        "x",
                    ]
                ),
                1,
            )
            self.assertEqual(
                cli.main(
                    [
                        "--root",
                        str(self.root),
                        "new",
                        "spaceship",
                        "ok",
                        "--summary",
                        "x",
                    ]
                ),
                1,
            )


class _quiet:
    def __enter__(self) -> None:
        self.err = sys.stderr
        sys.stderr = io.StringIO()

    def __exit__(self, *exc: object) -> None:
        sys.stderr = self.err


class RealRepo(unittest.TestCase):
    def test_map_json_lists_this_tool(self) -> None:
        out = io.StringIO()
        with redirect_stdout(out):
            self.assertEqual(cli.main(["map", "--json"]), 0)
        data = json.loads(out.getvalue())
        self.assertIn("zenith-dev", [u["id"] for u in data["index"]["units"]])


if __name__ == "__main__":
    unittest.main()
