"""Build, audit and verify relocatable Zenith release archives from registry/release.json."""

from __future__ import annotations

import datetime as dt
import hashlib
import json
import lzma
import os
import platform
import plistlib
import re
import shutil
import stat
import struct
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import urllib.parse
import zipfile
import zlib
from pathlib import Path
from typing import Any
from xml.sax.saxutils import escape as xml_escape

from .repo import Repo

SEMVER_RE = re.compile(r"^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$")
HEX64_RE = re.compile(r"^[0-9a-f]{64}$")
SAFE_CHANNELS = {"stable", "private"}
SAFE_VISIBILITIES = {"public", "private"}
SAFE_DIGEST_MODES = {"sha256", "macho-code-sha256"}

INNO_OFFSET_TABLE_ID = b"rDlPtS\xcd\xe6\xd7{\x0b*"
INNO_VERSION_RE = re.compile(rb"^Inno Setup Setup Data \((\d+)\.(\d+)(?:\.(\d+))?")
INNO_MAX_BLOCK0_OUT = 4 * 1024 * 1024
INNO_ARCH_MAX_LEN = 512
INNO_ARCH_MAX_TOKENS = 64
INNO_ARCH_MAX_DEPTH = 32
INNO_ARCH_IDENTS = {
    "x86",
    "x86compatible",
    "x86os",
    "x64",
    "x64compatible",
    "x64os",
    "arm64",
    "arm32compatible",
    "win64",
    "ia64",
    "compatible",
}
INNO_ARCH_X64_ENV = {
    "x64": True,
    "x64os": True,
    "x64compatible": True,
    "win64": True,
    "x86compatible": True,
    "compatible": True,
    "x86": False,
    "x86os": False,
    "arm64": False,
    "arm32compatible": False,
    "ia64": False,
}
INNO_ARCH_X86_ENV = {
    "x86": True,
    "x86os": True,
    "x86compatible": True,
    "compatible": True,
    "x64": False,
    "x64os": False,
    "x64compatible": False,
    "win64": False,
    "arm64": False,
    "arm32compatible": False,
    "ia64": False,
}
INNO_ARCH_IA64_ENV = {
    "ia64": True,
    "win64": True,
    "compatible": True,
    "x64": False,
    "x64os": False,
    "x64compatible": False,
    "x86": False,
    "x86os": False,
    "x86compatible": False,
    "arm64": False,
    "arm32compatible": False,
}
INNO_ARCH_ARM64_ONLY_ENV = {
    "arm64": True,
    "arm32compatible": True,
    "win64": True,
    "compatible": True,
    "x64": False,
    "x64os": False,
    "x64compatible": False,
    "x86": False,
    "x86os": False,
    "x86compatible": False,
    "ia64": False,
}

MACHO_CPU_X86_64 = 0x01000007
MACHO_CPU_ARM64 = 0x0100000C
MACHO_MH_MAGIC_64 = 0xFEEDFACF
MACHO_MH_EXECUTE = 2
MACHO_LC_SYMTAB = 0x02
MACHO_LC_DYSYMTAB = 0x0B
MACHO_LC_SEGMENT_64 = 0x19
MACHO_LC_CODE_SIGNATURE = 0x1D
MACHO_LC_DYLD_INFO = 0x22
MACHO_LC_DYLD_INFO_ONLY = 0x80000022
MACHO_LC_FUNCTION_STARTS = 0x26
MACHO_LC_DATA_IN_CODE = 0x29
MACHO_LC_DYLIB_CODE_SIGN_DRS = 0x2A
MACHO_LC_DYLD_EXPORTS_TRIE = 0x80000033
MACHO_LC_DYLD_CHAINED_FIXUPS = 0x80000034


def read_license(repo: Repo, spec: dict[str, Any]) -> str | None:
    """Return the workspace SPDX licence string when declared in Cargo.toml."""
    cargo = tomllib.loads((repo.root / spec["version_manifest"]).read_text("utf-8"))
    raw = cargo.get("workspace", {}).get("package", {}).get("license")
    return str(raw) if isinstance(raw, str) and raw.strip() else None


def read_version(repo: Repo, spec: dict[str, Any]) -> tuple[str, list[str]]:
    """Return the workspace version and any manifest version mismatches."""
    problems: list[str] = []
    cargo = tomllib.loads((repo.root / spec["version_manifest"]).read_text("utf-8"))
    version = str(cargo.get("workspace", {}).get("package", {}).get("version", ""))
    if not SEMVER_RE.fullmatch(version):
        problems.append(f"{spec['version_manifest']}: invalid version {version!r}")
        return version, problems
    for rel in spec.get("sync_manifests", []):
        path = repo.root / rel
        if not path.is_file():
            problems.append(f"missing manifest {rel}")
            continue
        if rel.endswith(".toml"):
            got = (
                tomllib.loads(path.read_text("utf-8")).get("project", {}).get("version")
            )
        else:
            got = json.loads(path.read_text("utf-8")).get("version")
        if got != version:
            problems.append(f"{rel}: version is {got!r}, expected {version!r}")
    return version, problems


def compiled_forbid(spec: dict[str, Any]) -> list[tuple[str, re.Pattern[bytes]]]:
    home = str(Path.home())
    out: list[tuple[str, re.Pattern[bytes]]] = []
    for item in spec.get("forbid", []):
        raw = item["re"]
        if "{home}" in raw:
            if not home or home == "/":
                continue
            raw = raw.replace("{home}", re.escape(home))
        out.append((item["name"], re.compile(raw.encode("utf-8"))))
    return out


def scan_bytes(
    label: str, data: bytes, patterns: list[tuple[str, re.Pattern[bytes]]]
) -> list[str]:
    problems: list[str] = []
    for name, pat in patterns:
        hit = pat.search(data)
        if hit:
            sample = hit.group(0)[:48].decode("utf-8", errors="replace")
            problems.append(f"{label}: matched forbidden {name} ({sample!r})")
    return problems


def _host_os_arch() -> tuple[str, str]:
    sys_name = sys.platform
    if sys_name.startswith("linux"):
        os_name = "linux"
    elif sys_name == "darwin":
        os_name = "macos"
    elif sys_name in ("win32", "cygwin"):
        os_name = "windows"
    else:
        os_name = sys_name
    raw_arch = platform.machine().lower()
    arch_map = {
        "amd64": "x86_64",
        "x86_64": "x86_64",
        "arm64": "aarch64",
        "aarch64": "aarch64",
    }
    return os_name, arch_map.get(raw_arch, raw_arch)


def _parse_pe_container(
    label: str, data: bytes, *, allow_pe32: bool, allow_dll: bool
) -> tuple[dict[str, int] | None, list[str]]:
    """Parse and structurally validate a Windows PE32 or PE32+ container."""
    if len(data) < 0x40:
        return None, [f"{label}: truncated Windows PE binary ({len(data)} bytes)"]
    if data[:2] != b"MZ":
        return None, [f"{label}: expected Windows PE (MZ), got {data[:4]!r}"]
    pe_off = int.from_bytes(data[0x3C:0x40], "little")
    if pe_off < 0x40 or pe_off + 24 > len(data):
        return None, [f"{label}: invalid or truncated PE header offset {pe_off}"]
    if data[pe_off : pe_off + 4] != b"PE\x00\x00":
        return None, [f"{label}: missing PE signature at offset {pe_off}"]
    machine = int.from_bytes(data[pe_off + 4 : pe_off + 6], "little")
    num_sections = int.from_bytes(data[pe_off + 6 : pe_off + 8], "little")
    opt_size = int.from_bytes(data[pe_off + 20 : pe_off + 22], "little")
    characteristics = int.from_bytes(data[pe_off + 22 : pe_off + 24], "little")
    if num_sections == 0:
        return None, [f"{label}: Windows PE binary has no sections"]
    if (characteristics & 0x0002) == 0:
        return None, [
            f"{label}: PE characteristics 0x{characteristics:x} missing EXECUTABLE_IMAGE"
        ]
    if not allow_dll and (characteristics & 0x2000) != 0:
        return None, [f"{label}: PE binary is a DLL (0x2000), not an executable"]
    if opt_size < 2 or pe_off + 24 + opt_size > len(data):
        return None, [f"{label}: truncated PE optional header"]
    opt_magic = int.from_bytes(data[pe_off + 24 : pe_off + 26], "little")
    if machine == 0x8664:
        if opt_magic != 0x020B:
            return None, [
                f"{label}: PE optional header magic 0x{opt_magic:x} is not PE32+ (0x020b)"
            ]
    elif allow_pe32 and machine == 0x014C:
        if opt_magic != 0x010B:
            return None, [
                f"{label}: PE32 optional header magic 0x{opt_magic:x} is not PE32 (0x010b)"
            ]
    else:
        return None, [
            f"{label}: PE machine 0x{machine:x} does not match x86_64 (0x8664)"
        ]
    sec_start = pe_off + 24 + opt_size
    if sec_start + num_sections * 40 > len(data):
        return None, [f"{label}: truncated PE section table"]
    pe_end = sec_start + num_sections * 40
    for idx in range(num_sections):
        off = sec_start + idx * 40
        raw_size = int.from_bytes(data[off + 16 : off + 20], "little")
        raw_ptr = int.from_bytes(data[off + 20 : off + 24], "little")
        if raw_ptr > 0:
            if raw_ptr + raw_size > len(data):
                return None, [f"{label}: truncated PE section {idx}"]
            pe_end = max(pe_end, raw_ptr + raw_size)
    # Read optional Authenticode security directory (IMAGE_DIRECTORY_ENTRY_SECURITY = 4).
    cert_off = 0
    cert_size = 0
    dd_count_rel = 108 if opt_magic == 0x020B else 92
    dd_sec_rel = 144 if opt_magic == 0x020B else 128
    if opt_size >= dd_sec_rel + 8:
        num_rva = int.from_bytes(
            data[pe_off + 24 + dd_count_rel : pe_off + 24 + dd_count_rel + 4], "little"
        )
        if num_rva > 4:
            cert_off, cert_size = struct.unpack_from(
                "<II", data, pe_off + 24 + dd_sec_rel
            )
    if (cert_off == 0) != (cert_size == 0):
        return None, [f"{label}: malformed PE Authenticode security directory"]
    if cert_size > 0 and (cert_off < pe_end or cert_off + cert_size != len(data)):
        return None, [
            (
                f"{label}: PE Authenticode table does not match file bounds "
                f"(off=0x{cert_off:x}, size={cert_size}, len={len(data)})"
            )
        ]
    return {
        "machine": machine,
        "opt_magic": opt_magic,
        "pe_end": pe_end,
        "cert_off": cert_off,
        "cert_size": cert_size,
    }, []


def _is_valid_https_url(url: str) -> bool:
    """Return True only for a clean https:// URL with a host and no userinfo/controls."""
    if not url or any(ch.isspace() or ord(ch) < 0x20 or ord(ch) == 0x7F for ch in url):
        return False
    try:
        parsed = urllib.parse.urlsplit(url)
        _ = parsed.port
    except ValueError:
        return False
    return (
        parsed.scheme == "https"
        and bool(parsed.hostname)
        and parsed.username is None
        and parsed.password is None
        and "@" not in parsed.netloc
    )


def _tokenize_inno_arch(expr: str) -> list[str] | None:
    if len(expr) > INNO_ARCH_MAX_LEN:
        return None
    tokens: list[str] = []
    i = 0
    n = len(expr)
    while i < n:
        ch = expr[i]
        if ch.isspace():
            i += 1
        elif ch in ("(", ")"):
            tokens.append(ch)
            i += 1
        elif ch.isalnum() or ch == "_":
            j = i
            while j < n and (expr[j].isalnum() or expr[j] == "_"):
                j += 1
            tokens.append(expr[i:j].lower())
            i = j
        else:
            return None
    if not tokens:
        return None
    # Insert implicit "or" for legacy space-separated Inno architecture expressions.
    out: list[str] = []
    for tok in tokens:
        if out:
            prev = out[-1]
            prev_val = prev == ")" or prev in INNO_ARCH_IDENTS
            cur_val = tok in ("(", "not") or tok in INNO_ARCH_IDENTS
            if prev_val and cur_val:
                out.append("or")
        out.append(tok)
        if len(out) > INNO_ARCH_MAX_TOKENS:
            return None
    return out


def _eval_inno_arch_expr(expr: str, env: dict[str, bool]) -> bool | None:
    tokens = _tokenize_inno_arch(expr)
    if not tokens:
        return None
    pos = 0

    def parse_or(depth: int) -> bool | None:
        nonlocal pos
        if depth > INNO_ARCH_MAX_DEPTH:
            return None
        left = parse_and(depth)
        if left is None:
            return None
        while pos < len(tokens) and tokens[pos] == "or":
            pos += 1
            right = parse_and(depth)
            if right is None:
                return None
            left = left or right
        return left

    def parse_and(depth: int) -> bool | None:
        nonlocal pos
        left = parse_not(depth)
        if left is None:
            return None
        while pos < len(tokens) and tokens[pos] == "and":
            pos += 1
            right = parse_not(depth)
            if right is None:
                return None
            left = left and right
        return left

    def parse_not(depth: int) -> bool | None:
        nonlocal pos
        neg = False
        while pos < len(tokens) and tokens[pos] == "not":
            pos += 1
            neg = not neg
        val = parse_atom(depth)
        if val is None:
            return None
        return (not val) if neg else val

    def parse_atom(depth: int) -> bool | None:
        nonlocal pos
        if pos >= len(tokens):
            return None
        tok = tokens[pos]
        if tok == "(":
            pos += 1
            val = parse_or(depth + 1)
            if val is None or pos >= len(tokens) or tokens[pos] != ")":
                return None
            pos += 1
            return val
        if tok in INNO_ARCH_IDENTS:
            pos += 1
            return env.get(tok, False)
        return None

    res = parse_or(0)
    if res is None or pos != len(tokens):
        return None
    return res


def _inno_arch_is_x64_only(expr: str) -> bool:
    """True only when an Inno 6.3+ arch expression allows x64 and rejects x86/ia64/arm64-only."""
    return (
        _eval_inno_arch_expr(expr, INNO_ARCH_X64_ENV) is True
        and _eval_inno_arch_expr(expr, INNO_ARCH_X86_ENV) is False
        and _eval_inno_arch_expr(expr, INNO_ARCH_IA64_ENV) is False
        and _eval_inno_arch_expr(expr, INNO_ARCH_ARM64_ONLY_ENV) is False
    )


def _find_inno_offset_table(data: bytes, pe_end: int) -> dict[str, int] | None:
    """Locate a CRC32-verified Inno Setup TSetupLdrOffsetTable inside [0..pe_end]."""
    pos = 0
    while True:
        hit = data.find(INNO_OFFSET_TABLE_ID, pos, pe_end)
        if hit == -1:
            return None
        pos = hit + 1
        # Inno Setup 6.4+ 64-byte table (Version == 2 with Flags).
        if hit + 64 <= pe_end:
            ver = struct.unpack_from("<I", data, hit + 12)[0]
            if ver == 2:
                stored_crc = struct.unpack_from("<I", data, hit + 60)[0]
                if (zlib.crc32(data[hit : hit + 60]) & 0xFFFFFFFF) == stored_crc:
                    (
                        _ver,
                        total_sz,
                        off_exe,
                        uncomp_exe,
                        crc_exe,
                        off0,
                        off1,
                        flags,
                        _crc,
                    ) = struct.unpack_from("<IQQIIQQII", data, hit + 12)
                    return {
                        "version": 2,
                        "total_size": total_sz,
                        "offset_exe": off_exe,
                        "uncompressed_exe": uncomp_exe,
                        "crc_exe": crc_exe,
                        "offset0": off0,
                        "offset1": off1,
                        "flags": flags,
                    }
        # Inno Setup 6.4 variant without trailing Flags (60-byte table, Version == 2).
        if hit + 60 <= pe_end:
            ver = struct.unpack_from("<I", data, hit + 12)[0]
            if ver == 2:
                stored_crc = struct.unpack_from("<I", data, hit + 56)[0]
                if (zlib.crc32(data[hit : hit + 56]) & 0xFFFFFFFF) == stored_crc:
                    (
                        _ver,
                        total_sz,
                        off_exe,
                        uncomp_exe,
                        crc_exe,
                        off0,
                        off1,
                        _crc,
                    ) = struct.unpack_from("<IQQIIQQI", data, hit + 12)
                    return {
                        "version": 2,
                        "total_size": total_sz,
                        "offset_exe": off_exe,
                        "uncompressed_exe": uncomp_exe,
                        "crc_exe": crc_exe,
                        "offset0": off0,
                        "offset1": off1,
                        "flags": 0,
                    }
        # Inno Setup 6.0-6.3 44-byte table (Version == 1, 32-bit offsets).
        if hit + 44 <= pe_end:
            ver = struct.unpack_from("<I", data, hit + 12)[0]
            if ver == 1:
                stored_crc = struct.unpack_from("<I", data, hit + 40)[0]
                if (zlib.crc32(data[hit : hit + 40]) & 0xFFFFFFFF) == stored_crc:
                    (
                        _ver,
                        total_sz,
                        off_exe,
                        uncomp_exe,
                        crc_exe,
                        off0,
                        off1,
                        _crc,
                    ) = struct.unpack_from("<IIIIIIII", data, hit + 12)
                    return {
                        "version": 1,
                        "total_size": total_sz,
                        "offset_exe": off_exe,
                        "uncompressed_exe": uncomp_exe,
                        "crc_exe": crc_exe,
                        "offset0": off0,
                        "offset1": off1,
                        "flags": 0,
                    }


def _read_inno_block(
    data: bytes, pos: int, limit: int, *, wide_size: bool, decompress: bool
) -> tuple[bytes | None, int, str | None]:
    """Read and CRC-verify one Inno Setup compressed block."""
    hdr_len = 13 if wide_size else 9
    if pos + hdr_len > limit:
        return None, pos, "truncated Inno Setup block header"
    hdr_crc = struct.unpack_from("<I", data, pos)[0]
    hdr_body = data[pos + 4 : pos + hdr_len]
    if (zlib.crc32(hdr_body) & 0xFFFFFFFF) != hdr_crc:
        return None, pos, "Inno Setup block header CRC mismatch"
    if wide_size:
        stored_sz = struct.unpack_from("<Q", data, pos + 4)[0]
        comp = data[pos + 12]
    else:
        stored_sz = struct.unpack_from("<I", data, pos + 4)[0]
        comp = data[pos + 8]
    if comp not in (0, 1):
        return None, pos, f"unknown Inno Setup block compression flag {comp}"
    p_cur = pos + hdr_len
    if stored_sz == 0 or p_cur + stored_sz > limit:
        return None, pos, "truncated Inno Setup compressed block"
    rem = stored_sz
    payload = bytearray()
    while rem > 0:
        if rem < 5:
            return None, pos, "malformed Inno Setup sub-block framing"
        sub_crc = struct.unpack_from("<I", data, p_cur)[0]
        p_cur += 4
        take = min(4096, rem - 4)
        chunk = data[p_cur : p_cur + take]
        if (zlib.crc32(chunk) & 0xFFFFFFFF) != sub_crc:
            return None, pos, "Inno Setup block sub-chunk CRC mismatch"
        if decompress:
            payload.extend(chunk)
        p_cur += take
        rem -= 4 + take
    if not decompress:
        return b"", p_cur, None
    if comp == 0:
        if len(payload) > INNO_MAX_BLOCK0_OUT:
            return None, pos, "Inno Setup Setup0 header exceeds size limit"
        return bytes(payload), p_cur, None
    # Compressed block: zlib (if valid RFC 1950 zlib header, no FDICT) or raw LZMA1.
    if (
        len(payload) >= 6
        and (payload[0] & 0x0F) == 8
        and (payload[0] >> 4) <= 7
        and (payload[1] & 0x20) == 0
        and ((payload[0] << 8) | payload[1]) % 31 == 0
    ):
        try:
            zdec = zlib.decompressobj()
            out = zdec.decompress(bytes(payload), INNO_MAX_BLOCK0_OUT + 1)
            if len(out) > INNO_MAX_BLOCK0_OUT or zdec.unconsumed_tail:
                return None, pos, "Inno Setup zlib header exceeds size limit"
            out += zdec.flush(INNO_MAX_BLOCK0_OUT + 1 - len(out))
            if len(out) > INNO_MAX_BLOCK0_OUT:
                return None, pos, "Inno Setup zlib header exceeds size limit"
            if not zdec.eof or zdec.unused_data:
                return None, pos, "truncated or trailing data in Inno Setup zlib header"
            return out, p_cur, None
        except zlib.error as exc:
            return None, pos, f"invalid Inno Setup zlib header ({exc})"
    if len(payload) < 10:
        return None, pos, "truncated Inno Setup LZMA1 header"
    props = payload[0]
    if props >= 225:
        return None, pos, "invalid Inno Setup LZMA1 properties byte"
    lc = props % 9
    lp = (props // 9) % 5
    pb = (props // 9) // 5
    if lc + lp > 4:
        return None, pos, "unsupported Inno Setup LZMA1 lc+lp parameters"
    dict_size = struct.unpack_from("<I", payload, 1)[0]
    if dict_size == 0 or dict_size > 64 * 1024 * 1024:
        return None, pos, f"unsupported Inno Setup LZMA1 dict size {dict_size}"
    try:
        ldec = lzma.LZMADecompressor(
            format=lzma.FORMAT_RAW,
            filters=[
                {
                    "id": lzma.FILTER_LZMA1,
                    "lc": lc,
                    "lp": lp,
                    "pb": pb,
                    "dict_size": dict_size,
                }
            ],
        )
        out = ldec.decompress(bytes(payload[5:]), max_length=INNO_MAX_BLOCK0_OUT + 1)
        if len(out) > INNO_MAX_BLOCK0_OUT:
            return None, pos, "Inno Setup LZMA1 header exceeds size limit"
        if not ldec.eof or ldec.unused_data:
            return None, pos, "truncated or trailing data in Inno Setup LZMA1 header"
        return out, p_cur, None
    except lzma.LZMAError as exc:
        return None, pos, f"invalid Inno Setup LZMA1 header ({exc})"


def _inno_block0_has_utf16_str(block0: bytes, text: str) -> bool:
    enc = text.encode("utf-16le")
    needle = struct.pack("<I", len(enc)) + enc
    return needle in block0


def inspect_inno_setup_x64(
    label: str, data: bytes
) -> tuple[dict[str, Any] | None, list[str]]:
    """Validate an Inno Setup 6.3+ x64 installer wrapper and extract Setup0 metadata."""
    pe, pe_errs = _parse_pe_container(label, data, allow_pe32=True, allow_dll=False)
    if pe_errs or pe is None:
        return None, pe_errs
    pe_end = pe["pe_end"]
    cert_off = pe["cert_off"]
    cert_size = pe["cert_size"]
    payload_limit = cert_off if cert_size > 0 else len(data)
    if payload_limit <= pe_end:
        return None, [
            f"{label}: Windows PE has no Inno Setup payload overlay (not an Inno Setup x64 installer)"
        ]
    table = _find_inno_offset_table(data, pe_end)
    if table is None:
        return None, [
            f"{label}: missing CRC-verified Inno Setup offset table in PE image (arbitrary PE32 rejected)"
        ]
    total_sz = table["total_size"]
    if cert_size > 0:
        if total_sz > cert_off or cert_off - total_sz >= 8:
            return None, [
                f"{label}: Inno Setup TotalSize ({total_sz}) conflicts with Authenticode table at {cert_off}"
            ]
        if any(b != 0 for b in data[total_sz:cert_off]):
            return None, [f"{label}: non-zero padding before PE Authenticode table"]
    elif total_sz != len(data):
        return None, [
            f"{label}: Inno Setup TotalSize ({total_sz}) does not match file size ({len(data)}); truncated or tampered"
        ]
    off0 = table["offset0"]
    off1 = table["offset1"]
    off_exe = table["offset_exe"]
    if table["uncompressed_exe"] == 0:
        return None, [f"{label}: Inno Setup SetupEXE size is zero"]
    if (
        off0 < pe_end
        or off1 < pe_end
        or off_exe < pe_end
        or off0 >= total_sz
        or off1 >= total_sz
        or off_exe >= total_sz
        or len({off0, off1, off_exe}) != 3
    ):
        return None, [f"{label}: invalid Inno Setup section offsets"]
    if data[off1 : off1 + 4] != b"zlb\x1a" and data[off1 : off1 + 8] != b"idska32\x1a":
        return None, [f"{label}: missing Inno Setup Setup1 data signature"]
    if off0 + 64 > total_sz:
        return None, [f"{label}: truncated Inno Setup Setup0 banner"]
    banner = data[off0 : off0 + 64]
    ver_match = INNO_VERSION_RE.match(banner)
    if not ver_match:
        return None, [f"{label}: missing Inno Setup Setup Data version banner"]
    maj = int(ver_match.group(1))
    minor = int(ver_match.group(2))
    patch = int(ver_match.group(3) or 0)
    if maj != 6 or minor < 3:
        return None, [
            f"{label}: Inno Setup {maj}.{minor}.{patch} unsupported (requires Inno Setup 6.3+ for x64 metadata)"
        ]
    # Detect Inno 6.4+ 53-byte encryption header right after the 64-byte banner.
    wide_size = table["version"] >= 2
    blk_pos = off0 + 64
    if wide_size and blk_pos + 53 <= total_sz:
        enc_crc = struct.unpack_from("<I", data, blk_pos)[0]
        if (zlib.crc32(data[blk_pos + 4 : blk_pos + 53]) & 0xFFFFFFFF) == enc_crc:
            if data[blk_pos + 4] != 0:
                return None, [
                    f"{label}: encrypted Inno Setup headers are not allowed in public installers"
                ]
            blk_pos += 53
    block0, next_pos, b0_err = _read_inno_block(
        data, blk_pos, total_sz, wide_size=wide_size, decompress=True
    )
    if b0_err or block0 is None:
        return None, [f"{label}: {b0_err}"]
    # Verify Block1 and SetupEXE blocks are intact and non-truncated.
    _, _, b1_err = _read_inno_block(
        data, next_pos, total_sz, wide_size=wide_size, decompress=False
    )
    if b1_err:
        return None, [f"{label}: Block1: {b1_err}"]
    _, exe_end, exe_err = _read_inno_block(
        data, off_exe, total_sz, wide_size=wide_size, decompress=False
    )
    if exe_err:
        return None, [f"{label}: SetupEXE: {exe_err}"]
    if exe_end > total_sz:
        return None, [f"{label}: truncated Inno Setup SetupEXE payload"]
    # Parse UTF-16LE header strings from TSetupHeader (Inno 6.3+: [30]=ArchitecturesAllowed, [31]=ArchitecturesInstallIn64BitMode).
    hdr_strings: list[str] = []
    cur = 0
    for _ in range(32):
        if cur + 4 > len(block0):
            return None, [f"{label}: truncated Inno Setup TSetupHeader string table"]
        slen = struct.unpack_from("<i", block0, cur)[0]
        if slen < 0 or slen > 65536 or slen % 2 != 0 or cur + 4 + slen > len(block0):
            return None, [f"{label}: malformed Inno Setup TSetupHeader string entry"]
        try:
            hdr_strings.append(block0[cur + 4 : cur + 4 + slen].decode("utf-16le"))
        except UnicodeDecodeError:
            return None, [f"{label}: invalid UTF-16LE in Inno Setup TSetupHeader"]
        cur += 4 + slen
    arch_allowed = hdr_strings[30].strip()
    arch_64 = hdr_strings[31].strip()
    if not _inno_arch_is_x64_only(arch_allowed):
        return None, [
            f"{label}: Inno Setup ArchitecturesAllowed={arch_allowed!r} does not target x64 exclusively"
        ]
    if not _inno_arch_is_x64_only(arch_64):
        return None, [
            f"{label}: Inno Setup ArchitecturesInstallIn64BitMode={arch_64!r} does not enforce 64-bit install mode"
        ]
    return {
        "inno_version": f"{maj}.{minor}.{patch}",
        "app_name": hdr_strings[0],
        "app_version": hdr_strings[9],
        "architectures_allowed": arch_allowed,
        "architectures_64bit": arch_64,
        "block0": block0,
        "signed": cert_size > 0,
    }, []


def macho_code_sha256(label: str, data: bytes) -> tuple[str | None, list[str]]:
    """Validate a universal Mach-O (x86_64 + arm64) executable and return its
    code-signature-invariant SHA-256 digest (matches crates/zenithd/src/updates.rs)."""
    if len(data) < 8:
        return None, [f"{label}: truncated Mach-O binary ({len(data)} bytes)"]
    raw_magic = data[:4]
    if raw_magic == b"\xca\xfe\xba\xbe":
        fat_endian = ">"
    elif raw_magic == b"\xbe\xba\xfe\xca":
        fat_endian = "<"
    else:
        return None, [
            f"{label}: expected universal Mach-O fat binary (0xcafebabe), got {raw_magic!r}"
        ]
    nfat = struct.unpack_from(f"{fat_endian}I", data, 4)[0]
    if nfat < 2 or nfat > 16:
        return None, [
            f"{label}: universal Mach-O must contain 2..16 slices, got {nfat}"
        ]
    header_end = 8 + nfat * 20
    if header_end > len(data):
        return None, [f"{label}: truncated universal Mach-O fat header"]
    slices: list[tuple[int, int, int, int]] = []
    seen_cpus: set[int] = set()
    for i in range(nfat):
        cputype, cpusub, off, sz, _align = struct.unpack_from(
            f"{fat_endian}IIIII", data, 8 + i * 20
        )
        if cputype in seen_cpus:
            return None, [f"{label}: duplicate Mach-O CPU slice 0x{cputype:x}"]
        seen_cpus.add(cputype)
        if off < header_end or sz < 32 or off + sz > len(data):
            return None, [f"{label}: truncated or invalid Mach-O slice {i}"]
        slices.append((cputype, cpusub, off, sz))
    if MACHO_CPU_X86_64 not in seen_cpus or MACHO_CPU_ARM64 not in seen_cpus:
        return None, [
            f"{label}: universal Mach-O must include both x86_64 and arm64 slices"
        ]
    # Check non-overlap, zero padding between slices, and exact file end.
    by_off = sorted(slices, key=lambda s: s[2])
    prev_end = header_end
    for _ct, _cs, off, sz in by_off:
        if off < prev_end:
            return None, [f"{label}: overlapping Mach-O fat slices"]
        if any(b != 0 for b in data[prev_end:off]):
            return None, [f"{label}: non-zero padding between Mach-O fat slices"]
        prev_end = off + sz
    if prev_end != len(data):
        return None, [f"{label}: unexpected trailing bytes after last Mach-O fat slice"]

    hasher = hashlib.sha256()
    hasher.update(b"zenith-macho-code-v1\x00")
    hasher.update(struct.pack("<I", nfat))

    for cputype, cpusub, off, sz in sorted(slices, key=lambda s: (s[0], s[1])):
        sl = data[off : off + sz]
        magic, hdr_cpu, hdr_sub, ftype, ncmds, sizeofcmds, flags, _res = (
            struct.unpack_from("<IIIIIIII", sl, 0)
        )
        if magic != MACHO_MH_MAGIC_64:
            return None, [
                f"{label}: Mach-O slice 0x{cputype:x} is not 64-bit little-endian Mach-O"
            ]
        if hdr_cpu != cputype or hdr_sub != cpusub:
            return None, [f"{label}: Mach-O slice header CPU mismatch"]
        if ftype != MACHO_MH_EXECUTE:
            return None, [
                f"{label}: Mach-O slice 0x{cputype:x} filetype {ftype} is not MH_EXECUTE"
            ]
        cmds_end = 32 + sizeofcmds
        if (
            ncmds == 0
            or sizeofcmds == 0
            or cmds_end > len(sl)
            or ncmds > sizeofcmds // 8
        ):
            return None, [f"{label}: truncated or invalid Mach-O load commands"]

        pos = 32
        parsed_cmds: list[tuple[int, bytes]] = []
        text_seg: tuple[int, int, int | None] | None = None
        linkedit_seg: tuple[int, int] | None = None
        other_segs: list[tuple[bytes, int, int]] = []
        file_segs: list[tuple[int, int]] = []
        code_sig: tuple[int, int] | None = None
        pre_sig_le_end = 0

        for _ in range(ncmds):
            if pos + 8 > cmds_end:
                return None, [f"{label}: truncated Mach-O load command header"]
            cmd, cmdsize = struct.unpack_from("<II", sl, pos)
            if cmdsize < 8 or cmdsize % 8 != 0 or pos + cmdsize > cmds_end:
                return None, [f"{label}: invalid Mach-O load command size {cmdsize}"]
            raw_cmd = sl[pos : pos + cmdsize]
            pos += cmdsize
            parsed_cmds.append((cmd, raw_cmd))

            if cmd == MACHO_LC_SEGMENT_64:
                if cmdsize < 72:
                    return None, [f"{label}: truncated LC_SEGMENT_64"]
                segname_raw = raw_cmd[8:24]
                segname_bytes = segname_raw.split(b"\x00", 1)[0]
                segname = segname_bytes.decode("latin1")
                _vmaddr, _vmsize, fileoff, filesize, _mp, _ip, nsects, _sf = (
                    struct.unpack_from("<QQQQIIII", raw_cmd, 24)
                )
                if fileoff + filesize > len(sl):
                    return None, [f"{label}: truncated Mach-O segment {segname!r}"]
                if cmdsize < 72 + nsects * 80:
                    return None, [f"{label}: truncated sections in {segname!r}"]
                if filesize > 0:
                    file_segs.append((fileoff, filesize))
                if segname_bytes == b"__TEXT":
                    if text_seg is not None:
                        return None, [f"{label}: duplicate Mach-O __TEXT segment"]
                    first_sect: int | None = None
                    sp = 72
                    for _s in range(nsects):
                        _saddr, s_size, s_off = struct.unpack_from(
                            "<QQI", raw_cmd, sp + 32
                        )
                        s_flags = struct.unpack_from("<I", raw_cmd, sp + 64)[0]
                        sect_type = s_flags & 0xFF
                        if s_off > 0 and s_size > 0 and sect_type not in (1, 12):
                            if s_off + s_size > fileoff + filesize:
                                return None, [f"{label}: truncated __TEXT section"]
                            if first_sect is None or s_off < first_sect:
                                first_sect = s_off
                        sp += 80
                    text_seg = (fileoff, filesize, first_sect)
                elif segname_bytes == b"__LINKEDIT":
                    if linkedit_seg is not None:
                        return None, [f"{label}: duplicate Mach-O __LINKEDIT segment"]
                    if cmdsize != 72 or nsects != 0:
                        return None, [
                            f"{label}: Mach-O __LINKEDIT must have cmdsize=72 and nsects=0"
                        ]
                    linkedit_seg = (fileoff, filesize)
                else:
                    other_segs.append((segname_raw, fileoff, filesize))
            elif cmd == MACHO_LC_CODE_SIGNATURE:
                if cmdsize != 16 or code_sig is not None:
                    return None, [f"{label}: invalid or duplicate LC_CODE_SIGNATURE"]
                doff, dsz = struct.unpack_from("<II", raw_cmd, 8)
                code_sig = (doff, dsz)
            elif cmd == MACHO_LC_SYMTAB and cmdsize >= 24:
                symoff, nsyms, stroff, strsize = struct.unpack_from("<IIII", raw_cmd, 8)
                if nsyms > 0:
                    pre_sig_le_end = max(pre_sig_le_end, symoff + nsyms * 16)
                if strsize > 0:
                    pre_sig_le_end = max(pre_sig_le_end, stroff + strsize)
            elif cmd == MACHO_LC_DYSYMTAB and cmdsize >= 80:
                (
                    tocoff,
                    ntoc,
                    modoff,
                    nmod,
                    extrefoff,
                    nextref,
                    indoff,
                    nind,
                    extreloff,
                    nextrel,
                    locreloff,
                    nlocrel,
                ) = struct.unpack_from("<12I", raw_cmd, 32)
                for tab_off, tab_cnt, elem_sz in [
                    (tocoff, ntoc, 8),
                    (modoff, nmod, 56),
                    (extrefoff, nextref, 4),
                    (indoff, nind, 4),
                    (extreloff, nextrel, 8),
                    (locreloff, nlocrel, 8),
                ]:
                    if tab_cnt > 0:
                        pre_sig_le_end = max(
                            pre_sig_le_end, tab_off + tab_cnt * elem_sz
                        )
            elif cmd in (MACHO_LC_DYLD_INFO, MACHO_LC_DYLD_INFO_ONLY) and cmdsize >= 48:
                vals = struct.unpack_from("<10I", raw_cmd, 8)
                for k in range(0, 10, 2):
                    if vals[k + 1] > 0:
                        pre_sig_le_end = max(pre_sig_le_end, vals[k] + vals[k + 1])
            elif (
                cmd
                in (
                    MACHO_LC_FUNCTION_STARTS,
                    MACHO_LC_DATA_IN_CODE,
                    MACHO_LC_DYLIB_CODE_SIGN_DRS,
                    MACHO_LC_DYLD_EXPORTS_TRIE,
                    MACHO_LC_DYLD_CHAINED_FIXUPS,
                )
                and cmdsize >= 16
            ):
                doff, dsz = struct.unpack_from("<II", raw_cmd, 8)
                if dsz > 0:
                    pre_sig_le_end = max(pre_sig_le_end, doff + dsz)

        if pos != cmds_end:
            return None, [f"{label}: Mach-O load commands did not fill sizeofcmds"]
        if text_seg is None:
            return None, [f"{label}: Mach-O slice missing __TEXT segment"]
        t_off, t_sz, first_sect_off = text_seg
        if (
            t_off != 0
            or first_sect_off is None
            or first_sect_off < cmds_end
            or first_sect_off > t_sz
        ):
            return None, [f"{label}: invalid Mach-O __TEXT layout"]
        if any(b != 0 for b in sl[cmds_end:first_sect_off]):
            return None, [f"{label}: non-zero bytes in Mach-O header padding"]

        # Verify file-backed segments are non-overlapping, zero-padded in gaps, and cover the slice.
        file_segs.sort(key=lambda s: s[0])
        seg_cursor = 0
        for s_off, s_sz in file_segs:
            if s_off < seg_cursor:
                return None, [f"{label}: overlapping Mach-O file-backed segments"]
            if any(b != 0 for b in sl[seg_cursor:s_off]):
                return None, [
                    f"{label}: non-zero unmapped bytes between Mach-O segments"
                ]
            seg_cursor = s_off + s_sz
        if seg_cursor != len(sl):
            return None, [f"{label}: unmapped trailing bytes after last Mach-O segment"]

        if code_sig is not None:
            cs_off, cs_sz = code_sig
            if cs_sz == 0 or cs_off + cs_sz != len(sl):
                return None, [
                    f"{label}: Mach-O LC_CODE_SIGNATURE does not terminate slice cleanly"
                ]
            if linkedit_seg is None:
                return None, [
                    f"{label}: Mach-O LC_CODE_SIGNATURE requires __LINKEDIT segment"
                ]
            le_off, le_sz = linkedit_seg
            if cs_off < le_off or cs_off + cs_sz > le_off + le_sz:
                return None, [f"{label}: LC_CODE_SIGNATURE outside __LINKEDIT"]
            le_tail_base = max(le_off, pre_sig_le_end)
            if le_tail_base > cs_off or cs_off - le_tail_base > 16:
                return None, [f"{label}: unexpected gap before LC_CODE_SIGNATURE"]
            if any(b != 0 for b in sl[le_tail_base:cs_off]):
                return None, [f"{label}: non-zero padding before LC_CODE_SIGNATURE"]
        elif linkedit_seg is not None:
            le_off, le_sz = linkedit_seg
            le_end = le_off + le_sz
            le_tail_base = max(le_off, pre_sig_le_end)
            if le_tail_base > le_end or le_end - le_tail_base > 16:
                return None, [
                    f"{label}: unexpected trailing data in unsigned __LINKEDIT"
                ]
            if any(b != 0 for b in sl[le_tail_base:le_end]):
                return None, [f"{label}: non-zero padding at end of __LINKEDIT"]

        hasher.update(b"slice\x00")
        hasher.update(struct.pack("<IIII", cputype, cpusub, ftype, flags))
        for cmd, raw_cmd in parsed_cmds:
            if cmd == MACHO_LC_CODE_SIGNATURE:
                continue
            if (
                cmd == MACHO_LC_SEGMENT_64
                and raw_cmd[8:24].split(b"\x00", 1)[0] == b"__LINKEDIT"
            ):
                hasher.update(b"linkedit-cmd\x00")
                hasher.update(raw_cmd[0:32])
                hasher.update(raw_cmd[40:48])
                hasher.update(raw_cmd[56:72])
            else:
                hasher.update(b"cmd\x00")
                hasher.update(struct.pack("<I", len(raw_cmd)))
                hasher.update(raw_cmd)
        hasher.update(b"text\x00")
        hasher.update(struct.pack("<QQ", first_sect_off, t_sz - first_sect_off))
        hasher.update(sl[first_sect_off:t_sz])
        for segname_raw, s_off, s_sz in other_segs:
            if s_sz > 0:
                hasher.update(b"seg\x00")
                hasher.update(segname_raw)
                hasher.update(struct.pack("<Q", s_sz))
                hasher.update(sl[s_off : s_off + s_sz])
        if linkedit_seg is not None:
            le_off, _le_sz = linkedit_seg
            le_payload_end = max(le_off, pre_sig_le_end)
            hasher.update(b"linkedit\x00")
            hasher.update(struct.pack("<Q", le_payload_end - le_off))
            hasher.update(sl[le_off:le_payload_end])

    return hasher.hexdigest(), []


def validate_binary_bytes(label: str, data: bytes, binary_format: str) -> list[str]:
    """Validate executable/installer container headers, target architecture and non-truncation."""
    if binary_format == "elf-x86_64":
        if len(data) < 64:
            return [f"{label}: truncated ELF binary ({len(data)} bytes)"]
        if data[:4] != b"\x7fELF":
            return [f"{label}: expected ELF executable, got {data[:4]!r}"]
        if data[4] != 2 or data[5] != 1:
            return [f"{label}: expected 64-bit little-endian ELF"]
        e_type = int.from_bytes(data[16:18], "little")
        if e_type not in (2, 3):
            return [
                f"{label}: ELF type 0x{e_type:x} is not an executable (expected ET_EXEC or ET_DYN)"
            ]
        machine = int.from_bytes(data[18:20], "little")
        if machine != 0x3E:
            return [
                f"{label}: ELF architecture 0x{machine:x} does not match x86_64 (0x3e)"
            ]
        e_phoff = int.from_bytes(data[32:40], "little")
        e_shoff = int.from_bytes(data[40:48], "little")
        e_phentsize = int.from_bytes(data[54:56], "little")
        e_phnum = int.from_bytes(data[56:58], "little")
        e_shentsize = int.from_bytes(data[58:60], "little")
        e_shnum = int.from_bytes(data[60:62], "little")
        if e_phnum == 0 and e_shnum == 0:
            return [f"{label}: ELF has neither program headers nor section headers"]
        if e_phnum > 0:
            if e_phentsize < 56 or e_phoff + e_phentsize * e_phnum > len(data):
                return [f"{label}: truncated ELF program header table"]
            for idx in range(e_phnum):
                off = e_phoff + idx * e_phentsize
                p_type = int.from_bytes(data[off : off + 4], "little")
                p_offset = int.from_bytes(data[off + 8 : off + 16], "little")
                p_filesz = int.from_bytes(data[off + 32 : off + 40], "little")
                if p_type == 1 and p_offset + p_filesz > len(data):
                    return [f"{label}: truncated ELF PT_LOAD segment {idx}"]
        if e_shnum > 0 and (
            e_shentsize < 64 or e_shoff + e_shentsize * e_shnum > len(data)
        ):
            return [f"{label}: truncated ELF section header table"]
        return []

    if binary_format == "pe-x86_64":
        allow_dll = label.lower().endswith(".dll")
        _, errs = _parse_pe_container(
            label, data, allow_pe32=False, allow_dll=allow_dll
        )
        return errs

    if binary_format == "inno-setup-x64":
        _, errs = inspect_inno_setup_x64(label, data)
        return errs

    if binary_format == "macho-universal":
        _, errs = macho_code_sha256(label, data)
        return errs

    if binary_format == "dmg":
        if len(data) < 512:
            return [f"{label}: truncated macOS disk image ({len(data)} bytes)"]
        koly = data[-512:]
        if koly[:4] != b"koly":
            return [f"{label}: missing UDIF koly trailer (truncated or invalid DMG)"]
        ver, hdr_sz = struct.unpack_from(">II", koly, 4)
        df_off, df_len = struct.unpack_from(">QQ", koly, 24)
        xml_off, xml_len = struct.unpack_from(">QQ", koly, 216)
        body_len = len(data) - 512
        if ver != 4 or hdr_sz != 512:
            return [
                f"{label}: invalid UDIF koly header (version={ver}, header_size={hdr_sz})"
            ]
        if df_off + df_len > body_len or xml_len == 0 or xml_off + xml_len > body_len:
            return [f"{label}: truncated UDIF DMG forks or XML plist bounds"]
        return []

    return [f"{label}: unknown binary_format {binary_format!r}"]


def _verify_native_version(
    binary: Path, expected_name: str, expected_version: str
) -> list[str]:
    """Run `<binary> --version` on a matching host OS/arch and verify output."""
    if not os.access(binary, os.X_OK):
        chmod_exec(binary)
    run_env = {"PATH": os.environ.get("PATH", "/usr/bin:/bin"), "LC_ALL": "C"}
    if sys.platform in ("win32", "cygwin"):
        for key in ("SystemRoot", "WINDIR"):
            if key in os.environ:
                run_env[key] = os.environ[key]
    try:
        run = subprocess.run(
            [str(binary), "--version"],
            capture_output=True,
            text=True,
            timeout=10,
            check=False,
            env=run_env,
        )
    except (OSError, subprocess.SubprocessError) as exc:
        return [f"{binary.name}: could not run --version ({exc})"]
    if run.returncode != 0:
        detail = (run.stderr or run.stdout).strip()[:120]
        return [
            f"{binary.name}: --version exited {run.returncode}"
            + (f" ({detail})" if detail else "")
        ]
    got = run.stdout.strip()
    want = f"{expected_name} {expected_version}"
    if got != want:
        return [f"{binary.name}: --version reported {got!r}, expected {want!r}"]
    return []


def audit_updater_readiness(repo: Repo, spec: dict[str, Any]) -> list[str]:
    """Verify the repo ships declarative host update metadata and local shell UI."""
    problems: list[str] = []
    for rel in spec.get("required_updater_files", []):
        if not (repo.root / rel).is_file():
            problems.append(f"missing host updater file {rel}")
    updates_path = repo.root / "crates" / "zenithd" / "registry" / "updates.json"
    if updates_path.is_file():
        try:
            doc = json.loads(updates_path.read_text("utf-8"))
        except (OSError, ValueError) as exc:
            problems.append(
                f"crates/zenithd/registry/updates.json: invalid JSON ({exc})"
            )
        else:
            if doc.get("product") != spec.get("project", "Zenith"):
                problems.append("updates.json: product mismatch")
            repo_slug = spec.get("repo", "TANK-12/Zenith")
            if doc.get("repo") != repo_slug:
                problems.append("updates.json: repo mismatch")
            manifest_url = str(doc.get("manifest_url", ""))
            if not manifest_url.startswith(f"https://github.com/{repo_slug}/releases/"):
                problems.append(
                    f"updates.json: manifest_url {manifest_url!r} does not match repo {repo_slug!r}"
                )
            prefixes = doc.get("allowed_url_prefixes", [])
            want_prefix = f"https://github.com/{repo_slug}/releases/download/"
            if not isinstance(prefixes, list) or want_prefix not in prefixes:
                problems.append(
                    f"updates.json: allowed_url_prefixes missing {want_prefix!r}"
                )
            channels = {
                c.get("id"): c
                for c in doc.get("channels", [])
                if isinstance(c, dict) and isinstance(c.get("id"), str)
            }
            all_expected: dict[str, dict[str, Any]] = {}
            all_expected.update(spec.get("targets", {}))
            all_expected.update(spec.get("external_targets", {}))
            all_expected.update(spec.get("managed_channels", {}))
            missing_ids = sorted(set(all_expected.keys()) - set(channels.keys()))
            if missing_ids:
                problems.append(
                    "updates.json: missing delivery channels: " + ", ".join(missing_ids)
                )
            for cid, cspec in all_expected.items():
                if cid not in channels:
                    continue
                ch = channels[cid]
                for field in ("os", "arch"):
                    if ch.get(field) != cspec.get(field):
                        problems.append(
                            f"updates.json: channel {cid!r} {field} is {ch.get(field)!r}, expected {cspec.get(field)!r}"
                        )
                if "format" in cspec and ch.get("format") != cspec["format"]:
                    problems.append(
                        f"updates.json: channel {cid!r} format is {ch.get('format')!r}, expected {cspec['format']!r}"
                    )
                if (
                    "binary_format" in cspec
                    and ch.get("binary_format") != cspec["binary_format"]
                ):
                    problems.append(
                        f"updates.json: channel {cid!r} binary_format is {ch.get('binary_format')!r}, "
                        f"expected {cspec['binary_format']!r}"
                    )
                prov_bins = cspec.get("provenance_binaries")
                if isinstance(prov_bins, dict):
                    if prov_bins.get("zenith-host") and ch.get(
                        "host_rel"
                    ) != prov_bins.get("zenith-host"):
                        problems.append(
                            f"updates.json: channel {cid!r} host_rel is {ch.get('host_rel')!r}, "
                            f"expected {prov_bins['zenith-host']!r}"
                        )
                    if prov_bins.get("zenithd") and ch.get(
                        "daemon_rel"
                    ) != prov_bins.get("zenithd"):
                        problems.append(
                            f"updates.json: channel {cid!r} daemon_rel is {ch.get('daemon_rel')!r}, "
                            f"expected {prov_bins['zenithd']!r}"
                        )
                if (
                    "expected_installer_files" in cspec
                    and ch.get("expected_installer_files")
                    != cspec["expected_installer_files"]
                ):
                    problems.append(
                        f"updates.json: channel {cid!r} expected_installer_files is "
                        f"{ch.get('expected_installer_files')!r}, "
                        f"expected {cspec['expected_installer_files']!r}"
                    )
    careful_path = repo.root / "crates" / "zenithd" / "registry" / "careful.json"
    if not careful_path.is_file():
        problems.append("missing crates/zenithd/registry/careful.json")
    else:
        try:
            careful_doc = json.loads(careful_path.read_text("utf-8"))
        except (OSError, ValueError) as exc:
            problems.append(
                f"crates/zenithd/registry/careful.json: invalid JSON ({exc})"
            )
        else:
            careful_routes = {
                r for r in careful_doc.get("routes", []) if isinstance(r, str)
            }
            for req_path in ("/api/updates/apply", "/api/updates/rollback"):
                if req_path not in careful_routes:
                    problems.append(f"careful.json: missing update route {req_path!r}")
    actions_path = repo.root / "crates" / "zenithd" / "registry" / "actions.json"
    if actions_path.is_file():
        try:
            actions_doc = json.loads(actions_path.read_text("utf-8"))
        except (OSError, ValueError) as exc:
            problems.append(
                f"crates/zenithd/registry/actions.json: invalid JSON ({exc})"
            )
        else:
            updates_action = next(
                (
                    a
                    for a in actions_doc.get("actions", [])
                    if isinstance(a, dict) and a.get("id") == "updates"
                ),
                None,
            )
            if updates_action is None:
                problems.append("actions.json: missing distinct 'updates' Ask action")
            elif updates_action.get("local_only") is not True:
                problems.append(
                    "actions.json: 'updates' action must set local_only true"
                )
    return problems


def audit_repo(repo: Repo) -> list[str]:
    """Scan tracked and unignored files, updater readiness, and git history."""
    spec = repo.registry("release")
    _, problems = read_version(repo, spec)
    for rel in spec.get("ship", []):
        if not (repo.root / rel).exists():
            problems.append(f"missing shipped path {rel}")
    problems.extend(audit_updater_readiness(repo, spec))
    patterns = compiled_forbid(spec)
    listed = subprocess.run(
        [
            "git",
            "-C",
            str(repo.root),
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ],
        capture_output=True,
        check=False,
    )
    if listed.returncode != 0:
        return [*problems, "git ls-files failed"]
    for raw_path in listed.stdout.split(b"\0"):
        if not raw_path:
            continue
        rel = raw_path.decode("utf-8", errors="replace")
        path = repo.root / rel
        if path.is_file():
            problems.extend(scan_bytes(rel, path.read_bytes(), patterns))
    log = subprocess.run(
        [
            "git",
            "-C",
            str(repo.root),
            "log",
            "--all",
            "--format=fuller",
            "-p",
            "--text",
        ],
        capture_output=True,
        check=False,
    )
    if log.returncode == 0:
        problems.extend(scan_bytes("git history", log.stdout, patterns))
    elif b"does not have any commits yet" not in log.stderr:
        problems.append("git log failed")
    tags = subprocess.run(
        [
            "git",
            "-C",
            str(repo.root),
            "for-each-ref",
            "refs/tags",
            "--format=%(refname) %(taggername) %(taggeremail) %(contents)",
        ],
        capture_output=True,
        check=False,
    )
    if tags.returncode == 0 and tags.stdout:
        problems.extend(scan_bytes("git tags", tags.stdout, patterns))
    return problems


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def copy_entry(src: Path, dst: Path) -> None:
    if src.is_dir():
        for root, dirs, files in os.walk(src):
            dirs[:] = sorted(
                d for d in dirs if not d.startswith(".") and d != "__pycache__"
            )
            rel = Path(root).relative_to(src)
            (dst / rel).mkdir(parents=True, exist_ok=True)
            for name in sorted(files):
                if name.startswith(".") or name.endswith(".pyc"):
                    continue
                shutil.copy2(Path(root) / name, dst / rel / name)
    else:
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(src, dst)


def chmod_exec(path: Path) -> None:
    mode = path.stat().st_mode
    path.chmod(mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)


def _clean_tarinfo(ti: tarfile.TarInfo) -> tarfile.TarInfo:
    ti.uid = 0
    ti.gid = 0
    ti.uname = "root"
    ti.gname = "root"
    return ti


def write_archive(stage_top: Path, archive: Path, fmt: str) -> None:
    if archive.exists():
        archive.unlink()
    if fmt == "tar.gz":
        with tarfile.open(archive, "w:gz") as tf:
            for item in sorted(stage_top.rglob("*")):
                arcname = f"{stage_top.name}/{item.relative_to(stage_top).as_posix()}"
                tf.add(item, arcname=arcname, recursive=False, filter=_clean_tarinfo)
    elif fmt == "zip":
        with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as zf:
            for item in sorted(stage_top.rglob("*")):
                if item.is_file():
                    arcname = (
                        f"{stage_top.name}/{item.relative_to(stage_top).as_posix()}"
                    )
                    zf.write(item, arcname=arcname)
    else:
        raise ValueError(f"unsupported archive format {fmt!r}")


def _all_targets(spec: dict[str, Any]) -> dict[str, dict[str, Any]]:
    merged: dict[str, dict[str, Any]] = {}
    merged.update(spec.get("targets", {}))
    merged.update(spec.get("external_targets", {}))
    return merged


def _resolve_source_binary(
    bin_dir: Path, src_name: str, target: dict[str, Any]
) -> Path | None:
    direct = bin_dir / src_name
    if direct.is_file():
        return direct
    for alias in target.get("bin_aliases", {}).get(src_name, []):
        alt = bin_dir / alias
        if alt.is_file():
            return alt
    return None


def _compute_binary_digest(
    label: str, path: Path, digest_mode: str
) -> tuple[str | None, list[str]]:
    if digest_mode == "sha256":
        return sha256_file(path), []
    if digest_mode == "macho-code-sha256":
        return macho_code_sha256(label, path.read_bytes())
    return None, [f"{label}: unsupported binary_digest_mode {digest_mode!r}"]


def _render_info_plist(bundle: dict[str, Any], version: str) -> str:
    esc = xml_escape
    icon_entry = ""
    if bundle.get("icon_file"):
        icon_entry = (
            "  <key>CFBundleIconFile</key>\n"
            f"  <string>{esc(str(bundle['icon_file']))}</string>\n"
        )
    return (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" '
        '"http://www.apple.com/DTDs/PropertyList-1.0.dtd">\n'
        '<plist version="1.0">\n'
        "<dict>\n"
        "  <key>CFBundleDevelopmentRegion</key>\n"
        "  <string>en</string>\n"
        "  <key>CFBundleDisplayName</key>\n"
        f"  <string>{esc(str(bundle.get('display_name', 'Zenith')))}</string>\n"
        "  <key>CFBundleExecutable</key>\n"
        f"  <string>{esc(str(bundle.get('executable', 'zenith')))}</string>\n"
        "  <key>CFBundleIdentifier</key>\n"
        f"  <string>{esc(str(bundle.get('identifier', 'app.openzenith.Zenith')))}</string>\n"
        "  <key>CFBundleInfoDictionaryVersion</key>\n"
        "  <string>6.0</string>\n"
        "  <key>CFBundleName</key>\n"
        f"  <string>{esc(str(bundle.get('name', 'Zenith')))}</string>\n"
        "  <key>CFBundlePackageType</key>\n"
        "  <string>APPL</string>\n"
        "  <key>CFBundleShortVersionString</key>\n"
        f"  <string>{esc(version)}</string>\n"
        "  <key>CFBundleVersion</key>\n"
        f"  <string>{esc(version)}</string>\n"
        f"{icon_entry}"
        "  <key>LSApplicationCategoryType</key>\n"
        f"  <string>{esc(str(bundle.get('category', 'public.app-category.utilities')))}</string>\n"
        "  <key>LSMinimumSystemVersion</key>\n"
        f"  <string>{esc(str(bundle.get('min_system_version', '12.0')))}</string>\n"
        "  <key>NSHighResolutionCapable</key>\n"
        "  <true/>\n"
        "</dict>\n"
        "</plist>\n"
    )


def _provenance_record(
    *,
    project: str,
    repo_slug: str,
    version: str,
    channel: str,
    visibility: str,
    target_name: str,
    target: dict[str, Any],
    top: Path,
    manifest_url: str | None = None,
) -> tuple[dict[str, Any] | None, list[str]]:
    digest_mode = str(target.get("binary_digest_mode", "sha256"))
    if digest_mode not in SAFE_DIGEST_MODES:
        return None, [f"unsupported binary_digest_mode {digest_mode!r}"]
    if digest_mode == "macho-code-sha256" and target.get("os") != "macos":
        return None, ["macho-code-sha256 is only valid for macOS targets"]
    prov_bins: dict[str, str] = {}
    errors: list[str] = []
    for role, rel in sorted(target.get("provenance_binaries", {}).items()):
        digest, derr = _compute_binary_digest(rel, top / rel, digest_mode)
        if derr or digest is None:
            errors.extend(derr)
            continue
        prov_bins[role] = digest
    if errors:
        return None, errors
    seed = "|".join(
        [
            project,
            version,
            channel,
            visibility,
            target_name,
            digest_mode,
            *(f"{k}={v}" for k, v in sorted(prov_bins.items())),
        ]
    )
    build_id = sha256_bytes(seed.encode("utf-8"))[:16]
    rec: dict[str, Any] = {
        "schema": 1,
        "product": project,
        "version": version,
        "channel": channel,
        "target": target_name,
        "os": target["os"],
        "arch": target["arch"],
        "visibility": visibility,
        "repo": repo_slug,
        "binary_digest_mode": digest_mode,
        "binaries": prov_bins,
        "build_id": build_id,
    }
    if manifest_url:
        rec["manifest_url"] = manifest_url
    return rec, []


def update_manifest(
    out_dir: Path,
    version: str,
    license_id: str | None,
    target_name: str,
    target: dict[str, Any],
    archive: Path,
    *,
    project: str = "Zenith",
    repo_slug: str = "TANK-12/Zenith",
    visibility: str = "public",
) -> list[str]:
    """Update release-manifest.json and SHA256SUMS, refusing mixed or stale versions."""
    manifest_path = out_dir / "release-manifest.json"
    if manifest_path.is_file():
        try:
            doc = json.loads(manifest_path.read_text("utf-8"))
        except (OSError, ValueError) as exc:
            return [f"{manifest_path}: invalid JSON ({exc})"]
        if not isinstance(doc, dict):
            return [f"{manifest_path}: root must be a JSON object"]
        if doc.get("project") != project:
            return [
                f"{manifest_path}: project is {doc.get('project')!r}, expected {project!r}"
            ]
        existing_version = doc.get("version")
        if existing_version != version:
            return [
                (
                    f"{manifest_path}: existing manifest is for version {existing_version!r}, "
                    f"cannot mix with {version!r}; use a fresh output folder"
                )
            ]
        existing_vis = doc.get("visibility")
        if existing_vis and existing_vis != visibility:
            return [
                (
                    f"{manifest_path}: existing visibility is {existing_vis!r}, "
                    f"cannot mix with {visibility!r}"
                )
            ]
        raw_files = doc.get("files", [])
        if not isinstance(raw_files, list):
            return [f"{manifest_path}: files must be a list"]
        seen_existing_targets: set[str] = set()
        seen_existing_names: set[str] = set()
        for existing in raw_files:
            if not isinstance(existing, dict):
                return [f"{manifest_path}: malformed file entry"]
            ex_target = str(existing.get("target", ""))
            ex_name = str(existing.get("name", ""))
            if ex_target in seen_existing_targets:
                return [f"{manifest_path}: pre-existing duplicate target {ex_target!r}"]
            if ex_name in seen_existing_names:
                return [
                    f"{manifest_path}: pre-existing duplicate file name {ex_name!r}"
                ]
            seen_existing_targets.add(ex_target)
            seen_existing_names.add(ex_name)
            if version not in ex_name:
                return [
                    f"{manifest_path}: stale entry {ex_name!r} does not match version {version!r}"
                ]
    else:
        doc = {
            "project": project,
            "version": version,
            "date": dt.date.today().isoformat(),
            "release_notes": "docs/RELEASE-NOTES.md",
            "repo": repo_slug,
            "visibility": visibility,
            "tag": f"v{version}",
            "files": [],
        }

    doc["version"] = version
    doc["repo"] = repo_slug
    doc["visibility"] = visibility
    doc["tag"] = f"v{version}"
    if visibility == "public":
        doc["release_url"] = f"https://github.com/{repo_slug}/releases/tag/v{version}"
    if license_id:
        doc["license"] = license_id

    digest = sha256_file(archive)
    entry: dict[str, Any] = {
        "target": target_name,
        "os": target["os"],
        "arch": target["arch"],
        "name": archive.name,
        "label": target.get("label", target_name),
        "primary": bool(target.get("primary", False)),
        "size_bytes": archive.stat().st_size,
        "sha256": digest,
    }
    if visibility == "public":
        asset_url = f"https://github.com/{repo_slug}/releases/download/v{version}/{archive.name}"
        entry["asset_url"] = asset_url
        entry["url"] = asset_url

    files = [
        f
        for f in doc.get("files", [])
        if f.get("name") != archive.name and f.get("target") != target_name
    ]
    files.append(entry)
    files.sort(key=lambda f: f["name"])
    doc["files"] = files
    manifest_path.write_text(json.dumps(doc, indent=2) + "\n", encoding="utf-8")
    sums = [f"{f['sha256']}  {f['name']}" for f in files]
    (out_dir / "SHA256SUMS").write_text("\n".join(sums) + "\n", encoding="utf-8")
    return []


def _check_safe_member_path(name: str, expected_top: str) -> str | None:
    if not name or "\x00" in name:
        return f"unsafe empty or NUL archive member {name!r}"
    if name.startswith(("/", "\\")) or "\\" in name:
        return f"unsafe absolute or backslash archive member {name!r}"
    parts = Path(name).parts
    if not parts or any(p in ("..", "") for p in parts) or ":" in parts[0]:
        return f"unsafe archive traversal member {name!r}"
    if parts[0] != expected_top:
        return f"archive member {name!r} outside expected top folder {expected_top!r}"
    return None


def _verify_bundle_contents(
    label: str,
    members: dict[str, bytes],
    expected_top: str,
    expected_version: str,
    target_name: str,
    target: dict[str, Any],
    spec: dict[str, Any],
    expected_visibility: str | None,
) -> list[str]:
    problems: list[str] = []
    prov_rel = str(target.get("provenance_rel", "zenith-release.json"))
    res_rel = str(target.get("resources_rel", "")).strip("/")
    prov_key = f"{expected_top}/{prov_rel}"
    if prov_key not in members:
        return [f"{label}: missing packaged provenance record {prov_key}"]
    try:
        prov = json.loads(members[prov_key].decode("utf-8"))
    except (UnicodeDecodeError, ValueError) as exc:
        return [f"{label}: malformed zenith-release.json ({exc})"]
    if not isinstance(prov, dict):
        return [f"{label}: zenith-release.json must be a JSON object"]
    checks = [
        ("schema", 1),
        ("product", spec.get("project", "Zenith")),
        ("version", expected_version),
        ("target", target_name),
        ("os", target["os"]),
        ("arch", target["arch"]),
        ("repo", spec.get("repo", "TANK-12/Zenith")),
    ]
    for key, want in checks:
        if prov.get(key) != want:
            problems.append(
                f"{label}: zenith-release.json {key} is {prov.get(key)!r}, expected {want!r}"
            )
    vis = prov.get("visibility")
    if vis not in SAFE_VISIBILITIES:
        problems.append(f"{label}: zenith-release.json invalid visibility {vis!r}")
    if expected_visibility and vis != expected_visibility:
        problems.append(
            f"{label}: zenith-release.json visibility is {vis!r}, "
            f"expected {expected_visibility!r}"
        )
    if prov.get("channel") not in SAFE_CHANNELS:
        problems.append(
            f"{label}: zenith-release.json unknown channel {prov.get('channel')!r}"
        )
    if prov.get("channel") == "private" and vis == "public":
        problems.append(
            f"{label}: private channel provenance must not carry public visibility"
        )
    if vis == "public" and prov.get("manifest_url"):
        problems.append(f"{label}: public provenance must not override manifest_url")
    elif prov.get("manifest_url") is not None:
        m_url = prov.get("manifest_url")
        if not isinstance(m_url, str) or not _is_valid_https_url(m_url):
            problems.append(
                f"{label}: zenith-release.json manifest_url {m_url!r} must be a valid https:// URL"
            )
    want_mode = str(target.get("binary_digest_mode", "sha256"))
    got_mode = str(prov.get("binary_digest_mode", "sha256"))
    if got_mode != want_mode:
        problems.append(
            f"{label}: zenith-release.json binary_digest_mode is {got_mode!r}, expected {want_mode!r}"
        )
    payload_fmt = str(target.get("payload_binary_format", target["binary_format"]))
    bin_hashes = prov.get("binaries")
    if not isinstance(bin_hashes, dict):
        problems.append(f"{label}: zenith-release.json missing binaries digest map")
    else:
        for role, rel in target.get("provenance_binaries", {}).items():
            full = f"{expected_top}/{rel}"
            if full not in members:
                problems.append(f"{label}: missing binary {full}")
                continue
            if got_mode == "macho-code-sha256":
                got_hash, m_errs = macho_code_sha256(f"{label}:{rel}", members[full])
                problems.extend(m_errs)
            else:
                got_hash = sha256_bytes(members[full])
                problems.extend(
                    validate_binary_bytes(f"{label}:{rel}", members[full], payload_fmt)
                )
            if got_hash is not None and bin_hashes.get(role) != got_hash:
                problems.append(
                    f"{label}: provenance digest mismatch for {role} ({rel})"
                )
    for req_rel in spec.get("required_updater_files", []):
        rel_path = f"{res_rel}/{req_rel}" if res_rel else req_rel
        if f"{expected_top}/{rel_path}" not in members:
            problems.append(f"{label}: missing updater file {rel_path}")
    return problems


def verify_archive(
    archive: Path,
    *,
    expected_version: str,
    target_name: str,
    target: dict[str, Any],
    spec: dict[str, Any],
    expected_visibility: str | None = None,
) -> list[str]:
    """Verify archive safety, provenance record, binary headers and updater files."""
    fmt = target["format"]
    top = target.get("top", "").replace("{version}", expected_version)
    if fmt == "exe":
        data = archive.read_bytes()
        bin_fmt = target["binary_format"]
        if bin_fmt == "inno-setup-x64":
            meta, errs = inspect_inno_setup_x64(archive.name, data)
            if errs or meta is None:
                return errs
            problems: list[str] = []
            want_product = str(spec.get("project", "Zenith"))
            if meta["app_name"] != want_product:
                problems.append(
                    f"{archive.name}: Inno Setup AppName is {meta['app_name']!r}, expected {want_product!r}"
                )
            if meta["app_version"] != expected_version:
                problems.append(
                    f"{archive.name}: Inno Setup AppVersion is {meta['app_version']!r}, expected {expected_version!r}"
                )
            for req_entry in target.get("expected_installer_files", []):
                if not _inno_block0_has_utf16_str(meta["block0"], req_entry):
                    problems.append(
                        f"{archive.name}: Inno Setup Setup0 missing expected payload entry {req_entry!r}"
                    )
            return problems
        return validate_binary_bytes(archive.name, data, bin_fmt)
    if fmt == "dmg":
        return validate_binary_bytes(
            archive.name, archive.read_bytes(), target["binary_format"]
        )
    members: dict[str, bytes] = {}
    seen_members: set[str] = set()
    problems: list[str] = []
    if fmt == "tar.gz":
        try:
            with tarfile.open(archive, "r:gz") as tf:
                for ti in tf.getmembers():
                    err = _check_safe_member_path(ti.name, top)
                    if err:
                        problems.append(f"{archive.name}: {err}")
                        continue
                    norm_name = "/".join(Path(ti.name).parts)
                    if norm_name in seen_members:
                        problems.append(
                            f"{archive.name}: duplicate archive member {ti.name!r}"
                        )
                        continue
                    seen_members.add(norm_name)
                    if ti.issym() or ti.islnk() or not (ti.isfile() or ti.isdir()):
                        problems.append(
                            f"{archive.name}: unsafe non-regular archive member {ti.name!r}"
                        )
                        continue
                    if ti.isfile():
                        fh = tf.extractfile(ti)
                        if fh is not None:
                            members[norm_name] = fh.read()
        except (OSError, tarfile.TarError) as exc:
            return [f"{archive.name}: unreadable tar.gz ({exc})"]
    elif fmt == "zip":
        try:
            with zipfile.ZipFile(archive, "r") as zf:
                for info in zf.infolist():
                    err = _check_safe_member_path(info.filename, top)
                    if err:
                        problems.append(f"{archive.name}: {err}")
                        continue
                    norm_name = "/".join(Path(info.filename).parts)
                    if norm_name in seen_members:
                        problems.append(
                            f"{archive.name}: duplicate archive member {info.filename!r}"
                        )
                        continue
                    seen_members.add(norm_name)
                    mode_type = stat.S_IFMT(info.external_attr >> 16)
                    if mode_type and mode_type not in (stat.S_IFREG, stat.S_IFDIR):
                        problems.append(
                            f"{archive.name}: unsafe non-regular archive member {info.filename!r}"
                        )
                        continue
                    if not info.is_dir():
                        members[norm_name] = zf.read(info.filename)
        except (OSError, zipfile.BadZipFile) as exc:
            return [f"{archive.name}: unreadable zip ({exc})"]
    else:
        return [f"{archive.name}: unsupported format {fmt!r}"]
    if problems:
        return problems
    return _verify_bundle_contents(
        archive.name,
        members,
        top,
        expected_version,
        target_name,
        target,
        spec,
        expected_visibility,
    )


def verify_manifest(
    repo: Repo,
    manifest_path: Path,
    *,
    check_files: bool = True,
    allow_partial: bool = False,
    expected_version: str | None = None,
) -> list[str]:
    """Verify release-manifest.json, SHA256SUMS and release archives beside it."""
    spec = repo.registry("release")
    problems: list[str] = []
    if not manifest_path.is_file():
        return [f"missing manifest {manifest_path}"]
    try:
        doc = json.loads(manifest_path.read_text("utf-8"))
    except (OSError, ValueError) as exc:
        return [f"{manifest_path}: invalid JSON ({exc})"]
    if not isinstance(doc, dict):
        return [f"{manifest_path}: root must be a JSON object"]

    project = spec.get("project", "Zenith")
    repo_slug = spec.get("repo", "TANK-12/Zenith")
    if doc.get("project") != project:
        problems.append(
            f"manifest project is {doc.get('project')!r}, expected {project!r}"
        )
    version = str(doc.get("version", ""))
    if not SEMVER_RE.fullmatch(version):
        problems.append(f"manifest invalid version {version!r}")
        return problems
    if expected_version and version != expected_version:
        problems.append(
            f"manifest version is {version!r}, expected {expected_version!r}"
        )
    tag = doc.get("tag")
    if tag is not None and tag != f"v{version}":
        problems.append(f"manifest tag is {tag!r}, expected 'v{version}'")
    visibility = doc.get("visibility")
    if visibility is not None and visibility not in SAFE_VISIBILITIES:
        problems.append(f"manifest invalid visibility {visibility!r}")

    known_targets: dict[str, dict[str, Any]] = {}
    known_targets.update(spec.get("targets", {}))
    known_targets.update(spec.get("external_targets", {}))

    raw_files = doc.get("files")
    if not isinstance(raw_files, list) or not raw_files:
        problems.append("manifest files must be a non-empty list")
        return problems

    seen_targets: set[str] = set()
    seen_names: set[str] = set()
    by_name: dict[str, str] = {}
    release_dir = manifest_path.parent
    verified_files = 0

    for idx, entry in enumerate(raw_files):
        if not isinstance(entry, dict):
            problems.append(f"files[{idx}]: entry must be a JSON object")
            continue
        t_name = str(entry.get("target", ""))
        name = str(entry.get("name", ""))
        if t_name not in known_targets:
            problems.append(f"files[{idx}]: unknown target {t_name!r}")
            continue
        if t_name in seen_targets:
            problems.append(f"files[{idx}]: duplicate target {t_name!r}")
        seen_targets.add(t_name)
        if not name or "/" in name or "\\" in name or ".." in name:
            problems.append(f"files[{idx}]: unsafe file name {name!r}")
            continue
        if name in seen_names:
            problems.append(f"files[{idx}]: duplicate file name {name!r}")
        seen_names.add(name)
        target = known_targets[t_name]
        expected_name = str(
            target.get("filename", f"zenith-{{version}}-{t_name}.{target['format']}")
        ).replace("{version}", version)
        if name != expected_name:
            problems.append(
                f"files[{idx}]: file {name!r} does not match expected {expected_name!r}"
            )
        if entry.get("os") != target["os"]:
            problems.append(
                f"{name}: os is {entry.get('os')!r}, expected {target['os']!r}"
            )
        if entry.get("arch") != target["arch"]:
            problems.append(
                f"{name}: arch is {entry.get('arch')!r}, expected {target['arch']!r}"
            )
        ext = f".{target['format']}"
        if not name.endswith(ext):
            problems.append(f"{name}: expected extension {ext!r} for target {t_name!r}")
        size_bytes = entry.get("size_bytes")
        if type(size_bytes) is not int or size_bytes <= 0:
            problems.append(f"{name}: invalid size_bytes {size_bytes!r}")
        digest = str(entry.get("sha256", ""))
        if not HEX64_RE.fullmatch(digest):
            problems.append(f"{name}: invalid sha256 {digest!r}")
        else:
            by_name[name] = digest
        if visibility in (None, "public"):
            want_url = (
                f"https://github.com/{repo_slug}/releases/download/v{version}/{name}"
            )
            asset_url = entry.get("asset_url")
            if asset_url != want_url:
                problems.append(
                    f"{name}: asset_url is {asset_url!r}, expected {want_url!r}"
                )
            if "url" in entry and entry.get("url") != want_url:
                problems.append(
                    f"{name}: url is {entry.get('url')!r}, expected {want_url!r}"
                )
        if check_files:
            disk = release_dir / name
            if disk.is_symlink():
                problems.append(f"{name}: release file must not be a symlink")
            elif disk.is_file():
                verified_files += 1
                actual_size = disk.stat().st_size
                if actual_size != size_bytes:
                    problems.append(
                        f"{name}: disk size {actual_size} != manifest {size_bytes}"
                    )
                actual_hash = sha256_file(disk)
                if actual_hash != digest:
                    problems.append(
                        f"{name}: disk sha256 {actual_hash} != manifest {digest}"
                    )
                problems.extend(
                    verify_archive(
                        disk,
                        expected_version=version,
                        target_name=t_name,
                        target=target,
                        spec=spec,
                        expected_visibility=visibility,
                    )
                )
            elif not allow_partial:
                problems.append(
                    f"{name}: missing release archive beside release-manifest.json"
                )

    if check_files and verified_files == 0:
        problems.append("no release archive files found to verify in release folder")

    sums_path = release_dir / "SHA256SUMS"
    if check_files and sums_path.is_file():
        parsed: dict[str, str] = {}
        for line in sums_path.read_text("utf-8").splitlines():
            line = line.strip()
            if not line:
                continue
            parts = line.split(None, 1)
            if len(parts) != 2:
                problems.append(f"SHA256SUMS: malformed line {line!r}")
                continue
            parsed[parts[1].lstrip("*")] = parts[0]
        if parsed != by_name:
            problems.append("SHA256SUMS entries do not match release-manifest.json")
    elif check_files:
        problems.append(f"missing {sums_path.name} beside release-manifest.json")

    return problems


def _check_mac_code_resources(
    stage_dir: Path, prov_path: Path, label: str
) -> list[str]:
    """When Contents/_CodeSignature/CodeResources exists (signed .app), verify that
    Resources/zenith-release.json is sealed inside it with matching digest(s).
    Catches out-of-order signing where zenith-release.json was written after codesign.
    """
    cr_path = stage_dir / "Contents" / "_CodeSignature" / "CodeResources"
    if cr_path.is_symlink():
        return [f"{label}: Contents/_CodeSignature/CodeResources must not be a symlink"]
    if not cr_path.exists():
        return []
    if not cr_path.is_file():
        return [
            f"{label}: Contents/_CodeSignature/CodeResources must be a regular file"
        ]
    try:
        cr = plistlib.loads(cr_path.read_bytes())
    except (OSError, plistlib.InvalidFileException, ValueError, KeyError) as exc:
        return [f"{label}: malformed CodeResources plist ({exc})"]
    if not isinstance(cr, dict):
        return [f"{label}: CodeResources plist root must be a dict"]
    prov_bytes = prov_path.read_bytes()
    want_sha1 = hashlib.sha1(prov_bytes).digest()
    want_sha256 = hashlib.sha256(prov_bytes).digest()
    rel_key = "Resources/zenith-release.json"
    problems: list[str] = []
    files1 = cr.get("files")
    files2 = cr.get("files2")
    found_any = False
    if isinstance(files1, dict):
        if rel_key not in files1:
            problems.append(
                f"{label}: CodeResources missing {rel_key} (stage zenith-release.json BEFORE codesign)"
            )
        else:
            found_any = True
            entry1 = files1[rel_key]
            if isinstance(entry1, dict):
                if entry1.get("optional") or entry1.get("omit"):
                    problems.append(
                        f"{label}: CodeResources files[{rel_key!r}] must not mark optional or omit"
                    )
                got1 = entry1.get("hash")
            else:
                got1 = entry1
            if not isinstance(got1, bytes) or got1 != want_sha1:
                problems.append(
                    f"{label}: CodeResources files[{rel_key!r}] SHA-1 mismatch "
                    "(zenith-release.json changed after codesign)"
                )
    if isinstance(files2, dict):
        if rel_key not in files2:
            problems.append(
                f"{label}: CodeResources files2 missing {rel_key} (stage zenith-release.json BEFORE codesign)"
            )
        else:
            found_any = True
            entry2 = files2[rel_key]
            if isinstance(entry2, dict):
                if entry2.get("optional") or entry2.get("omit"):
                    problems.append(
                        f"{label}: CodeResources files2[{rel_key!r}] must not mark optional or omit"
                    )
                has_digest = False
                if "hash2" in entry2:
                    has_digest = True
                    if (
                        not isinstance(entry2["hash2"], bytes)
                        or entry2["hash2"] != want_sha256
                    ):
                        problems.append(
                            f"{label}: CodeResources files2[{rel_key!r}] SHA-256 mismatch "
                            "(zenith-release.json changed after codesign)"
                        )
                if "hash" in entry2:
                    has_digest = True
                    if (
                        not isinstance(entry2["hash"], bytes)
                        or entry2["hash"] != want_sha1
                    ):
                        problems.append(
                            f"{label}: CodeResources files2[{rel_key!r}] SHA-1 mismatch "
                            "(zenith-release.json changed after codesign)"
                        )
                if not has_digest:
                    problems.append(
                        f"{label}: CodeResources files2[{rel_key!r}] missing hash/hash2 digest"
                    )
            elif not isinstance(entry2, bytes) or (
                entry2 != want_sha256 and entry2 != want_sha1
            ):
                problems.append(
                    f"{label}: CodeResources files2[{rel_key!r}] digest mismatch"
                )
    if not found_any and not problems:
        problems.append(
            f"{label}: CodeResources has neither files nor files2 sealing {rel_key}"
        )
    return problems


def verify_stage(
    repo: Repo,
    stage_dir: Path,
    target_name: str,
    *,
    expected_version: str | None = None,
    expected_visibility: str | None = None,
    expected_channel: str | None = None,
) -> list[str]:
    """Verify a staged release directory (Linux, Windows ZIP, Windows Setup or macOS .app)
    including provenance target/channel, binary format & digest binding, Info.plist,
    CodeResources signing order (when signed) and forbidden-string scan."""
    spec = repo.registry("release")
    all_targets = _all_targets(spec)
    if target_name not in all_targets:
        known = ", ".join(sorted(all_targets))
        return [f"unknown target {target_name!r} (known: {known})"]
    target = all_targets[target_name]
    if expected_version is None:
        ver, ver_errs = read_version(repo, spec)
        if ver_errs:
            return ver_errs
        expected_version = ver
    elif not SEMVER_RE.fullmatch(expected_version):
        return [f"invalid expected version {expected_version!r}"]

    label = stage_dir.name or str(stage_dir)
    if stage_dir.is_symlink() or not stage_dir.is_dir():
        return [f"{label}: staged path is not a regular directory"]
    if (stage_dir / ".git").exists():
        return [f"{label}: staged directory must not contain .git"]

    problems: list[str] = []
    prov_rel = str(target.get("provenance_rel", "zenith-release.json"))
    res_rel = str(target.get("resources_rel", "")).strip("/")
    prov_path = stage_dir / prov_rel
    if prov_path.is_symlink() or not prov_path.is_file():
        return [f"{label}: missing regular provenance receipt {prov_rel}"]
    try:
        prov = json.loads(prov_path.read_text("utf-8"))
    except (OSError, ValueError) as exc:
        return [f"{label}: malformed {prov_rel} ({exc})"]
    if not isinstance(prov, dict):
        return [f"{label}: {prov_rel} must be a JSON object"]

    for key, want in [
        ("schema", 1),
        ("product", spec.get("project", "Zenith")),
        ("version", expected_version),
        ("target", target_name),
        ("os", target["os"]),
        ("arch", target["arch"]),
        ("repo", spec.get("repo", "TANK-12/Zenith")),
    ]:
        if prov.get(key) != want:
            problems.append(
                f"{label}: {prov_rel} {key} is {prov.get(key)!r}, expected {want!r}"
            )
    chan = prov.get("channel")
    vis = prov.get("visibility")
    if chan not in SAFE_CHANNELS:
        problems.append(f"{label}: {prov_rel} invalid channel {chan!r}")
    if vis not in SAFE_VISIBILITIES:
        problems.append(f"{label}: {prov_rel} invalid visibility {vis!r}")
    if chan == "private" and vis == "public":
        problems.append(
            f"{label}: private channel build must not carry public visibility"
        )
    if expected_channel and chan != expected_channel:
        problems.append(
            f"{label}: {prov_rel} channel is {chan!r}, expected {expected_channel!r}"
        )
    if expected_visibility and vis != expected_visibility:
        problems.append(
            f"{label}: {prov_rel} visibility is {vis!r}, expected {expected_visibility!r}"
        )
    if vis == "public" and prov.get("manifest_url"):
        problems.append(f"{label}: public provenance must not override manifest_url")
    elif prov.get("manifest_url") is not None:
        m_url = prov.get("manifest_url")
        if not isinstance(m_url, str) or not _is_valid_https_url(m_url):
            problems.append(
                f"{label}: {prov_rel} manifest_url {m_url!r} must be a valid https:// URL"
            )

    want_mode = str(target.get("binary_digest_mode", "sha256"))
    got_mode = str(prov.get("binary_digest_mode", "sha256"))
    if got_mode != want_mode:
        problems.append(
            f"{label}: {prov_rel} binary_digest_mode is {got_mode!r}, expected {want_mode!r}"
        )

    payload_fmt = str(target.get("payload_binary_format", target["binary_format"]))
    for dst_rel in sorted(set(target.get("binaries", {}).values())):
        bin_path = stage_dir / dst_rel
        if bin_path.is_symlink() or not bin_path.is_file():
            problems.append(f"{label}: missing staged binary {dst_rel}")
            continue
        problems.extend(
            validate_binary_bytes(
                f"{label}:{dst_rel}", bin_path.read_bytes(), payload_fmt
            )
        )

    bin_hashes = prov.get("binaries")
    if not isinstance(bin_hashes, dict):
        problems.append(f"{label}: {prov_rel} missing binaries map")
    else:
        for role, rel in sorted(target.get("provenance_binaries", {}).items()):
            bin_path = stage_dir / rel
            if bin_path.is_symlink() or not bin_path.is_file():
                problems.append(f"{label}: missing provenance binary {rel}")
                continue
            got_hash, derr = _compute_binary_digest(
                f"{label}:{rel}", bin_path, got_mode
            )
            problems.extend(derr)
            if got_hash is not None and bin_hashes.get(role) != got_hash:
                problems.append(
                    f"{label}: {prov_rel} digest mismatch for {role} ({rel})"
                )

    res_root = stage_dir / res_rel if res_rel else stage_dir
    for req_rel in spec.get("required_updater_files", []):
        if not (res_root / req_rel).is_file():
            problems.append(
                f"{label}: missing updater file {(res_rel + '/' if res_rel else '')}{req_rel}"
            )
    for ship_rel in spec.get("ship", []):
        if not (res_root / ship_rel).exists():
            problems.append(
                f"{label}: missing shipped path {(res_rel + '/' if res_rel else '')}{ship_rel}"
            )

    bundle = target.get("bundle")
    if isinstance(bundle, dict):
        plist_path = stage_dir / "Contents" / "Info.plist"
        if plist_path.is_symlink() or not plist_path.is_file():
            problems.append(f"{label}: missing Contents/Info.plist")
        else:
            try:
                pl = plistlib.loads(plist_path.read_bytes())
            except (
                OSError,
                plistlib.InvalidFileException,
                ValueError,
                KeyError,
            ) as exc:
                problems.append(f"{label}: malformed Contents/Info.plist ({exc})")
            else:
                if pl.get("CFBundleExecutable") != bundle.get("executable"):
                    problems.append(
                        f"{label}: Info.plist CFBundleExecutable is {pl.get('CFBundleExecutable')!r}, "
                        f"expected {bundle.get('executable')!r}"
                    )
                if pl.get("CFBundleIdentifier") != bundle.get("identifier"):
                    problems.append(
                        f"{label}: Info.plist CFBundleIdentifier is {pl.get('CFBundleIdentifier')!r}, "
                        f"expected {bundle.get('identifier')!r}"
                    )
                if pl.get("CFBundleShortVersionString") != expected_version:
                    problems.append(
                        f"{label}: Info.plist CFBundleShortVersionString is "
                        f"{pl.get('CFBundleShortVersionString')!r}, expected {expected_version!r}"
                    )
                if pl.get("CFBundleVersion") != expected_version:
                    problems.append(
                        f"{label}: Info.plist CFBundleVersion is {pl.get('CFBundleVersion')!r}, "
                        f"expected {expected_version!r}"
                    )
        problems.extend(_check_mac_code_resources(stage_dir, prov_path, label))

    patterns = compiled_forbid(spec)
    for item in sorted(stage_dir.rglob("*")):
        if item.name == ".git":
            problems.append(
                f"{label}: staged bundle must not contain .git ({item.relative_to(stage_dir).as_posix()})"
            )
            continue
        if item.is_symlink():
            problems.append(
                f"{label}: staged bundle must not contain symlink {item.relative_to(stage_dir).as_posix()}"
            )
        elif item.is_file():
            rel_label = item.relative_to(stage_dir).as_posix()
            problems.extend(scan_bytes(rel_label, item.read_bytes(), patterns))
    return problems


def stage_target(
    repo: Repo,
    target_name: str,
    bin_dir: Path,
    stage_dir: Path,
    *,
    channel: str = "stable",
    visibility: str = "public",
    manifest_url: str | None = None,
) -> list[str]:
    """Stage any declared target or external_target (including windows-x86_64-setup
    and macos-universal) with verified binaries and target-specific zenith-release.json.
    """
    spec = repo.registry("release")
    if channel not in SAFE_CHANNELS:
        return [f"invalid channel {channel!r} (expected stable or private)"]
    if visibility not in SAFE_VISIBILITIES:
        return [f"invalid visibility {visibility!r} (expected public or private)"]
    if channel == "private" and visibility == "public":
        return ["a private channel build cannot be marked visibility 'public'"]
    if manifest_url:
        if visibility != "private" and channel != "private":
            return ["custom --manifest-url is only allowed for private builds"]
        if not _is_valid_https_url(manifest_url):
            return ["--manifest-url must be a valid https:// URL"]

    version, problems = read_version(repo, spec)
    if problems:
        return problems
    all_targets = _all_targets(spec)
    if target_name not in all_targets:
        known = ", ".join(sorted(all_targets))
        return [f"unknown target {target_name!r} (targets: {known})"]
    target = all_targets[target_name]

    if stage_dir.is_symlink():
        return [f"stage directory must not be a symlink: {stage_dir}"]
    if stage_dir.exists():
        if not stage_dir.is_dir():
            return [f"stage path exists and is not a directory: {stage_dir}"]
        if any(stage_dir.iterdir()):
            return [
                f"stage directory {stage_dir} is not empty; pass a fresh empty folder"
            ]
    else:
        stage_dir.mkdir(parents=True)

    res_rel = str(target.get("resources_rel", "")).strip("/")
    res_root = stage_dir / res_rel if res_rel else stage_dir
    res_root.mkdir(parents=True, exist_ok=True)
    for rel in spec.get("ship", []):
        src = repo.root / rel
        if not src.exists():
            return [f"missing shipped path {rel}"]
        copy_entry(src, res_root / rel)
    if target.get("launcher"):
        launcher = repo.root / target["launcher"]
        copy_entry(launcher, stage_dir / target["launcher"])
        chmod_exec(stage_dir / target["launcher"])

    payload_fmt = str(target.get("payload_binary_format", target["binary_format"]))
    bin_errors: list[str] = []
    for src_name, dst_rel in target.get("binaries", {}).items():
        src_bin = _resolve_source_binary(bin_dir, src_name, target)
        if src_bin is None:
            return [f"missing built binary {bin_dir / src_name}"]
        raw_bin = src_bin.read_bytes()
        bin_errors.extend(validate_binary_bytes(src_name, raw_bin, payload_fmt))
        dst_bin = stage_dir / dst_rel
        copy_entry(src_bin, dst_bin)
        if target["os"] != "windows":
            chmod_exec(dst_bin)
    if bin_errors:
        return bin_errors

    host_os, host_arch = _host_os_arch()
    native_exec = target["os"] == host_os and (
        target["arch"] == host_arch
        or (target["os"] == "macos" and target["arch"] == "universal")
    )
    if native_exec:
        for role, rel in target.get("provenance_binaries", {}).items():
            bin_errors.extend(_verify_native_version(stage_dir / rel, role, version))
        if bin_errors:
            return bin_errors

    for src_name, dst_rel in target.get("aliases", {}).items():
        src_bin = _resolve_source_binary(bin_dir, src_name, target)
        if src_bin is None:
            return [f"missing built binary {bin_dir / src_name}"]
        copy_entry(src_bin, stage_dir / dst_rel)

    bundle = target.get("bundle")
    if isinstance(bundle, dict):
        plist_path = stage_dir / "Contents" / "Info.plist"
        plist_path.parent.mkdir(parents=True, exist_ok=True)
        plist_path.write_text(_render_info_plist(bundle, version), encoding="utf-8")
        icon_name = bundle.get("icon_file")
        if icon_name and (bin_dir / icon_name).is_file():
            copy_entry(bin_dir / icon_name, res_root / icon_name)

    prov, prov_errs = _provenance_record(
        project=spec.get("project", "Zenith"),
        repo_slug=spec.get("repo", "TANK-12/Zenith"),
        version=version,
        channel=channel,
        visibility=visibility,
        target_name=target_name,
        target=target,
        top=stage_dir,
        manifest_url=manifest_url,
    )
    if prov_errs or prov is None:
        return prov_errs
    prov_rel = str(target.get("provenance_rel", "zenith-release.json"))
    prov_path = stage_dir / prov_rel
    prov_path.parent.mkdir(parents=True, exist_ok=True)
    prov_path.write_text(json.dumps(prov, indent=2) + "\n", encoding="utf-8")

    return verify_stage(
        repo,
        stage_dir,
        target_name,
        expected_version=version,
        expected_visibility=visibility,
        expected_channel=channel,
    )


def verify_asset(
    repo: Repo,
    asset_path: Path,
    target_name: str,
    *,
    expected_version: str | None = None,
    expected_visibility: str | None = None,
) -> list[str]:
    """Verify a packaged release asset (.tar.gz, .zip, Setup .exe or universal .dmg)."""
    spec = repo.registry("release")
    all_targets = _all_targets(spec)
    if target_name not in all_targets:
        known = ", ".join(sorted(all_targets))
        return [f"unknown target {target_name!r} (known: {known})"]
    if asset_path.is_symlink() or not asset_path.is_file():
        return [f"missing regular asset file {asset_path}"]
    if expected_version is None:
        ver, ver_errs = read_version(repo, spec)
        if ver_errs:
            return ver_errs
        expected_version = ver
    elif not SEMVER_RE.fullmatch(expected_version):
        return [f"invalid expected version {expected_version!r}"]
    target = all_targets[target_name]
    expected_name = str(
        target.get("filename", f"zenith-{{version}}-{target_name}.{target['format']}")
    ).replace("{version}", expected_version)
    if asset_path.name != expected_name:
        return [
            f"{asset_path.name}: filename does not match expected {expected_name!r} for target {target_name!r}"
        ]
    return verify_archive(
        asset_path,
        expected_version=expected_version,
        target_name=target_name,
        target=target,
        spec=spec,
        expected_visibility=expected_visibility,
    )


def register_asset(
    repo: Repo,
    asset_path: Path,
    target_name: str,
    out_dir: Path | None,
    *,
    channel: str = "stable",
    visibility: str = "public",
    expected_version: str | None = None,
) -> tuple[Path | None, list[str]]:
    """Verify an externally packaged installer/DMG (e.g. Zenith-Setup.exe or universal .dmg)
    and register it into release-manifest.json and SHA256SUMS."""
    spec = repo.registry("release")
    if channel not in SAFE_CHANNELS:
        return None, [f"invalid channel {channel!r} (expected stable or private)"]
    if visibility not in SAFE_VISIBILITIES:
        return None, [f"invalid visibility {visibility!r} (expected public or private)"]
    if channel == "private" and visibility == "public":
        return None, ["a private channel build cannot be marked visibility 'public'"]
    if expected_version is None:
        ver, ver_errs = read_version(repo, spec)
        if ver_errs:
            return None, ver_errs
        expected_version = ver
    elif not SEMVER_RE.fullmatch(expected_version):
        return None, [f"invalid expected version {expected_version!r}"]
    all_targets = _all_targets(spec)
    if target_name not in all_targets:
        known = ", ".join(sorted(all_targets))
        return None, [f"unknown target {target_name!r} (known: {known})"]
    errs = verify_asset(
        repo,
        asset_path,
        target_name,
        expected_version=expected_version,
        expected_visibility=visibility,
    )
    if errs:
        return None, errs
    target = all_targets[target_name]
    dest_dir = (
        out_dir or (repo.root / "outputs" / "release" / expected_version)
    ).resolve()
    manifest_path = dest_dir / "release-manifest.json"
    project = spec.get("project", "Zenith")
    if manifest_path.is_file():
        try:
            existing = json.loads(manifest_path.read_text("utf-8"))
        except (OSError, ValueError) as exc:
            return None, [f"{manifest_path}: invalid JSON ({exc})"]
        if not isinstance(existing, dict):
            return None, [f"{manifest_path}: root must be a JSON object"]
        if existing.get("project") != project:
            return None, [
                f"{manifest_path}: project is {existing.get('project')!r}, expected {project!r}"
            ]
        if existing.get("version") != expected_version:
            return None, [
                (
                    f"{manifest_path}: existing manifest is for version "
                    f"{existing.get('version')!r}, cannot mix with {expected_version!r}; "
                    "use a fresh output folder"
                )
            ]
        ex_vis = existing.get("visibility")
        if ex_vis and ex_vis != visibility:
            return None, [
                f"{manifest_path}: existing visibility is {ex_vis!r}, cannot mix with {visibility!r}"
            ]

    dest_dir.mkdir(parents=True, exist_ok=True)
    dest_file = dest_dir / asset_path.name
    copied_new = False
    if asset_path.resolve() != dest_file.resolve():
        existed_before = dest_file.exists()
        shutil.copy2(asset_path, dest_file)
        copied_new = not existed_before
    notes_dst = dest_dir / f"RELEASE-NOTES-{expected_version}.md"
    notes_existed = notes_dst.exists()
    shutil.copy2(repo.root / "docs" / "RELEASE-NOTES.md", notes_dst)
    license_id = read_license(repo, spec)
    m_errs = update_manifest(
        dest_dir,
        expected_version,
        license_id,
        target_name,
        target,
        dest_file,
        project=project,
        repo_slug=spec.get("repo", "TANK-12/Zenith"),
        visibility=visibility,
    )
    if m_errs:
        if copied_new:
            dest_file.unlink(missing_ok=True)
        if not notes_existed:
            notes_dst.unlink(missing_ok=True)
        return None, m_errs
    return dest_file, []


def pack_target(
    repo: Repo,
    target_name: str,
    bin_dir: Path,
    out_dir: Path | None,
    *,
    channel: str = "stable",
    visibility: str = "public",
    manifest_url: str | None = None,
) -> tuple[Path | None, list[str]]:
    spec = repo.registry("release")
    if channel not in SAFE_CHANNELS:
        return None, [f"invalid channel {channel!r} (expected stable or private)"]
    if visibility not in SAFE_VISIBILITIES:
        return None, [f"invalid visibility {visibility!r} (expected public or private)"]
    if channel == "private" and visibility == "public":
        return None, ["a private channel build cannot be marked visibility 'public'"]

    version, problems = read_version(repo, spec)
    if problems:
        return None, problems
    targets = spec.get("targets", {})
    if target_name not in targets:
        known = ", ".join(sorted(targets))
        return None, [f"unknown target {target_name!r} (targets: {known})"]
    target = targets[target_name]
    dest_dir = (out_dir or (repo.root / "outputs" / "release" / version)).resolve()
    dest_dir.mkdir(parents=True, exist_ok=True)

    with tempfile.TemporaryDirectory(prefix="zenith-rel-") as tmp:
        top_name = target["top"].replace("{version}", version)
        top = Path(tmp) / top_name
        stage_errs = stage_target(
            repo,
            target_name,
            bin_dir,
            top,
            channel=channel,
            visibility=visibility,
            manifest_url=manifest_url,
        )
        if stage_errs:
            return None, stage_errs

        ext = target["format"]
        archive = dest_dir / f"zenith-{version}-{target_name}.{ext}"
        manifest_path = dest_dir / "release-manifest.json"
        if manifest_path.is_file():
            try:
                existing = json.loads(manifest_path.read_text("utf-8"))
            except (OSError, ValueError) as exc:
                return None, [f"{manifest_path}: invalid JSON ({exc})"]
            if isinstance(existing, dict) and existing.get("version") != version:
                return None, [
                    (
                        f"{manifest_path}: existing manifest is for version "
                        f"{existing.get('version')!r}, cannot mix with {version!r}"
                    )
                ]

        write_archive(top, archive, ext)
        shutil.copy2(
            repo.root / "docs" / "RELEASE-NOTES.md",
            dest_dir / f"RELEASE-NOTES-{version}.md",
        )
        license_id = read_license(repo, spec)
        manifest_errors = update_manifest(
            dest_dir,
            version,
            license_id,
            target_name,
            target,
            archive,
            project=spec.get("project", "Zenith"),
            repo_slug=spec.get("repo", "TANK-12/Zenith"),
            visibility=visibility,
        )
        if manifest_errors:
            archive.unlink(missing_ok=True)
            return None, manifest_errors
        verify_errors = verify_archive(
            archive,
            expected_version=version,
            target_name=target_name,
            target=target,
            spec=spec,
            expected_visibility=visibility,
        )
        if verify_errors:
            archive.unlink(missing_ok=True)
            return None, verify_errors
        return archive, []
