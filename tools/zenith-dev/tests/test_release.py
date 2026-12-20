"""Tests for zenith-dev release packaging, binary/manifest gates and audits."""

from __future__ import annotations

import hashlib
import json
import lzma
import plistlib
import shutil
import struct
import subprocess
import tarfile
import tempfile
import unittest
import zipfile
import zlib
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


def make_windows_pe32(extra: bytes = b"") -> bytes:
    """Build a structurally valid minimal Windows PE32 (i386 0x14c) binary."""
    dos = bytearray(0x80)
    dos[0:2] = b"MZ"
    struct.pack_into("<I", dos, 0x3C, 0x80)
    pe_sig = b"PE\x00\x00"
    coff = struct.pack(
        "<HHIIIHH",
        0x014C,  # IMAGE_FILE_MACHINE_I386
        1,
        0,
        0,
        0,
        0xE0,  # PE32 optional header size
        0x0102,  # EXECUTABLE_IMAGE | 32BIT_MACHINE
    )
    opt = bytearray(0xE0)
    struct.pack_into("<H", opt, 0, 0x010B)  # PE32 magic
    struct.pack_into("<I", opt, 92, 16)  # NumberOfRvaAndSizes
    raw_ptr = 0x80 + 4 + len(coff) + len(opt) + 40
    sec_data = (b"\x90" * 64 + extra).ljust(128, b"\x00")
    section = struct.pack(
        "<8sIIIIIIHHI",
        b".rsrc\x00\x00\x00",
        len(sec_data),
        0x1000,
        len(sec_data),
        raw_ptr,
        0,
        0,
        0,
        0,
        0x40000040,
    )
    return bytes(dos) + pe_sig + coff + bytes(opt) + section + sec_data


def _pack_inno_block(raw: bytes, *, compress: bool = True) -> bytes:
    if compress:
        comp = lzma.compress(
            raw,
            format=lzma.FORMAT_RAW,
            filters=[
                {
                    "id": lzma.FILTER_LZMA1,
                    "lc": 3,
                    "lp": 0,
                    "pb": 2,
                    "dict_size": 1 << 16,
                }
            ],
        )
        props = bytes([3 + 9 * (0 + 5 * 2)]) + struct.pack("<I", 1 << 16)
        payload = props + comp
        comp_flag = 1
    else:
        payload = raw
        comp_flag = 0
    chunks = bytearray()
    for i in range(0, len(payload), 4096):
        part = payload[i : i + 4096]
        chunks.extend(struct.pack("<I", zlib.crc32(part) & 0xFFFFFFFF))
        chunks.extend(part)
    hdr_body = struct.pack("<QB", len(chunks), comp_flag)
    hdr_crc = struct.pack("<I", zlib.crc32(hdr_body) & 0xFFFFFFFF)
    return hdr_crc + hdr_body + bytes(chunks)


def make_inno_setup_x64(
    *,
    app_name: str = "Zenith",
    app_version: str = "0.1.0",
    arch_allowed: str = "x64compatible",
    arch_64: str = "x64compatible",
    extra_entries: tuple[str, ...] = ("{app}\\zenith.exe", "{app}\\zenithd.exe"),
    inno_ver: bytes = b"Inno Setup Setup Data (6.7.0)",
    compress: bool = True,
    authenticode_bytes: bytes = b"",
) -> bytes:
    """Build a structurally valid synthetic Inno Setup 6.7 PE32 x64 installer."""
    # Build Setup0 Block0 (32 TSetupHeader UTF-16LE strings + file entries).
    hdr_strs = [""] * 32
    hdr_strs[0] = app_name
    hdr_strs[1] = f"{app_name} {app_version}"
    hdr_strs[9] = app_version
    hdr_strs[30] = arch_allowed
    hdr_strs[31] = arch_64
    b0 = bytearray()
    for s in hdr_strs:
        enc = s.encode("utf-16le")
        b0.extend(struct.pack("<I", len(enc)))
        b0.extend(enc)
    for ent in extra_entries:
        enc = ent.encode("utf-16le")
        b0.extend(struct.pack("<I", len(enc)))
        b0.extend(enc)
    enc_body = bytes(49)
    enc_hdr = struct.pack("<I", zlib.crc32(enc_body) & 0xFFFFFFFF) + enc_body
    setup0 = (
        inno_ver.ljust(64, b"\x00")
        + enc_hdr
        + _pack_inno_block(bytes(b0), compress=compress)
        + _pack_inno_block(b"entries", compress=compress)
    )
    setup1 = b"zlb\x1a" + b"\x00" * 32
    setup_exe = _pack_inno_block(b"MZ" + b"\x00" * 64, compress=compress)

    # Reserve 64 bytes inside .rsrc section for rDlPtS offset table.
    dos = bytearray(0x80)
    dos[0:2] = b"MZ"
    struct.pack_into("<I", dos, 0x3C, 0x80)
    coff = struct.pack("<HHIIIHH", 0x014C, 1, 0, 0, 0, 0xE0, 0x0102)
    opt = bytearray(0xE0)
    struct.pack_into("<H", opt, 0, 0x010B)
    struct.pack_into("<I", opt, 92, 16)
    raw_ptr = 0x80 + 4 + len(coff) + len(opt) + 40
    rsrc_len = 128
    pe_end = raw_ptr + rsrc_len
    off1 = pe_end
    off0 = off1 + len(setup1)
    off_exe = off0 + len(setup0)
    total_sz = off_exe + len(setup_exe)
    cert_pad = b""
    if authenticode_bytes:
        pad_len = (8 - (total_sz % 8)) % 8
        cert_pad = b"\x00" * pad_len
        cert_off = total_sz + pad_len
        struct.pack_into("<II", opt, 128, cert_off, len(authenticode_bytes))
    tbl_prefix = b"rDlPtS\xcd\xe6\xd7{\x0b*" + struct.pack(
        "<IQQIIQQI", 2, total_sz, off_exe, 66, 0x12345678, off0, off1, 0
    )
    tbl = tbl_prefix + struct.pack("<I", zlib.crc32(tbl_prefix) & 0xFFFFFFFF)
    rsrc = bytearray(rsrc_len)
    rsrc[16 : 16 + len(tbl)] = tbl
    section = struct.pack(
        "<8sIIIIIIHHI",
        b".rsrc\x00\x00\x00",
        rsrc_len,
        0x1000,
        rsrc_len,
        raw_ptr,
        0,
        0,
        0,
        0,
        0x40000040,
    )
    return (
        bytes(dos)
        + b"PE\x00\x00"
        + coff
        + bytes(opt)
        + section
        + bytes(rsrc)
        + setup1
        + setup0
        + setup_exe
        + cert_pad
        + authenticode_bytes
    )


def make_macho_slice(
    cputype: int, *, code_byte: int = 0x90, sig_bytes: bytes | None = None
) -> bytes:
    """Build a minimal structurally valid 64-bit Mach-O MH_EXECUTE slice."""
    first_sect_off = 0x1000
    text_code = bytes([code_byte]) * 64
    text_filesize = first_sect_off + len(text_code)
    sym_data = b"sym\x00" * 4
    le_off = text_filesize
    # Segment commands: __TEXT (72 + 80 = 152), __LINKEDIT (72), LC_SYMTAB (24), optional LC_CODE_SIGNATURE (16).
    ncmds = 4 if sig_bytes is not None else 3
    text_cmd = struct.pack(
        "<II16sQQQQIIII",
        0x19,
        152,
        b"__TEXT".ljust(16, b"\x00"),
        0x100000000,
        0x2000,
        0,
        text_filesize,
        5,
        5,
        1,
        0,
    ) + struct.pack(
        "<16s16sQQIIIIIIII",
        b"__text".ljust(16, b"\x00"),
        b"__TEXT".ljust(16, b"\x00"),
        0x100000000 + first_sect_off,
        len(text_code),
        first_sect_off,
        4,
        0,
        0,
        0x80000400,
        0,
        0,
        0,
    )
    pad_before_sig = 0
    cs_off = le_off + len(sym_data)
    if sig_bytes is not None:
        pad_before_sig = (16 - (cs_off % 16)) % 16
        cs_off += pad_before_sig
    le_filesize = len(sym_data) + pad_before_sig + (len(sig_bytes) if sig_bytes else 0)
    linkedit_cmd = struct.pack(
        "<II16sQQQQIIII",
        0x19,
        72,
        b"__LINKEDIT".ljust(16, b"\x00"),
        0x100004000,
        0x4000 + le_filesize,
        le_off,
        le_filesize,
        1,
        1,
        0,
        0,
    )
    symtab_cmd = struct.pack("<IIIIII", 0x02, 24, 0, 0, le_off, len(sym_data))
    cmds = text_cmd + linkedit_cmd + symtab_cmd
    if sig_bytes is not None:
        cmds += struct.pack("<IIII", 0x1D, 16, cs_off, len(sig_bytes))
    hdr = struct.pack(
        "<IIIIIIII",
        0xFEEDFACF,
        cputype,
        3 if cputype == 0x01000007 else 0,
        2,  # MH_EXECUTE
        ncmds,
        len(cmds),
        0x200085,
        0,
    )
    sl = bytearray(le_off + le_filesize)
    sl[0 : len(hdr)] = hdr
    sl[len(hdr) : len(hdr) + len(cmds)] = cmds
    sl[first_sect_off : first_sect_off + len(text_code)] = text_code
    sl[le_off : le_off + len(sym_data)] = sym_data
    if sig_bytes is not None:
        sl[cs_off : cs_off + len(sig_bytes)] = sig_bytes
    return bytes(sl)


def make_universal_macho(
    *, code_byte: int = 0x90, sig_bytes: bytes | None = None
) -> bytes:
    """Build a minimal universal fat Mach-O (x86_64 + arm64)."""
    sl_x64 = make_macho_slice(0x01000007, code_byte=code_byte, sig_bytes=sig_bytes)
    sl_arm = make_macho_slice(0x0100000C, code_byte=code_byte, sig_bytes=sig_bytes)
    off0 = 0x4000
    off1 = ((off0 + len(sl_x64) + 0x3FFF) // 0x4000) * 0x4000
    out = bytearray(off1 + len(sl_arm))
    struct.pack_into(">II", out, 0, 0xCAFEBABE, 2)
    struct.pack_into(">IIIII", out, 8, 0x01000007, 3, off0, len(sl_x64), 14)
    struct.pack_into(">IIIII", out, 28, 0x0100000C, 0, off1, len(sl_arm), 14)
    out[off0 : off0 + len(sl_x64)] = sl_x64
    out[off1 : off1 + len(sl_arm)] = sl_arm
    return bytes(out)


def make_udif_dmg(body_len: int = 128, xml_len: int = 64) -> bytes:
    """Build a minimal structurally valid UDIF koly v4 DMG."""
    body = b"\x00" * body_len
    xml = (b"<plist/>" * ((xml_len // 8) + 1))[:xml_len]
    koly = bytearray(512)
    koly[0:4] = b"koly"
    struct.pack_into(">II", koly, 4, 4, 512)
    struct.pack_into(">QQ", koly, 24, 0, body_len)
    struct.pack_into(">QQ", koly, 216, body_len, xml_len)
    return body + xml + bytes(koly)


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
            # Truncated DMG missing koly trailer, bad koly version, and PE DLL renamed to .exe rejected.
            self.assertTrue(
                rel_mod.validate_binary_bytes("x.dmg", b"xar!" + b"\x00" * 600, "dmg")
            )
            self.assertTrue(
                rel_mod.validate_binary_bytes(
                    "zero-koly.dmg", b"\x00" * 100 + b"koly" + b"\x00" * 508, "dmg"
                )
            )
            self.assertFalse(
                rel_mod.validate_binary_bytes("ok.dmg", make_udif_dmg(), "dmg")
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

    def test_inno_setup_x64_validator_accepts_valid_and_rejects_bad_fixtures(
        self,
    ) -> None:
        from zenith_dev import release as rel_mod

        valid_inno = make_inno_setup_x64()
        # Valid Inno Setup x64 passes inno-setup-x64, NEVER pe-x86_64!
        self.assertEqual(
            rel_mod.validate_binary_bytes(
                "Zenith-Setup-0.1.0.exe", valid_inno, "inno-setup-x64"
            ),
            [],
        )
        self.assertTrue(
            rel_mod.validate_binary_bytes("zenith.exe", valid_inno, "pe-x86_64"),
            "PE32 Inno wrapper must NEVER pass strict pe-x86_64 app binary check",
        )
        # Authenticode-signed Inno Setup x64 also passes.
        signed_inno = make_inno_setup_x64(authenticode_bytes=b"\x30\x82" + b"\x00" * 62)
        self.assertEqual(
            rel_mod.validate_binary_bytes(
                "Zenith-Setup-0.1.0.exe", signed_inno, "inno-setup-x64"
            ),
            [],
        )
        # Arbitrary PE32 rejected for BOTH pe-x86_64 and inno-setup-x64!
        arb_pe32 = make_windows_pe32(b"Inno Setup Setup Data (6.7.0)")
        self.assertTrue(
            rel_mod.validate_binary_bytes("arb.exe", arb_pe32, "inno-setup-x64")
        )
        self.assertTrue(rel_mod.validate_binary_bytes("arb.exe", arb_pe32, "pe-x86_64"))
        # Truncated or trailing unauthenticated bytes rejected!
        self.assertTrue(
            rel_mod.validate_binary_bytes(
                "trunc.exe", valid_inno[:-1], "inno-setup-x64"
            )
        )
        self.assertTrue(
            rel_mod.validate_binary_bytes(
                "extra.exe", valid_inno + b"\x00", "inno-setup-x64"
            )
        )
        # Wrong-architecture Inno payloads rejected!
        for bad_allowed, bad_64 in [
            ("x86", "x64compatible"),
            ("x86compatible", "x64compatible"),
            ("arm64", "arm64"),
            ("x64compatible", ""),
            ("", ""),
            ("win64", "win64"),
            ("not x86", "x64compatible"),
        ]:
            bad = make_inno_setup_x64(arch_allowed=bad_allowed, arch_64=bad_64)
            errs = rel_mod.validate_binary_bytes("bad-arch.exe", bad, "inno-setup-x64")
            self.assertTrue(
                errs, f"expected rejection for ({bad_allowed!r}, {bad_64!r})"
            )

    def test_stage_verify_and_register_windows_setup_and_macos_universal(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "repo"
            self.make_repo(root)

            # 1. Stage Windows Setup with windows-x86_64-setup provenance (NOT portable ZIP!).
            win_bins = Path(tmp) / "win-bins"
            self.make_bins(win_bins)
            win_stage = Path(tmp) / "stage-win" / "Zenith"
            self.assertEqual(
                cli.main(
                    [
                        "--root",
                        str(root),
                        "release",
                        "--stage-target",
                        "windows-x86_64-setup",
                        "--bin-dir",
                        str(win_bins),
                        "--stage-dir",
                        str(win_stage),
                    ]
                ),
                0,
            )
            prov = json.loads((win_stage / "zenith-release.json").read_text("utf-8"))
            self.assertEqual(prov["target"], "windows-x86_64-setup")
            self.assertEqual(prov["visibility"], "public")
            self.assertEqual(prov["binary_digest_mode"], "sha256")
            self.assertEqual(
                cli.main(
                    [
                        "--root",
                        str(root),
                        "release",
                        "--verify-stage",
                        str(win_stage),
                        "--target",
                        "windows-x86_64-setup",
                    ]
                ),
                0,
            )
            # Tampering zenith.exe fails --verify-stage; PE32 zenith.exe fails staging.
            (win_stage / "zenith.exe").write_bytes(make_windows_pe_x86_64(b"tampered"))
            self.assertEqual(
                cli.main(
                    [
                        "--root",
                        str(root),
                        "release",
                        "--verify-stage",
                        str(win_stage),
                        "--target",
                        "windows-x86_64-setup",
                    ]
                ),
                1,
            )
            bad_win_bins = Path(tmp) / "bad-win-bins"
            self.make_bins(bad_win_bins)
            (bad_win_bins / "zenithd.exe").write_bytes(make_windows_pe32())
            self.assertEqual(
                cli.main(
                    [
                        "--root",
                        str(root),
                        "release",
                        "--stage-target",
                        "windows-x86_64-setup",
                        "--bin-dir",
                        str(bad_win_bins),
                        "--stage-dir",
                        str(Path(tmp) / "stage-win-bad"),
                    ]
                ),
                1,
            )

            # 2. Stage macOS Universal .app BEFORE signing, simulate codesign, and verify!
            mac_bins = Path(tmp) / "mac-bins"
            mac_bins.mkdir()
            (mac_bins / "zenith").write_bytes(make_universal_macho(code_byte=0x90))
            (mac_bins / "zenithd").write_bytes(make_universal_macho(code_byte=0x91))
            mac_stage = Path(tmp) / "stage-mac" / "Zenith.app"
            self.assertEqual(
                cli.main(
                    [
                        "--root",
                        str(root),
                        "release",
                        "--stage-target",
                        "macos-universal",
                        "--bin-dir",
                        str(mac_bins),
                        "--stage-dir",
                        str(mac_stage),
                    ]
                ),
                0,
            )
            mac_prov_path = mac_stage / "Contents" / "Resources" / "zenith-release.json"
            mac_prov = json.loads(mac_prov_path.read_text("utf-8"))
            self.assertEqual(mac_prov["target"], "macos-universal")
            self.assertEqual(mac_prov["binary_digest_mode"], "macho-code-sha256")
            self.assertTrue((mac_stage / "Contents" / "MacOS" / "zenith").is_file())
            self.assertTrue((mac_stage / "Contents" / "Info.plist").is_file())

            # Simulate Apple codesign signing zenithd + Zenith.app (growing LC_CODE_SIGNATURE
            # and sealing Resources/zenith-release.json in CodeResources).
            (mac_stage / "Contents" / "MacOS" / "zenith").write_bytes(
                make_universal_macho(
                    code_byte=0x90, sig_bytes=b"\xfa\xde\x0c\xc0" * 512
                )
            )
            (mac_stage / "Contents" / "MacOS" / "zenithd").write_bytes(
                make_universal_macho(
                    code_byte=0x91, sig_bytes=b"\xfa\xde\x0c\xc0" * 256
                )
            )
            cr_dir = mac_stage / "Contents" / "_CodeSignature"
            cr_dir.mkdir(parents=True)
            prov_bytes = mac_prov_path.read_bytes()
            (cr_dir / "CodeResources").write_bytes(
                plistlib.dumps(
                    {
                        "files": {
                            "Resources/zenith-release.json": hashlib.sha1(
                                prov_bytes
                            ).digest()
                        },
                        "files2": {
                            "Resources/zenith-release.json": {
                                "hash2": hashlib.sha256(prov_bytes).digest()
                            }
                        },
                    }
                )
            )
            # Post-codesign --verify-stage MUST pass!
            self.assertEqual(
                cli.main(
                    [
                        "--root",
                        str(root),
                        "release",
                        "--verify-stage",
                        str(mac_stage),
                        "--target",
                        "macos-universal",
                    ]
                ),
                0,
            )
            # Out-of-order signing (CodeResources missing Resources/zenith-release.json) MUST fail!
            (cr_dir / "CodeResources").write_bytes(
                plistlib.dumps({"files": {}, "files2": {}})
            )
            self.assertEqual(
                cli.main(
                    [
                        "--root",
                        str(root),
                        "release",
                        "--verify-stage",
                        str(mac_stage),
                        "--target",
                        "macos-universal",
                    ]
                ),
                1,
            )
            # Restore CodeResources, then tamper 1 byte of __TEXT -> MUST fail!
            (cr_dir / "CodeResources").write_bytes(
                plistlib.dumps(
                    {
                        "files2": {
                            "Resources/zenith-release.json": {
                                "hash2": hashlib.sha256(prov_bytes).digest()
                            }
                        }
                    }
                )
            )
            (mac_stage / "Contents" / "MacOS" / "zenith").write_bytes(
                make_universal_macho(
                    code_byte=0x92, sig_bytes=b"\xfa\xde\x0c\xc0" * 512
                )
            )
            self.assertEqual(
                cli.main(
                    [
                        "--root",
                        str(root),
                        "release",
                        "--verify-stage",
                        str(mac_stage),
                        "--target",
                        "macos-universal",
                    ]
                ),
                1,
            )

            # 3. Private channel must NEVER gain public visibility!
            self.assertEqual(
                cli.main(
                    [
                        "--root",
                        str(root),
                        "release",
                        "--stage-target",
                        "windows-x86_64-setup",
                        "--bin-dir",
                        str(win_bins),
                        "--stage-dir",
                        str(Path(tmp) / "stage-priv-bad"),
                        "--channel",
                        "private",
                        "--visibility",
                        "public",
                    ]
                ),
                1,
            )
            self.assertEqual(
                cli.main(
                    [
                        "--root",
                        str(root),
                        "release",
                        "--stage-target",
                        "macos-universal",
                        "--bin-dir",
                        str(mac_bins),
                        "--stage-dir",
                        str(Path(tmp) / "stage-mac-priv"),
                        "--channel",
                        "private",
                        "--visibility",
                        "private",
                    ]
                ),
                0,
            )

            # 4. Register valid Setup .exe and universal .dmg into release folder and --verify-dir!
            ext_dir = Path(tmp) / "ext"
            ext_dir.mkdir()
            setup_exe = ext_dir / "Zenith-Setup-0.1.0.exe"
            setup_exe.write_bytes(make_inno_setup_x64())
            dmg_file = ext_dir / "Zenith-0.1.0-macos-universal.dmg"
            dmg_file.write_bytes(make_udif_dmg())
            out = Path(tmp) / "rel-out"
            self.assertEqual(
                cli.main(
                    [
                        "--root",
                        str(root),
                        "release",
                        "--register-asset",
                        str(setup_exe),
                        "--target",
                        "windows-x86_64-setup",
                        "--out",
                        str(out),
                    ]
                ),
                0,
            )
            self.assertEqual(
                cli.main(
                    [
                        "--root",
                        str(root),
                        "release",
                        "--register-asset",
                        str(dmg_file),
                        "--target",
                        "macos-universal",
                        "--out",
                        str(out),
                    ]
                ),
                0,
            )
            self.assertEqual(
                cli.main(["--root", str(root), "release", "--verify-dir", str(out)]), 0
            )
            # Wrong AppVersion inside Setup .exe rejected!
            bad_ver_exe = ext_dir / "bad-ver" / "Zenith-Setup-0.1.0.exe"
            bad_ver_exe.parent.mkdir()
            bad_ver_exe.write_bytes(make_inno_setup_x64(app_version="0.9.9"))
            self.assertEqual(
                cli.main(
                    [
                        "--root",
                        str(root),
                        "release",
                        "--verify-asset",
                        str(bad_ver_exe),
                        "--target",
                        "windows-x86_64-setup",
                    ]
                ),
                1,
            )

    def test_critic_hardening_regressions(self) -> None:
        from zenith_dev import release as rel_mod

        # 1. Deeply nested & ARM64-inclusive Inno arch expressions cleanly rejected.
        for bad_expr in [
            "(" * 300 + "x64os" + ")" * 300,
            "not " * 300 + "x64os",
            "(" * 33 + "x64os" + ")" * 33,
            "x64compatible arm64",
            "x64os or arm64",
            "x64compatible arm32compatible",
            "not x86 and not ia64",
        ]:
            bad = make_inno_setup_x64(arch_allowed=bad_expr, arch_64="x64compatible")
            self.assertTrue(
                rel_mod.validate_binary_bytes("bad.exe", bad, "inno-setup-x64"),
                f"expected rejection for {bad_expr[:40]!r}",
            )

        # 2. Crafted Mach-O with ncmds=0xFFFFFFFF and unmapped trailing slice bytes rejected.
        fat = bytearray(b"\xca\xfe\xba\xbe" + struct.pack(">I", 2))
        fat += struct.pack(">IIIII", 0x01000007, 3, 48, 128, 12)
        fat += struct.pack(">IIIII", 0x0100000C, 0, 176, 128, 12)
        for cpu, sub in [(0x01000007, 3), (0x0100000C, 0)]:
            sl = bytearray(128)
            struct.pack_into(
                "<IIIIIIII", sl, 0, 0xFEEDFACF, cpu, sub, 2, 0xFFFFFFFF, 64, 0, 0
            )
            fat += sl
        self.assertTrue(
            rel_mod.validate_binary_bytes("bad-ncmds", bytes(fat), "macho-universal")
        )

        # 3. CLI flag forwarding, version validation, private/public guard, CodeResources & .git!
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "repo"
            self.make_repo(root)
            mac_bins = Path(tmp) / "mac-bins"
            mac_bins.mkdir()
            (mac_bins / "zenith").write_bytes(make_universal_macho(code_byte=0x90))
            (mac_bins / "zenithd").write_bytes(make_universal_macho(code_byte=0x91))

            # Private staged bundle MUST be rejected when --verify-stage asks --visibility public!
            priv_stage = Path(tmp) / "stage-priv" / "Zenith.app"
            self.assertEqual(
                cli.main(
                    [
                        "--root",
                        str(root),
                        "release",
                        "--stage-target",
                        "macos-universal",
                        "--bin-dir",
                        str(mac_bins),
                        "--stage-dir",
                        str(priv_stage),
                        "--channel",
                        "private",
                        "--visibility",
                        "private",
                        "--manifest-url",
                        "https://updates.example.com/private/release-manifest.json",
                    ]
                ),
                0,
            )
            self.assertEqual(
                cli.main(
                    [
                        "--root",
                        str(root),
                        "release",
                        "--verify-stage",
                        str(priv_stage),
                        "--target",
                        "macos-universal",
                        "--visibility",
                        "public",
                    ]
                ),
                1,
            )
            # Invalid private manifest URLs (empty host / userinfo / space) rejected.
            for bad_url in [
                "https://",
                "https://user@example.com/m.json",
                "https://example.com/has space.json",
            ]:
                self.assertEqual(
                    cli.main(
                        [
                            "--root",
                            str(root),
                            "release",
                            "--stage-target",
                            "macos-universal",
                            "--bin-dir",
                            str(mac_bins),
                            "--stage-dir",
                            str(Path(tmp) / f"bad-url-{abs(hash(bad_url))}"),
                            "--channel",
                            "private",
                            "--visibility",
                            "private",
                            "--manifest-url",
                            bad_url,
                        ]
                    ),
                    1,
                )

            # CodeResources hashless dict, optional=True, omit=True, and nested .git rejected!
            prov_path = priv_stage / "Contents" / "Resources" / "zenith-release.json"
            prov_bytes = prov_path.read_bytes()
            cr_dir = priv_stage / "Contents" / "_CodeSignature"
            cr_dir.mkdir(parents=True)
            for bad_cr in [
                {"files2": {"Resources/zenith-release.json": {}}},
                {
                    "files2": {
                        "Resources/zenith-release.json": {
                            "hash2": hashlib.sha256(prov_bytes).digest(),
                            "optional": True,
                        }
                    }
                },
                {
                    "files2": {
                        "Resources/zenith-release.json": {
                            "hash2": hashlib.sha256(prov_bytes).digest(),
                            "omit": True,
                        }
                    }
                },
            ]:
                (cr_dir / "CodeResources").write_bytes(plistlib.dumps(bad_cr))
                self.assertEqual(
                    cli.main(
                        [
                            "--root",
                            str(root),
                            "release",
                            "--verify-stage",
                            str(priv_stage),
                            "--target",
                            "macos-universal",
                            "--visibility",
                            "private",
                        ]
                    ),
                    1,
                )
            (cr_dir / "CodeResources").unlink()
            # Dangling symlink for CodeResources MUST fail (even though exists() is False)!
            (cr_dir / "CodeResources").symlink_to(Path(tmp) / "nonexistent-cr")
            self.assertEqual(
                cli.main(
                    [
                        "--root",
                        str(root),
                        "release",
                        "--verify-stage",
                        str(priv_stage),
                        "--target",
                        "macos-universal",
                        "--visibility",
                        "private",
                    ]
                ),
                1,
            )
            (cr_dir / "CodeResources").unlink()
            (priv_stage / "Contents" / "Resources" / ".git").mkdir()
            self.assertEqual(
                cli.main(
                    [
                        "--root",
                        str(root),
                        "release",
                        "--verify-stage",
                        str(priv_stage),
                        "--target",
                        "macos-universal",
                        "--visibility",
                        "private",
                    ]
                ),
                1,
            )

            # register-asset refuses channel=private + default public, invalid version,
            # and leaves no stray copied files when existing manifest mismatches.
            ext_dir = Path(tmp) / "ext2"
            ext_dir.mkdir()
            setup_exe = ext_dir / "Zenith-Setup-0.1.0.exe"
            setup_exe.write_bytes(make_inno_setup_x64())
            out = Path(tmp) / "out-guard"
            self.assertEqual(
                cli.main(
                    [
                        "--root",
                        str(root),
                        "release",
                        "--register-asset",
                        str(setup_exe),
                        "--target",
                        "windows-x86_64-setup",
                        "--out",
                        str(out),
                        "--channel",
                        "private",
                    ]
                ),
                1,
            )
            self.assertEqual(
                cli.main(
                    [
                        "--root",
                        str(root),
                        "release",
                        "--verify-asset",
                        str(setup_exe),
                        "--target",
                        "windows-x86_64-setup",
                        "--version",
                        "../0.1.0",
                    ]
                ),
                1,
            )
            out.mkdir(parents=True)
            (out / "release-manifest.json").write_text(
                json.dumps(
                    {
                        "project": "Zenith",
                        "version": "0.9.9",
                        "visibility": "public",
                        "files": [],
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
                        "--register-asset",
                        str(setup_exe),
                        "--target",
                        "windows-x86_64-setup",
                        "--out",
                        str(out),
                    ]
                ),
                1,
            )
            self.assertFalse((out / "Zenith-Setup-0.1.0.exe").exists())
            self.assertFalse((out / "RELEASE-NOTES-0.1.0.md").exists())

            # verify_archive rejects invalid visibility (even when expected_visibility=None)
            # and public provenance with a manifest_url override.
            spec = Repo(root).registry("release")
            win_target = spec["targets"]["windows-x86_64"]
            pe_bytes = make_windows_pe_x86_64()
            pe_hash = hashlib.sha256(pe_bytes).hexdigest()

            def _write_win_zip(zpath: Path, prov_doc: dict) -> None:
                with zipfile.ZipFile(zpath, "w") as zf:
                    zf.writestr("Zenith/zenith.exe", pe_bytes)
                    zf.writestr("Zenith/zenithd.exe", pe_bytes)
                    zf.writestr("Zenith/zenith-release.json", json.dumps(prov_doc))
                    for req_rel in spec["required_updater_files"]:
                        zf.writestr(f"Zenith/{req_rel}", b"{}")

            base_prov = {
                "schema": 1,
                "product": "Zenith",
                "version": "0.1.0",
                "channel": "stable",
                "target": "windows-x86_64",
                "os": "windows",
                "arch": "x86_64",
                "visibility": "public",
                "repo": "TANK-12/Zenith",
                "binary_digest_mode": "sha256",
                "binaries": {"zenith-host": pe_hash, "zenithd": pe_hash},
                "build_id": "0123456789abcdef",
            }
            ok_zip = Path(tmp) / "ok-prov.zip"
            _write_win_zip(ok_zip, base_prov)
            self.assertEqual(
                rel_mod.verify_archive(
                    ok_zip,
                    expected_version="0.1.0",
                    target_name="windows-x86_64",
                    target=win_target,
                    spec=spec,
                ),
                [],
            )

            bad_vis_zip = Path(tmp) / "bad-vis.zip"
            bad_vis_prov = dict(base_prov, visibility="bogus")
            _write_win_zip(bad_vis_zip, bad_vis_prov)
            bad_vis_errs = rel_mod.verify_archive(
                bad_vis_zip,
                expected_version="0.1.0",
                target_name="windows-x86_64",
                target=win_target,
                spec=spec,
                expected_visibility=None,
            )
            self.assertTrue(
                any("invalid visibility" in e for e in bad_vis_errs), bad_vis_errs
            )

            pub_url_zip = Path(tmp) / "pub-url.zip"
            pub_url_prov = dict(
                base_prov,
                manifest_url="https://updates.example.com/override/release-manifest.json",
            )
            _write_win_zip(pub_url_zip, pub_url_prov)
            pub_url_errs = rel_mod.verify_archive(
                pub_url_zip,
                expected_version="0.1.0",
                target_name="windows-x86_64",
                target=win_target,
                spec=spec,
            )
            self.assertTrue(
                any("manifest_url" in e for e in pub_url_errs), pub_url_errs
            )


if __name__ == "__main__":
    unittest.main()
