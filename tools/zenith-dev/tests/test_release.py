"""Tests for zenith-dev release packaging, binary/manifest gates and audits."""

from __future__ import annotations

import json
import shutil
import struct
import subprocess
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path

from zenith_dev import cli
from zenith_dev.repo import Repo

REGISTRY_DIR = Path(__file__).resolve().parents[1] / "registry"
UPDATES_REG = (
    Path(__file__).resolve().parents[3]
    / "crates"
    / "zenithd"
    / "registry"
    / "updates.json"
)


def make_linux_elf_x86_64(stdout_line: str, extra: bytes = b"") -> bytes:
    """Build a minimal runnable Linux x86-64 static ELF printing stdout_line."""
    msg = stdout_line.encode("utf-8")
    vaddr = 0x400000
    ehdr_size = 64
    phdr_size = 56
    code_off = ehdr_size + phdr_size
    # mov eax, 1 (write); mov edi, 1 (stdout); mov rsi, msg_vaddr; mov edx, len; syscall
    # mov eax, 60 (exit); xor edi, edi; syscall
    code = bytearray()
    code += b"\xb8\x01\x00\x00\x00"  # mov eax, 1
    code += b"\xbf\x01\x00\x00\x00"  # mov edi, 1
    # placeholder for movabs rsi, imm64 (10 bytes)
    rsi_pos = len(code) + 2
    code += b"\x48\xbe" + b"\x00" * 8
    code += b"\xba" + struct.pack("<I", len(msg))  # mov edx, len
    code += b"\x0f\x05"  # syscall
    code += b"\xb8\x3c\x00\x00\x00"  # mov eax, 60
    code += b"\x31\xff"  # xor edi, edi
    code += b"\x0f\x05"  # syscall
    msg_off = code_off + len(code)
    struct.pack_into("<Q", code, rsi_pos, vaddr + msg_off)
    body = bytes(code) + msg + extra
    total = code_off + len(body)
    ehdr = struct.pack(
        "<4sBBBBB7sHHIQQQIHHHHHH",
        b"\x7fELF",
        2,  # ELFCLASS64
        1,  # ELFDATA2LSB
        1,  # EV_CURRENT
        0,  # ELFOSABI_NONE
        0,
        b"\x00" * 7,
        2,  # ET_EXEC
        0x3E,  # EM_X86_64
        1,  # EV_CURRENT
        vaddr + code_off,
        ehdr_size,
        0,
        0,
        ehdr_size,
        phdr_size,
        1,
        0,
        0,
        0,
    )
    phdr = struct.pack(
        "<IIQQQQQQ",
        1,  # PT_LOAD
        5,  # PF_R | PF_X
        0,
        vaddr,
        vaddr,
        total,
        total,
        0x1000,
    )
    return ehdr + phdr + body


def make_windows_pe_x86_64(extra: bytes = b"") -> bytes:
    """Build a structurally valid minimal Windows PE64 (x86_64) binary."""
    dos = bytearray(0x80)
    dos[0:2] = b"MZ"
    struct.pack_into("<I", dos, 0x3C, 0x80)
    pe_sig = b"PE\x00\x00"
    coff = struct.pack(
        "<HHIIIHH",
        0x8664,  # IMAGE_FILE_MACHINE_AMD64
        1,  # NumberOfSections
        0,
        0,
        0,
        0xF0,  # SizeOfOptionalHeader (PE32+)
        0x0022,  # EXECUTABLE_IMAGE | LARGE_ADDRESS_AWARE
    )
    opt = bytearray(0xF0)
    struct.pack_into("<H", opt, 0, 0x020B)  # PE32+ magic
    raw_ptr = 0x80 + 4 + len(coff) + len(opt) + 40
    sec_data = b"\x90" * 64 + extra
    section = struct.pack(
        "<8sIIIIIIHHI",
        b".text\x00\x00\x00",
        len(sec_data),
        0x1000,
        len(sec_data),
        raw_ptr,
        0,
        0,
        0,
        0,
        0x60000020,
    )
    return bytes(dos) + pe_sig + coff + bytes(opt) + section + sec_data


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
        (root / "packages" / "zenith-shell" / "src" / "logic").mkdir(parents=True)
        (root / "packages" / "zenith-shell" / "src" / "updates.js").write_text(
            "export function openUpdates() {}\n", encoding="utf-8"
        )
        (
            root / "packages" / "zenith-shell" / "src" / "logic" / "updates.js"
        ).write_text("export const state = {};\n", encoding="utf-8")
        (root / "tools" / "zenith-dev" / "pyproject.toml").write_text(
            f'[project]\nname = "zenith-dev"\nversion = "{version}"\n',
            encoding="utf-8",
        )
        reg = root / "crates" / "zenithd" / "registry"
        reg.mkdir(parents=True)
        (reg / "faces.json").write_text("{}\n", encoding="utf-8")
        shutil.copy2(UPDATES_REG, reg / "updates.json")
        (reg / "actions.json").write_text(
            json.dumps(
                {
                    "actions": [
                        {"id": "updates", "title": "Updates", "local_only": True},
                        {"id": "changes", "title": "Changes"},
                    ]
                }
            )
            + "\n",
            encoding="utf-8",
        )
        (reg / "careful.json").write_text(
            json.dumps(
                {
                    "routes": [
                        "/api/updates/apply",
                        "/api/updates/rollback",
                    ]
                }
            )
            + "\n",
            encoding="utf-8",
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

    def make_bins(self, bins: Path, version: str = "0.1.0") -> None:
        bins.mkdir(parents=True, exist_ok=True)
        (bins / "zenith-host").write_bytes(
            make_linux_elf_x86_64(f"zenith-host {version}\n")
        )
        (bins / "zenithd").write_bytes(make_linux_elf_x86_64(f"zenithd {version}\n"))
        for win in ["zenith-host.exe", "zenithd.exe", "WebView2Loader.dll"]:
            (bins / win).write_bytes(make_windows_pe_x86_64())

    def test_packs_linux_and_windows_writes_provenance_and_verifies(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "repo"
            self.make_repo(root)
            bins = Path(tmp) / "bins"
            self.make_bins(bins)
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
                self.assertIn("zenith-0.1.0-linux-x86_64/zenith-release.json", names)
                fh = tf.extractfile("zenith-0.1.0-linux-x86_64/zenith-release.json")
                assert fh is not None
                prov = json.loads(fh.read().decode("utf-8"))
                self.assertEqual(prov["target"], "linux-x86_64")
                self.assertEqual(prov["visibility"], "public")
                self.assertEqual(len(prov["binaries"]["zenithd"]), 64)
                for member in tf.getmembers():
                    self.assertEqual(member.uid, 0)
                    self.assertEqual(member.uname, "root")
            with zipfile.ZipFile(zip_path) as zf:
                znames = zf.namelist()
                self.assertIn("Zenith/LICENSE", znames)
                self.assertIn("Zenith/zenith.exe", znames)
                self.assertIn("Zenith/zenithd.exe", znames)
                self.assertIn("Zenith/zenith-release.json", znames)
                self.assertNotIn("Zenith/zenith-host.exe", znames)
            manifest = json.loads((out / "release-manifest.json").read_text("utf-8"))
            self.assertEqual(manifest["version"], "0.1.0")
            self.assertEqual(manifest["license"], "GPL-3.0-only")
            self.assertEqual(len(manifest["files"]), 2)
            sums = (out / "SHA256SUMS").read_text("utf-8")
            self.assertIn("zenith-0.1.0-linux-x86_64.tar.gz", sums)
            self.assertIn("zenith-0.1.0-windows-x86_64.zip", sums)
            self.assertEqual(
                cli.main(["--root", str(root), "release", "--verify-dir", str(out)]), 0
            )

    def test_refuses_truncated_wrong_os_wrong_version_and_mixed_manifest(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "repo"
            self.make_repo(root)
            out = Path(tmp) / "out"

            # 1. Truncated 128-byte Linux ELF rejected.
            bins_trunc = Path(tmp) / "bins_trunc"
            self.make_bins(bins_trunc)
            (bins_trunc / "zenith-host").write_bytes(
                (bins_trunc / "zenith-host").read_bytes()[:128]
            )
            self.assertEqual(
                cli.main(
                    [
                        "--root",
                        str(root),
                        "release",
                        "--target",
                        "linux-x86_64",
                        "--bin-dir",
                        str(bins_trunc),
                        "--out",
                        str(out),
                    ]
                ),
                1,
            )

            # 2. Windows PE renamed zenithd rejected for Linux target.
            bins_pe = Path(tmp) / "bins_pe"
            self.make_bins(bins_pe)
            (bins_pe / "zenithd").write_bytes(make_windows_pe_x86_64())
            self.assertEqual(
                cli.main(
                    [
                        "--root",
                        str(root),
                        "release",
                        "--target",
                        "linux-x86_64",
                        "--bin-dir",
                        str(bins_pe),
                        "--out",
                        str(out),
                    ]
                ),
                1,
            )

            # 3. Real ELF reporting wrong --version (0.0.0 vs 0.1.0) rejected.
            bins_old = Path(tmp) / "bins_old"
            self.make_bins(bins_old)
            (bins_old / "zenithd").write_bytes(make_linux_elf_x86_64("zenithd 0.0.0\n"))
            self.assertEqual(
                cli.main(
                    [
                        "--root",
                        str(root),
                        "release",
                        "--target",
                        "linux-x86_64",
                        "--bin-dir",
                        str(bins_old),
                        "--out",
                        str(out),
                    ]
                ),
                1,
            )

            # 4. Existing 0.0.0 manifest in output folder refused when packing 0.1.0.
            bins_ok = Path(tmp) / "bins_ok"
            self.make_bins(bins_ok)
            out_mixed = Path(tmp) / "out_mixed"
            out_mixed.mkdir()
            (out_mixed / "release-manifest.json").write_text(
                json.dumps(
                    {
                        "project": "Zenith",
                        "version": "0.0.0",
                        "files": [
                            {
                                "target": "linux-x86_64",
                                "os": "linux",
                                "arch": "x86_64",
                                "name": "zenith-0.0.0-linux-x86_64.tar.gz",
                                "size_bytes": 100,
                                "sha256": "a" * 64,
                            }
                        ],
                    }
                ),
                encoding="utf-8",
            )
            self.assertEqual(
                cli.main(
                    [
                        "--root",
                        str(root),
                        "release",
                        "--target",
                        "linux-x86_64",
                        "--bin-dir",
                        str(bins_ok),
                        "--out",
                        str(out_mixed),
                    ]
                ),
                1,
            )

            # 5. Verify-dir rejects missing archives, bool size_bytes, bad asset_url/url,
            #    duplicate target, truncated DMG without koly, ELF ET_REL and PE DLL as .exe.
            out_good = Path(tmp) / "out_good"
            self.assertEqual(
                cli.main(
                    [
                        "--root",
                        str(root),
                        "release",
                        "--target",
                        "linux-x86_64",
                        "--bin-dir",
                        str(bins_ok),
                        "--out",
                        str(out_good),
                    ]
                ),
                0,
            )
            tar_good = out_good / "zenith-0.1.0-linux-x86_64.tar.gz"
            saved_tar = tar_good.read_bytes()
            # Deleting archive must fail --verify-dir (cannot pass with 0 verified files).
            tar_good.unlink()
            self.assertEqual(
                cli.main(
                    ["--root", str(root), "release", "--verify-dir", str(out_good)]
                ),
                1,
            )
            tar_good.write_bytes(saved_tar)
            self.assertEqual(
                cli.main(
                    ["--root", str(root), "release", "--verify-dir", str(out_good)]
                ),
                0,
            )

            # Boolean size_bytes or missing asset_url in public manifest rejected.
            doc = json.loads((out_good / "release-manifest.json").read_text("utf-8"))
            bad_bool = json.loads(json.dumps(doc))
            bad_bool["files"][0]["size_bytes"] = True
            (out_good / "bad-bool.json").write_text(
                json.dumps(bad_bool), encoding="utf-8"
            )
            self.assertEqual(
                cli.main(
                    [
                        "--root",
                        str(root),
                        "release",
                        "--verify-manifest",
                        str(out_good / "bad-bool.json"),
                    ]
                ),
                1,
            )
            bad_url = json.loads(json.dumps(doc))
            bad_url["files"][0]["url"] = "https://evil.example/zenith.tar.gz"
            (out_good / "bad-url.json").write_text(
                json.dumps(bad_url), encoding="utf-8"
            )
            self.assertEqual(
                cli.main(
                    [
                        "--root",
                        str(root),
                        "release",
                        "--verify-manifest",
                        str(out_good / "bad-url.json"),
                    ]
                ),
                1,
            )

            # Backslash traversal and duplicate zip entries rejected by verify_archive.
            from zenith_dev import release as rel_mod

            spec = Repo(root).registry("release")
            bad_zip = out_good / "bad-bs.zip"
            with zipfile.ZipFile(bad_zip, "w") as zf:
                zf.writestr("Zenith/foo\\..\\evil.exe", b"x")
            self.assertTrue(
                rel_mod.verify_archive(
                    bad_zip,
                    expected_version="0.1.0",
                    target_name="windows-x86_64",
                    target=spec["targets"]["windows-x86_64"],
                    spec=spec,
                )
            )
            # '.' entry must fail cleanly (never IndexError) and './' duplicate must be caught.
            dot_zip = out_good / "bad-dot.zip"
            with zipfile.ZipFile(dot_zip, "w") as zf:
                zf.writestr(".", b"")
                zf.writestr("Zenith/zenith.exe", b"a")
                zf.writestr("Zenith/./zenith.exe", b"b")
            dot_errs = rel_mod.verify_archive(
                dot_zip,
                expected_version="0.1.0",
                target_name="windows-x86_64",
                target=spec["targets"]["windows-x86_64"],
                spec=spec,
            )
            self.assertTrue(any("traversal" in e for e in dot_errs), dot_errs)
            self.assertTrue(any("duplicate" in e for e in dot_errs), dot_errs)
            # Truncated DMG missing koly trailer and PE DLL renamed to .exe rejected.
            self.assertTrue(
                rel_mod.validate_binary_bytes("x.dmg", b"xar!" + b"\x00" * 600, "dmg")
            )
            self.assertFalse(
                rel_mod.validate_binary_bytes(
                    "ok.dmg", b"\x00" * 100 + b"koly" + b"\x00" * 508, "dmg"
                )
            )
            dll_bytes = bytearray(make_windows_pe_x86_64())
            struct.pack_into("<H", dll_bytes, 0x80 + 22, 0x2022)
            self.assertTrue(
                rel_mod.validate_binary_bytes("fake.exe", bytes(dll_bytes), "pe-x86_64")
            )
            self.assertFalse(
                rel_mod.validate_binary_bytes(
                    "WebView2Loader.dll", bytes(dll_bytes), "pe-x86_64"
                )
            )

            dup = dict(doc["files"][0])
            dup["name"] = "zenith-0.1.0-linux-x86_64-copy.tar.gz"
            doc["files"].append(dup)
            (out_good / "release-manifest.json").write_text(
                json.dumps(doc), encoding="utf-8"
            )
            self.assertEqual(
                cli.main(
                    ["--root", str(root), "release", "--verify-dir", str(out_good)]
                ),
                1,
            )

    def test_refuses_dirty_binary_or_version_mismatch(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "repo"
            self.make_repo(root)
            bins = Path(tmp) / "bins"
            self.make_bins(bins)
            (bins / "zenith-host").write_bytes(
                make_linux_elf_x86_64(
                    "zenith-host 0.1.0\n",
                    extra=f"leaked {Path.home()}/Zenith/crates".encode(),
                )
            )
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

            self.make_bins(bins)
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

    def test_audit_repo_checks_untracked_files_history_and_updater(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "repo"
            self.make_repo(root)
            subprocess.run(["git", "-C", str(root), "init", "-q"], check=True)
            self.assertEqual(
                cli.main(["--root", str(root), "release", "--audit-repo"]), 0
            )
            # Missing updater UI file fails audit_repo.
            ui_file = root / "packages" / "zenith-shell" / "src" / "updates.js"
            saved_ui = ui_file.read_text("utf-8")
            ui_file.unlink()
            self.assertEqual(
                cli.main(["--root", str(root), "release", "--audit-repo"]), 1
            )
            ui_file.write_text(saved_ui, encoding="utf-8")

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
