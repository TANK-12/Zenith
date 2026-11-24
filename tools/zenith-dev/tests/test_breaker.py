"""Regression tests for the bugs a breaker found in zenith-dev (task 1403).

One test (or a small group) per bug, each against a throwaway repo with a
copy of the real registries, as in test_zenith_dev.py.
"""

from __future__ import annotations

import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

from test_phase0 import crate
from test_zenith_dev import TempRepo, package
from zenith_dev import check, cli, docs, graph, index, status
from zenith_dev.repo import REGISTRY_REL

GOOD_STATUS = {
    "project": "zenith",
    "updated": "2026-11-24",
    "current_phase": "0",
    "phases": [{"id": "0", "name": "Seed", "state": "in progress", "items": []}],
}


def cli_run(*args: str) -> tuple[int, str]:
    out = io.StringIO()
    with redirect_stdout(out), redirect_stderr(out):
        try:
            code = cli.main(list(args))
        except SystemExit as exc:
            code = 1
            out.write(str(exc))
    return code, out.getvalue()


class Base(TempRepo):
    def cli(self, *args: str) -> tuple[int, str]:
        return cli_run("--root", str(self.root), *args)

    def status_file(self, data: object) -> None:
        text = data if isinstance(data, str) else json.dumps(data)
        (self.root / "docs" / "STATUS.json").write_text(text)

    def no_checks(self) -> None:
        path = self.root / REGISTRY_REL / "checks.json"
        path.write_text(json.dumps({"file_checks": [], "repo_checks": []}))

    def clean(self) -> None:
        self.status_file(GOOD_STATUS)
        self.no_checks()
        self.cli("index")

    def check(self, files: list[str] | None = None) -> tuple[int, list[str]]:
        lines: list[str] = []
        code = check.run_all(
            self.repo(), files, False, False, cli.commands(), lines.append
        )
        return code, lines

    def problems(self) -> list[str]:
        return graph.build(self.repo())["problems"]


class NamedFiles(Base):
    def test_a_missing_file_is_a_problem(self) -> None:
        self.clean()
        code, lines = self.check(["tools/zenith-dev/typo.py", "nothere"])
        self.assertEqual(code, 1, lines)
        text = "\n".join(lines)
        self.assertIn("tools/zenith-dev/typo.py does not exist", text)
        self.assertIn("nothere does not exist", text)
        code, lines = self.check(["tools/zenith-dev/README.md"])
        self.assertEqual(code, 0, lines)


class ImportsInCommentsAndStrings(Base):
    def test_js_comments_strings_and_templates_are_not_imports(self) -> None:
        package(self.root, "b", files={"x.js": "export const x = 1;\n"})
        body = (
            '// Do not import x from "../b/x.js" here\n'
            '/* import y from "../b/y.js" */\n'
            'const s = `import z from "../b/z.js"`;\n'
            "const t = 'import(\"../b/t.js\")';\n"
            "export const a = 1;\n"
        )
        package(self.root, "a", files={"a.js": body})
        self.assertEqual(self.problems(), [])

    def test_real_js_imports_still_count_once(self) -> None:
        package(self.root, "b", files={"b.js": "export const b = 1;\n"})
        body = (
            'const re = /"/; const u = "http://x"; import { b } from "../b/b.js";\n'
            'import { b as c } from "../b/b.js";\n'
            'export { b as d } from "../b/b.js";\n'
        )
        package(self.root, "a", files={"a.js": body})
        problems = self.problems()
        self.assertEqual(len(problems), 1, problems)
        self.assertIn("imports '../b/b.js' from b", problems[0])

    def test_css_comment_is_not_an_import_but_bare_url_is(self) -> None:
        package(self.root, "b", files={"b.css": ""})
        package(self.root, "a", files={"a.css": '/* @import "../b/b.css"; */\n'})
        self.assertEqual(self.problems(), [])
        (self.root / "packages/a/a.css").write_text("@import url(../b/b.css);\n")
        problems = self.problems()
        self.assertEqual(len(problems), 1, problems)
        self.assertIn("'../b/b.css' from b", problems[0])

    def test_rust_doc_comments_and_strings_are_not_imports(self) -> None:
        crate(self.root, "zenith-core")
        body = (
            "//! See also zenith_core::Store\n"
            "/// zenith_core::x\n"
            "/* zenith_core::y /* nested */ zenith_core::z */\n"
            'const S: &str = "zenith_core::Store";\n'
            'const R: &str = r#"zenith_core::"y"#;\n'
            "fn f<'a>(c: char, _s: &'a str) -> bool { c == '\"' }\n"
        )
        crate(self.root, "zenith-undo", files={"src/lib.rs": body})
        self.assertEqual(self.problems(), [])
        lib = self.root / "crates/zenith-undo/src/lib.rs"
        lib.write_text(body + "fn g() { zenith_core::a(); zenith_core::b(); }\n")
        self.assertEqual(len(self.problems()), 1, self.problems())

    def test_rust_scan_sees_crates_without_the_zenith_prefix(self) -> None:
        crate(self.root, "undo")
        crate(self.root, "zenith-core", files={"src/lib.rs": "use undo::x;\n"})
        problems = self.problems()
        self.assertEqual(len(problems), 1, problems)
        self.assertIn("'undo' from undo", problems[0])


class WrongTypes(Base):
    def unit_problems(self) -> list[str]:
        return docs.check_units(self.repo())

    def test_zenith_section_that_is_not_a_table(self) -> None:
        folder = package(self.root, "a")
        (folder / "package.json").write_text(
            json.dumps({"name": "a", "description": "d", "zenith": "x"})
        )
        self.assertIn(
            "packages/a: package.json: zenith must be a table (object)",
            self.unit_problems(),
        )
        tool = self.root / REGISTRY_REL / ".." / "pyproject.toml"
        tool.write_text('[project]\nname = "zenith-dev"\ndescription = "d"\n')
        tool.write_text(tool.read_text() + '[tool]\nzenith = "x"\n')
        self.assertIn(
            "tools/zenith-dev: pyproject.toml: tool.zenith must be a table (object)",
            self.unit_problems(),
        )
        for cmd in ("map", "index", "graph"):
            self.cli(cmd)
        self.assertEqual(self.cli("info", "a")[0], 0)

    def test_lists_of_the_wrong_type(self) -> None:
        folder = package(self.root, "a")
        meta = {"tests": 5, "entry": [1], "uses": {"b": 1}}
        (folder / "package.json").write_text(
            json.dumps({"name": "a", "description": "d", "zenith": meta})
        )
        problems = self.unit_problems()
        for key in ("tests", "entry", "uses"):
            self.assertIn(
                f"packages/a: package.json: zenith.{key} must be a string or a list of strings",
                problems,
            )


class StatusShapes(Base):
    def test_odd_shapes_are_problems_not_crashes(self) -> None:
        cases = {
            "[]": "must hold a JSON object",
            '{"project":"z","updated":"u","current_phase":"0","phases":null}': "'phases' must be a list",
            '{"project":"z","updated":"u","current_phase":"0","phases":["0"]}': "phase 1 must be an object",
            '{"project":"z","updated":"u","current_phase":"0","phases":[{"id":"0","items":null}]}': "'items' must be a list",
            '{"project":"z","updated":"u","current_phase":"0","phases":[{"id":"0","items":["x"]}]}': "item 1 must be an object",
            '{"project":"z","updated":"u","current_phase":"0","phases":[{"id":"0","items":[{"what":"a","state":"planned","evidence":["ran it"]}]}]}': "evidence must be a string",
            '{"project":"z","updated":"u","current_phase":"9","phases":[{"id":"0","items":[]}]}': "no phase with id '9'",
            '{"project":"z","updated":"u","current_phase":"0","waiting_on":5,"phases":[{"id":"0","items":[]}]}': "'waiting_on' must be a list",
        }
        for text, want in cases.items():
            with self.subTest(text=text):
                self.status_file(text)
                problems = docs.check_status(self.repo())
                self.assertTrue(any(want in p for p in problems), problems)
                status.read(self.repo())
                self.cli("map")
                self.cli("status")

    def test_status_reports_null_phases_and_items(self) -> None:
        self.status_file({**GOOD_STATUS, "phases": None})
        self.assertIn("problem", status.read(self.repo()))
        self.status_file({**GOOD_STATUS, "phases": [{"id": "0", "items": None}]})
        self.assertIn("problem", status.read(self.repo()))

    def test_waiting_on_a_string_is_one_line(self) -> None:
        self.status_file({**GOOD_STATUS, "waiting_on": "Emerson"})
        self.assertEqual(status.read(self.repo())["waiting_on"], ["Emerson"])
        _, out = self.cli("status")
        self.assertIn("waiting on: Emerson\n", out)
        self.assertNotIn("waiting on: E\n", out)


class NewUnits(Base):
    def test_summary_outside_the_bmp_gives_valid_toml(self) -> None:
        for kind, name, manifest, key in (
            ("crate", "zenith-emo", "crates/zenith-emo/Cargo.toml", "package"),
            ("tool", "emo-tool", "tools/emo-tool/pyproject.toml", "project"),
        ):
            code, out = self.cli("new", kind, name, "--summary", 'Undo "store" 😀')
            self.assertEqual(code, 0, out)
            data = tomllib.loads((self.root / manifest).read_text())
            self.assertEqual(data[key]["description"], 'Undo "store" 😀')
        unit = self.repo().unit("zenith-emo")
        assert unit is not None
        self.assertEqual(unit.problems, [])

    def test_summary_must_be_one_line(self) -> None:
        for summary in ("Line one\nfn broken(", "tab\tin it", "nul\x00", ""):
            with self.subTest(summary=summary):
                code, out = self.cli("new", "crate", "zenith-nl", "--summary", summary)
                self.assertEqual(code, 1, out)
                self.assertFalse((self.root / "crates/zenith-nl").exists())

    def test_names_cargo_or_the_scan_would_reject(self) -> None:
        for name in ("target", "1abc", "a--b", "a-", "-a", "²", "node_modules"):
            with self.subTest(name=name):
                code, out = self.cli("new", "crate", name, "--summary", "x")
                self.assertEqual(code, 1, out)
                self.assertFalse((self.root / "crates" / name).exists())
        self.assertEqual(self.cli("new", "crate", "a1-b2", "--summary", "x")[0], 0)

    def test_existing_path_is_a_message_not_a_traceback(self) -> None:
        (self.root / "crates").mkdir()
        (self.root / "crates" / "zenith-x").write_text("a file\n")
        code, out = self.cli("new", "crate", "zenith-x", "--summary", "x")
        self.assertEqual(code, 1)
        self.assertIn("crates/zenith-x already exists", out)


class Symlinks(Base):
    def setUp(self) -> None:
        super().setUp()
        self.outside = tempfile.TemporaryDirectory()
        self.addCleanup(self.outside.cleanup)

    def test_link_to_outside_the_repo(self) -> None:
        target = Path(self.outside.name) / "x"
        target.mkdir()
        (self.root / "packages").mkdir()
        (self.root / "packages" / "x").symlink_to(target)
        host = Path(self.outside.name) / "hostname"
        host.write_text("box\n")
        (self.root / "docs" / "host.md").symlink_to(host)
        self.clean()
        self.assertEqual(self.cli("map")[0], 0)
        self.assertIn(
            "packages/x is a symbolic link; a unit must be a real folder",
            docs.check_units(self.repo()),
        )
        code, lines = self.check()
        self.assertEqual(code, 1, lines)

    def test_link_inside_the_repo_is_not_a_second_unit(self) -> None:
        package(self.root, "b")
        (self.root / "packages" / "y").symlink_to("b")
        self.assertEqual([u.id for u in self.repo().units()], ["b", "zenith-dev"])
        self.assertTrue(
            any(
                "packages/y is a symbolic link" in p
                for p in docs.check_units(self.repo())
            )
        )


class NotUtf8(Base):
    def test_docs_that_are_not_utf8(self) -> None:
        self.clean()
        (self.root / "docs" / "MAP.md").write_bytes(b"# Map\ncaf\xe9\n")
        (self.root / "docs/DECISIONS/ADR-001-bin.md").write_bytes(b"\xff\xfe")
        self.assertEqual(self.cli("map")[0], 0)
        self.cli("index")
        code, lines = self.check()
        self.assertEqual(code, 1)
        text = "\n".join(lines)
        self.assertIn("docs/MAP.md is not UTF-8", text)
        self.assertIn("docs/DECISIONS/ADR-001-bin.md is not UTF-8", text)

    @unittest.skipIf(shutil.which("git") is None, "git is not installed")
    def test_file_name_that_is_not_utf8(self) -> None:
        self.clean()
        subprocess.run(["git", "init", "-q"], cwd=self.root, check=True)
        bad = os.fsencode(self.root / "packages") + b"/x\xff.js"
        (self.root / "packages").mkdir(exist_ok=True)
        with open(bad, "w") as f:
            f.write("export const x = 1;\n")
        self.assertEqual(self.cli("map")[0], 0)
        self.cli("index")
        code, lines = self.check()
        self.assertEqual(code, 1)
        self.assertIn("a file name is not UTF-8: packages/x\\xff.js", "\n".join(lines))


class TestSummary(unittest.TestCase):
    def test_failures_and_errors_add_up(self) -> None:
        out = "Ran 3 tests in 0.001s\n\nFAILED (failures=1, errors=1)\n"
        self.assertEqual(check.test_summary(out), "1 passed, 2 failed")
        out = "Ran 4 tests in 0.001s\n\nFAILED (errors=2, skipped=1)\n"
        self.assertEqual(check.test_summary(out), "2 passed, 2 failed")


class IndexWrite(Base):
    def test_no_half_written_index_when_markers_are_missing(self) -> None:
        (self.root / "INDEX.md").write_text("# Index\n")
        code, out = self.cli("index")
        self.assertEqual(code, 1)
        self.assertIn("needs the lines", out)
        self.assertFalse((self.root / "zenith.index.json").exists())


class DocRules(Base):
    def test_words_with_slashes_are_not_paths(self) -> None:
        (self.root / "docs" / "MAP.md").write_text(
            "# Map\n`application/json`, `km/h` and `I/O`.\n"
            "`docs/gone/` and `docs/nope.md` are missing.\n"
        )
        problems = docs.check_paths(self.repo())
        self.assertEqual(len(problems), 2, problems)

    def test_odd_adr_names_are_reported(self) -> None:
        d = self.root / "docs" / "DECISIONS"
        good = "# ADR-001: A\n\n### Status\n\naccepted\n\n## Context\n\n## Decision\n\n## Consequences\n"
        (d / "ADR-001-a.md").write_text(good)
        for name in ("adr-002-lower.md", "ADR_002.md", "002-x.md"):
            (d / name).write_text(good)
        found, problems = docs.decisions(self.repo())
        self.assertEqual(found[0]["status"], "accepted")
        self.assertEqual(len(problems), 3, problems)
        self.assertTrue(all("name must look like" in p for p in problems))


class SmallGaps(Base):
    def test_info_says_missing_manifest(self) -> None:
        (self.root / "packages" / "c").mkdir(parents=True)
        _, out = self.cli("info", "c")
        self.assertIn("manifest: missing", out)
        self.assertNotIn("None", out)

    def test_info_prints_the_whole_first_owns_paragraph(self) -> None:
        folder = self.root / "packages" / "c"
        folder.mkdir(parents=True)
        (folder / "README.md").write_text(
            "# c\n\n## What it owns\n\nThe store. It holds\nunits and undo.\n\n"
            "Not this.\n\n## Boundaries\n"
        )
        _, out = self.cli("info", "c")
        self.assertIn("owns:     The store. It holds\n", out)
        self.assertIn("units and undo.", out)
        self.assertNotIn("Not this.", out)

    def test_map_lists_the_creed_and_each_decision_once(self) -> None:
        d = self.root / "docs" / "DECISIONS"
        d.mkdir(parents=True, exist_ok=True)
        (d / "ADR-001-a.md").write_text(
            "# ADR-001: One rule file\n\n## Status\n\nAccepted (2026-11-24, Phase 0).\n\n"
            "## Context\n\n## Decision\n\n## Consequences\n"
        )
        _, out = self.cli("map")
        start = next(line for line in out.splitlines() if line.startswith("Start:"))
        self.assertIn("docs/CREED.md", start)
        self.assertIn("ADR-001 One rule file: accepted (2026-11-24, Phase 0)\n", out)

    @unittest.skipIf(shutil.which("git") is None, "git is not installed")
    def test_index_is_the_same_with_and_without_git(self) -> None:
        (self.root / ".gitignore").write_text("# notes\n/outputs/\n*.log\nnotes.md\n")
        (self.root / "docs" / "notes.md").write_text("# Notes\n")
        (self.root / "outputs").mkdir()
        (self.root / "outputs" / "a.md").write_text("# A\n")
        (self.root / "run.log").write_text("x\n")
        self.clean()
        without = self.repo().files()
        self.assertNotIn("docs/notes.md", without)
        self.assertNotIn("run.log", without)
        self.assertNotIn("outputs/a.md", without)
        subprocess.run(["git", "init", "-q"], cwd=self.root, check=True)
        self.assertEqual(self.repo().files(), without)
        self.assertEqual(index.stale(self.repo(), cli.commands()), [])

    def test_tokens_check_waits_for_its_script(self) -> None:
        checks = json.loads((self.root / REGISTRY_REL / "checks.json").read_text())
        tokens = next(c for c in checks["repo_checks"] if "tokens" in c["id"])
        self.assertEqual(tokens["when_exists"], "packages/zenith-ui/build/tokens.mjs")


if __name__ == "__main__":
    unittest.main()
