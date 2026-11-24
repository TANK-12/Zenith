"""Tests for the Phase 0 additions: Rust crates, the Rust import scan, the
Rust and JavaScript checks, when_exists, check's summary line and --fix,
unit tests run inside their folder (node and cargo), and the status command.

Like test_zenith_dev.py, every test builds a throwaway repo in a temp folder
with a copy of the real registries.
"""

from __future__ import annotations

import io
import json
import shutil
import subprocess
import sys
import unittest
from contextlib import redirect_stdout
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

from test_zenith_dev import TempRepo, package, readme
from zenith_dev import check, cli, docs, graph, status
from zenith_dev.repo import REGISTRY_REL

PY = sys.executable


def crate(
    root: Path,
    name: str,
    uses: list[str] | None = None,
    files: dict[str, str] | None = None,
    description: str = '"a crate"',
) -> Path:
    folder = root / "crates" / name
    (folder / "src").mkdir(parents=True)
    (folder / "Cargo.toml").write_text(
        f'[package]\nname = "{name}"\nversion = "0.0.0"\nedition = "2021"\n'
        f"description = {description}\n\n[package.metadata.zenith]\n"
        f'entry = ["src/lib.rs"]\ntests = ["cargo", "test", "-q"]\nuses = {json.dumps(uses or [])}\n'
    )
    (folder / "README.md").write_text(readme(name))
    (folder / "src" / "lib.rs").write_text("")
    for rel, text in (files or {}).items():
        (folder / rel).parent.mkdir(parents=True, exist_ok=True)
        (folder / rel).write_text(text)
    return folder


def run_cli(*args: str) -> tuple[int, str]:
    out = io.StringIO()
    with redirect_stdout(out):
        code = cli.main(list(args))
    return code, out.getvalue()


class Crates(TempRepo):
    def test_crate_manifest_is_read_from_cargo_metadata(self) -> None:
        crate(self.root, "zenith-core", files={"src/lib.rs": "pub fn f() {}\n"})
        unit = self.repo().unit("zenith-core")
        assert unit is not None
        self.assertEqual(unit.kind, "crate")
        self.assertEqual(unit.manifest, "Cargo.toml")
        self.assertEqual(unit.summary, "a crate")
        self.assertEqual(unit.entry, ["src/lib.rs"])
        self.assertEqual(unit.tests, ["cargo", "test", "-q"])
        self.assertEqual(docs.check_units(self.repo()), [])

    def test_root_workspace_cargo_toml_is_not_a_unit(self) -> None:
        (self.root / "Cargo.toml").write_text(
            '[workspace]\nmembers = ["crates/*"]\nresolver = "2"\n\n'
            '[workspace.package]\ndescription = "from the workspace"\n'
        )
        crate(self.root, "zenith-core", description="{ workspace = true }")
        repo = self.repo()
        self.assertEqual([u.id for u in repo.units()], ["zenith-core", "zenith-dev"])
        self.assertIsNone(repo.unit_of("Cargo.toml"))
        unit = repo.unit("zenith-core")
        assert unit is not None
        self.assertEqual(unit.summary, "from the workspace")
        self.assertEqual(docs.check_units(repo), [])
        self.assertEqual(graph.build(repo)["problems"], [])

    def test_inherited_summary_without_workspace_is_a_problem(self) -> None:
        crate(self.root, "zenith-core", description="{ workspace = true }")
        problems = docs.check_units(self.repo())
        self.assertTrue(any("no summary" in p for p in problems), problems)

    def test_cargo_toml_wins_over_package_json_in_a_crate(self) -> None:
        folder = crate(self.root, "zenith-web")
        (folder / "package.json").write_text('{"name": "x", "description": "js"}')
        unit = self.repo().unit("zenith-web")
        assert unit is not None
        self.assertEqual(unit.manifest, "Cargo.toml")

    def test_new_crate_writes_cargo_toml_lib_and_readme(self) -> None:
        code, out = run_cli(
            "--root",
            str(self.root),
            "new",
            "crate",
            "zenith-thing",
            "--summary",
            'A "quoted" thing',
        )
        self.assertEqual(code, 0)
        self.assertIn('add "crates/zenith-thing"', out)
        folder = self.root / "crates" / "zenith-thing"
        for rel in ("Cargo.toml", "src/lib.rs", "README.md"):
            self.assertTrue((folder / rel).is_file(), rel)
        cargo = (folder / "Cargo.toml").read_text()
        self.assertIn('edition = "2021"', cargo)
        self.assertNotIn("[dependencies]", cargo)
        unit = self.repo().unit("zenith-thing")
        assert unit is not None
        self.assertEqual(unit.summary, 'A "quoted" thing')
        self.assertEqual(unit.tests, ["cargo", "test", "-q"])
        self.assertEqual(docs.check_units(self.repo()), [])
        if shutil.which("rustfmt"):
            lib = str(folder / "src" / "lib.rs")
            fmt = ["rustfmt", "--check", "--edition", "2021", lib]
            self.assertEqual(subprocess.run(fmt, check=False).returncode, 0)


class RustImports(TempRepo):
    def test_undeclared_rust_use_fails_graph(self) -> None:
        crate(self.root, "zenith-base", files={"src/lib.rs": "pub fn go() {}\n"})
        crate(
            self.root,
            "zenith-top",
            files={"src/lib.rs": "use zenith_base::go;\npub fn f() { go() }\n"},
        )
        problems = graph.build(self.repo())["problems"]
        self.assertEqual(len(problems), 1, problems)
        self.assertIn("'zenith_base' from zenith-base", problems[0])

    def test_path_form_is_scanned_too(self) -> None:
        crate(self.root, "zenith-base")
        crate(
            self.root,
            "zenith-top",
            files={"src/lib.rs": "fn f() { zenith_base::go() }\n"},
        )
        problems = graph.build(self.repo())["problems"]
        self.assertTrue(
            any("does not list it in uses" in p for p in problems), problems
        )

    def test_declared_use_own_name_and_local_modules_are_fine(self) -> None:
        crate(self.root, "zenith-base")
        crate(
            self.root,
            "zenith-top",
            uses=["zenith-base"],
            files={
                "src/lib.rs": "pub use zenith_base as base;\nfn f() { crate::zenith_base::x() }\n",
                "tests/it.rs": "use zenith_top::f;\n",
            },
        )
        g = graph.build(self.repo())
        self.assertEqual(g["problems"], [])
        self.assertEqual(g["units"]["zenith-top"]["uses"], ["zenith-base"])

    def test_packages_and_tools_may_not_use_crates(self) -> None:
        crate(self.root, "zenith-core")
        package(self.root, "ui", uses=["zenith-core"])
        problems = graph.build(self.repo())["problems"]
        self.assertTrue(
            any("ui (package) uses zenith-core (crate)" in p for p in problems),
            problems,
        )

    def test_crates_may_not_use_packages(self) -> None:
        package(self.root, "ui")
        crate(self.root, "zenith-core", uses=["ui"])
        problems = graph.build(self.repo())["problems"]
        self.assertTrue(
            any("zenith-core (crate) uses ui (package)" in p for p in problems),
            problems,
        )


class Checks(TempRepo):
    def use_checks(self, file_checks: list[dict], repo_checks: list[dict]) -> None:
        path = self.root / REGISTRY_REL / "checks.json"
        path.write_text(
            json.dumps({"file_checks": file_checks, "repo_checks": repo_checks})
        )

    def make_clean(self) -> None:
        status_file = {
            "project": "zenith",
            "updated": "2026-11-24",
            "current_phase": "0",
            "phases": [{"id": "0", "items": []}],
        }
        (self.root / "docs" / "STATUS.json").write_text(json.dumps(status_file))
        with redirect_stdout(io.StringIO()):
            cli.main(["--root", str(self.root), "index"])

    def run_check(self, *extra: str) -> tuple[int, list[str]]:
        lines: list[str] = []
        code = check.run_all(
            self.repo(),
            None,
            "--tests" in extra,
            "--fix" in extra,
            cli.commands(),
            lines.append,
        )
        return code, lines

    def test_real_registry_has_the_rust_and_js_checks(self) -> None:
        reg = json.loads((self.root / REGISTRY_REL / "checks.json").read_text())
        files = {c["id"]: c for c in reg["file_checks"]}
        self.assertEqual(
            files["rustfmt"]["cmd"][:4], ["rustfmt", "--check", "--edition", "2021"]
        )
        self.assertEqual(files["rustfmt"]["fix"][:3], ["rustfmt", "--edition", "2021"])
        self.assertEqual(files["deno lint"]["match"], ["*.js", "*.mjs"])
        self.assertIn("--check", files["deno fmt"]["cmd"])
        self.assertEqual(files["deno fmt"]["fix"][:2], ["deno", "fmt"])
        self.assertIn("js syntax", files)
        repo_checks = {c["id"]: c for c in reg["repo_checks"]}
        self.assertEqual(repo_checks["cargo clippy"]["when_exists"], "Cargo.toml")
        self.assertIn("zenith-ui tokens css is fresh", repo_checks)

    def test_when_exists_skips_until_the_path_exists(self) -> None:
        spec = {
            "id": "needs cargo",
            "cmd": [PY, "-c", "raise SystemExit(3)"],
            "when_exists": "Cargo.toml",
        }
        result = check.repo_check(self.repo(), spec, None, False)
        self.assertIsNone(result.ok)
        self.assertIn("Cargo.toml does not exist yet", result.note)
        (self.root / "Cargo.toml").write_text("[workspace]\n")
        result = check.repo_check(self.repo(), spec, None, False)
        self.assertIs(result.ok, False)

    def test_clean_repo_says_zero_problems(self) -> None:
        self.use_checks([], [{"id": "fine", "cmd": [PY, "-c", "pass"]}])
        self.make_clean()
        code, lines = self.run_check()
        self.assertEqual(code, 0, lines)
        self.assertTrue(lines[-1].startswith("check: 0 problems"), lines[-1])

    def test_problems_are_grouped_and_counted(self) -> None:
        self.use_checks(
            [
                {
                    "id": "no todo",
                    "match": ["*.txt"],
                    "cmd": [PY, "-c", FAIL_ON_TODO, "{file}"],
                }
            ],
            [
                {
                    "id": "broken",
                    "cmd": [PY, "-c", "print('it broke'); raise SystemExit(1)"],
                }
            ],
        )
        self.make_clean()
        package(
            self.root,
            "alpha",
            files={"a.txt": "todo\n", "b.txt": "todo\n", "c.txt": "fine\n"},
        )
        with redirect_stdout(io.StringIO()):
            cli.main(["--root", str(self.root), "index"])
        code, lines = self.run_check()
        self.assertEqual(code, 1)
        self.assertEqual(lines[-1], "check: 3 problems in 2 checks (8 fine, 0 skipped)")
        at = lines.index("fail  no todo (3 files; 2 problems)")
        self.assertEqual(lines[at + 1], "      packages/alpha/a.txt:")
        self.assertIn("      it broke", lines)

    def test_fix_runs_the_fix_command_first(self) -> None:
        self.use_checks(
            [
                {
                    "id": "no todo",
                    "match": ["*.txt"],
                    "cmd": [PY, "-c", FAIL_ON_TODO, "{file}"],
                    "fix": [PY, "-c", FIX_TODO, "{files}"],
                }
            ],
            [],
        )
        package(self.root, "alpha", files={"a.txt": "todo\n", "b.txt": "todo\n"})
        self.make_clean()
        self.assertEqual(self.run_check()[0], 1)
        code, lines = self.run_check("--fix")
        self.assertEqual(code, 0, lines)
        self.assertEqual((self.root / "packages/alpha/a.txt").read_text(), "done\n")

    def test_summary_parses_cargo_node_and_unittest(self) -> None:
        cargo = "test result: ok. 3 passed; 0 failed; 0 ignored\ntest result: ok. 1 passed; 1 failed;"
        self.assertEqual(check.test_summary(cargo), "4 passed, 1 failed")
        self.assertEqual(
            check.test_summary("ℹ tests 2\nℹ pass 2\nℹ fail 0\n"), "2 passed, 0 failed"
        )
        self.assertEqual(
            check.test_summary("Ran 5 tests in 0.1s\n\nOK"), "5 passed, 0 failed"
        )

    @unittest.skipUnless(
        shutil.which("deno") and shutil.which("rustfmt"), "needs deno and rustfmt"
    )
    def test_real_formatters_fail_then_fix(self) -> None:
        package(self.root, "ui", files={"src/a.mjs": "export const a = 'x'\n"})
        crate(self.root, "zenith-core", files={"src/lib.rs": "pub fn f( )->u8{1}\n"})
        self.make_clean()
        code, lines = self.run_check()
        self.assertEqual(code, 1)
        self.assertIn("fail  rustfmt (1 file; 1 problem)", lines)
        self.assertIn("fail  deno fmt (1 file; 1 problem)", lines)
        self.assertIn("ok    deno lint (1 file)", lines)
        code, lines = self.run_check("--fix")
        self.assertIn("ok    rustfmt (1 file)", lines)
        self.assertIn("ok    deno fmt (1 file)", lines)
        self.assertEqual(
            (self.root / "packages/ui/src/a.mjs").read_text(), 'export const a = "x";\n'
        )


FAIL_ON_TODO = "import sys; raise SystemExit('todo' in open(sys.argv[1]).read())"
FIX_TODO = "import sys\nfor f in sys.argv[1:]: open(f, 'w').write('done\\n')"


class UnitTests(TempRepo):
    def node_package(self, name: str, body: str) -> None:
        folder = package(self.root, name, files={"tests/a.test.mjs": body})
        man = json.loads((folder / "package.json").read_text())
        man["zenith"]["tests"] = ["node", "--test"]
        (folder / "package.json").write_text(json.dumps(man))

    @unittest.skipUnless(shutil.which("node"), "node is not installed")
    def test_node_test_runs_in_the_unit_folder(self) -> None:
        ok = "import test from 'node:test';\nimport { readFileSync } from 'node:fs';\n"
        ok += "test('cwd', () => { JSON.parse(readFileSync('package.json', 'utf8')); });\n"
        self.node_package("good", ok)
        bad = "import test from 'node:test';\ntest('no', () => { throw new Error('nope'); });\n"
        self.node_package("bad", bad)
        results = {r.name: r for r in check.unit_tests(self.repo(), None)}
        self.assertIs(results["tests: good"].ok, True)
        self.assertEqual(results["tests: good"].note, "1 passed, 0 failed")
        self.assertIs(results["tests: bad"].ok, False)
        self.assertEqual(results["tests: bad"].note, "0 passed, 1 failed")

    @unittest.skipUnless(shutil.which("cargo"), "cargo is not installed")
    def test_cargo_test_runs_in_the_crate_folder(self) -> None:
        code, _ = run_cli(
            "--root", str(self.root), "new", "crate", "zenith-tiny", "--summary", "Tiny"
        )
        self.assertEqual(code, 0)
        results = check.unit_tests(self.repo(), ["crates/zenith-tiny/src/lib.rs"])
        self.assertEqual([r.name for r in results], ["tests: zenith-tiny"])
        self.assertIs(results[0].ok, True, results[0].lines)
        self.assertEqual(results[0].note, "1 passed, 0 failed")


class Status(TempRepo):
    def write_status(self) -> None:
        items = [
            {"what": "dev tools", "state": "verified", "evidence": "tests pass"},
            {"what": "undo store", "state": "reasoned"},
            {"what": "ui shell", "state": "planned"},
            {"what": "tokens", "state": "planned"},
            {"what": "window host", "state": "waiting"},
        ]
        data = {
            "project": "zenith",
            "updated": "2026-11-24",
            "current_phase": "0",
            "waiting_on": ["the Halo drive"],
            "phases": [
                {"id": "0", "name": "Seed", "state": "in progress", "items": items}
            ],
        }
        (self.root / "docs" / "STATUS.json").write_text(json.dumps(data))

    def test_status_text_lists_items_and_counts(self) -> None:
        self.write_status()
        code, out = run_cli("--root", str(self.root), "status")
        self.assertEqual(code, 0)
        lines = out.splitlines()
        self.assertEqual(lines[0], "Status lives in docs/STATUS.json")
        self.assertEqual(lines[1], "Phase 0: Seed, in progress (updated 2026-11-24)")
        self.assertIn("  reasoned  undo store", lines)
        self.assertIn("waiting on: the Halo drive", lines)
        self.assertEqual(lines[-1], "1 verified, 1 reasoned, 2 planned; also 1 waiting")

    def test_status_json(self) -> None:
        self.write_status()
        code, out = run_cli("--root", str(self.root), "status", "--json")
        self.assertEqual(code, 0)
        data = json.loads(out)
        self.assertEqual(data["path"], "docs/STATUS.json")
        self.assertEqual(data["phase"], "0")
        self.assertEqual(
            data["counts"], {"verified": 1, "reasoned": 1, "planned": 2, "waiting": 1}
        )
        self.assertEqual(len(data["items"]), 5)

    def test_missing_status_says_where_it_should_be(self) -> None:
        code, out = run_cli("--root", str(self.root), "status")
        self.assertEqual(code, 1)
        self.assertIn("problem: docs/STATUS.json does not exist yet", out)
        self.assertEqual(status.read(self.repo())["path"], "docs/STATUS.json")


if __name__ == "__main__":
    unittest.main()
