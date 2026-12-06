"""Tests for zenith-dev release packaging and forbidden-string audits."""

from __future__ import annotations

import json
import shutil
import subprocess
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path

from zenith_dev import cli
from zenith_dev.repo import Repo

REGISTRY_DIR = Path(__file__).resolve().parents[1] / "registry"


class ReleaseTest(unittest.TestCase):
    def make_repo(self, root: Path, version: str = "0.1.0") -> Repo:
        shutil.copytree(REGISTRY_DIR, root / "tools" / "zenith-dev" / "registry")
        (root / "Cargo.toml").write_text(
            f'[workspace]\nmembers = ["crates/*"]\n[workspace.package]\nversion = "{version}"\nlicense = "GPL-3.0-only"\n',
            encoding="utf-8",
        )
        for pkg in ["zenith-ui", "zenith-apps", "zenith-shell"]:
            d = root / "packages" / pkg
            (d / "src").mkdir(parents=True)
            (d / "package.json").write_text(
                json.dumps({"name": pkg, "version": version}), encoding="utf-8"
            )
            (d / "README.md").write_text(f"# {pkg}\n", encoding="utf-8")
        for sub in ["dist", "fonts", "tokens"]:
            (root / "packages" / "zenith-ui" / sub).mkdir(parents=True)
            (root / "packages" / "zenith-ui" / sub / "a.txt").write_text(
                "ok\n", encoding="utf-8"
            )
        walls = root / "packages" / "zenith-ui" / "showcase" / "walls"
        walls.mkdir(parents=True)
        (walls / "day.jpg").write_bytes(b"JPEG")
        for f in ["index.html", "manifest.webmanifest", "icon.svg"]:
            (root / "packages" / "zenith-shell" / f).write_text(
                "ok\n", encoding="utf-8"
            )
        (root / "tools" / "zenith-dev" / "pyproject.toml").write_text(
            f'[project]\nname = "zenith-dev"\nversion = "{version}"\n',
            encoding="utf-8",
        )
        (root / "crates" / "zenithd" / "registry").mkdir(parents=True)
        (root / "crates" / "zenithd" / "registry" / "faces.json").write_text(
            "{}\n", encoding="utf-8"
        )
        (root / "docs").mkdir(parents=True)
        (root / "docs" / "CREED.md").write_text("# Creed\n", encoding="utf-8")
        (root / "docs" / "RELEASE-NOTES.md").write_text("# Notes\n", encoding="utf-8")
        (root / "README.md").write_text("# Zenith\n", encoding="utf-8")
        (root / "LICENSE").write_text(
            "GNU GENERAL PUBLIC LICENSE\nVersion 3, 29 June 2007\n", encoding="utf-8"
        )
        (root / "THIRD-PARTY-NOTICES.txt").write_text("Notices\n", encoding="utf-8")
        (root / "bin").mkdir(parents=True)
        (root / "bin" / "zenith").write_text("#!/bin/sh\n", encoding="utf-8")
        return Repo(root)

    def test_packs_linux_and_windows_and_writes_manifest(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "repo"
            self.make_repo(root)
            bins = Path(tmp) / "bins"
            bins.mkdir()
            for name in [
                "zenith-host",
                "zenithd",
                "zenith-host.exe",
                "zenithd.exe",
                "WebView2Loader.dll",
            ]:
                (bins / name).write_bytes(b"ELF_CLEAN_BINARY")
            out = Path(tmp) / "out"
            rc1 = cli.main(
                [
                    "--root",
                    str(root),
                    "release",
                    "--target",
                    "linux-x86_64",
                    "--bin-dir",
                    str(bins),
                    "--out",
                    str(out),
                ]
            )
            rc2 = cli.main(
                [
                    "--root",
                    str(root),
                    "release",
                    "--target",
                    "windows-x86_64",
                    "--bin-dir",
                    str(bins),
                    "--out",
                    str(out),
                ]
            )
            self.assertEqual(rc1, 0)
            self.assertEqual(rc2, 0)
            tar_path = out / "zenith-0.1.0-linux-x86_64.tar.gz"
            zip_path = out / "zenith-0.1.0-windows-x86_64.zip"
            self.assertTrue(tar_path.is_file())
            self.assertTrue(zip_path.is_file())
            with tarfile.open(tar_path) as tf:
                names = tf.getnames()
                self.assertIn("zenith-0.1.0-linux-x86_64/LICENSE", names)
                self.assertIn("zenith-0.1.0-linux-x86_64/bin/zenithd", names)
                self.assertIn("zenith-0.1.0-linux-x86_64/bin/zenith-host", names)
                self.assertIn(
                    "zenith-0.1.0-linux-x86_64/packages/zenith-ui/showcase/walls/day.jpg",
                    names,
                )
                for member in tf.getmembers():
                    self.assertEqual(member.uid, 0)
                    self.assertEqual(member.uname, "root")
            with zipfile.ZipFile(zip_path) as zf:
                znames = zf.namelist()
                self.assertIn("Zenith/LICENSE", znames)
                self.assertIn("Zenith/zenith.exe", znames)
                self.assertIn("Zenith/zenithd.exe", znames)
                self.assertNotIn("Zenith/zenith-host.exe", znames)
                self.assertIn(
                    "Zenith/packages/zenith-ui/showcase/walls/day.jpg", znames
                )
            manifest = json.loads((out / "release-manifest.json").read_text("utf-8"))
            self.assertEqual(manifest["version"], "0.1.0")
            self.assertEqual(manifest["license"], "GPL-3.0-only")
            self.assertEqual(len(manifest["files"]), 2)
            sums = (out / "SHA256SUMS").read_text("utf-8")
            self.assertIn("zenith-0.1.0-linux-x86_64.tar.gz", sums)
            self.assertIn("zenith-0.1.0-windows-x86_64.zip", sums)

    def test_refuses_dirty_binary_or_version_mismatch(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "repo"
            self.make_repo(root)
            bins = Path(tmp) / "bins"
            bins.mkdir()
            (bins / "zenith-host").write_bytes(
                f"leaked {Path.home()}/Zenith/crates".encode()
            )
            (bins / "zenithd").write_bytes(b"clean")
            rc = cli.main(
                [
                    "--root",
                    str(root),
                    "release",
                    "--target",
                    "linux-x86_64",
                    "--bin-dir",
                    str(bins),
                    "--out",
                    str(Path(tmp) / "out"),
                ]
            )
            self.assertEqual(rc, 1)

            (bins / "zenith-host").write_bytes(b"clean")
            (root / "packages" / "zenith-ui" / "package.json").write_text(
                '{"name":"zenith-ui","version":"0.0.9"}', encoding="utf-8"
            )
            rc2 = cli.main(
                [
                    "--root",
                    str(root),
                    "release",
                    "--target",
                    "linux-x86_64",
                    "--bin-dir",
                    str(bins),
                    "--out",
                    str(Path(tmp) / "out2"),
                ]
            )
            self.assertEqual(rc2, 1)

    def test_audit_repo_checks_untracked_files_and_history(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "repo"
            self.make_repo(root)
            subprocess.run(["git", "-C", str(root), "init", "-q"], check=True)
            self.assertEqual(
                cli.main(["--root", str(root), "release", "--audit-repo"]), 0
            )
            leak = root / "notes.txt"
            leak.write_text(
                "C:" + "\\Users\\" + "RealPerson\\Secrets", encoding="utf-8"
            )
            self.assertEqual(
                cli.main(["--root", str(root), "release", "--audit-repo"]), 1
            )
            leak.unlink()
            self.assertEqual(
                cli.main(["--root", str(root), "release", "--audit-repo"]), 0
            )
            subprocess.run(
                [
                    "git",
                    "-C",
                    str(root),
                    "-c",
                    "user.name=Alice",
                    "-c",
                    "user.email=alice@" + "outlook.com",
                    "commit",
                    "--allow-empty",
                    "-q",
                    "-m",
                    "init",
                ],
                check=True,
            )
            self.assertEqual(
                cli.main(["--root", str(root), "release", "--audit-repo"]), 1
            )


if __name__ == "__main__":
    unittest.main()
