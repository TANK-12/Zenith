"""Build, audit and verify relocatable Zenith release archives from registry/release.json."""

from __future__ import annotations

import datetime as dt
import hashlib
import json
import os
import platform
import re
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import zipfile
from pathlib import Path
from typing import Any

from .repo import Repo

SEMVER_RE = re.compile(r"^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$")
HEX64_RE = re.compile(r"^[0-9a-f]{64}$")
SAFE_CHANNELS = {"stable", "private"}
SAFE_VISIBILITIES = {"public", "private"}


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


def validate_binary_bytes(label: str, data: bytes, binary_format: str) -> list[str]:
    """Validate executable container headers, target architecture and non-truncation."""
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
        if len(data) < 0x40:
            return [f"{label}: truncated Windows PE binary ({len(data)} bytes)"]
        if data[:2] != b"MZ":
            return [f"{label}: expected Windows PE (MZ), got {data[:4]!r}"]
        pe_off = int.from_bytes(data[0x3C:0x40], "little")
        if pe_off < 0x40 or pe_off + 24 > len(data):
            return [f"{label}: invalid or truncated PE header offset {pe_off}"]
        if data[pe_off : pe_off + 4] != b"PE\x00\x00":
            return [f"{label}: missing PE signature at offset {pe_off}"]
        machine = int.from_bytes(data[pe_off + 4 : pe_off + 6], "little")
        if machine != 0x8664:
            return [f"{label}: PE machine 0x{machine:x} does not match x86_64 (0x8664)"]
        num_sections = int.from_bytes(data[pe_off + 6 : pe_off + 8], "little")
        opt_size = int.from_bytes(data[pe_off + 20 : pe_off + 22], "little")
        characteristics = int.from_bytes(data[pe_off + 22 : pe_off + 24], "little")
        if num_sections == 0:
            return [f"{label}: Windows PE binary has no sections"]
        if (characteristics & 0x0002) == 0:
            return [
                f"{label}: PE characteristics 0x{characteristics:x} missing EXECUTABLE_IMAGE"
            ]
        allow_dll = label.lower().endswith(".dll")
        if not allow_dll and (characteristics & 0x2000) != 0:
            return [f"{label}: PE binary is a DLL (0x2000), not an executable"]
        if opt_size < 2 or pe_off + 26 > len(data):
            return [f"{label}: truncated PE optional header"]
        opt_magic = int.from_bytes(data[pe_off + 24 : pe_off + 26], "little")
        if opt_magic != 0x020B:
            return [
                f"{label}: PE optional header magic 0x{opt_magic:x} is not PE32+ (0x020b)"
            ]
        sec_start = pe_off + 24 + opt_size
        if sec_start + num_sections * 40 > len(data):
            return [f"{label}: truncated PE section table"]
        for idx in range(num_sections):
            off = sec_start + idx * 40
            raw_size = int.from_bytes(data[off + 16 : off + 20], "little")
            raw_ptr = int.from_bytes(data[off + 20 : off + 24], "little")
            if raw_ptr > 0 and raw_ptr + raw_size > len(data):
                return [f"{label}: truncated PE section {idx}"]
        return []

    if binary_format == "dmg":
        if len(data) < 512:
            return [f"{label}: truncated macOS disk image ({len(data)} bytes)"]
        if data[-512:-508] != b"koly":
            return [f"{label}: missing UDIF koly trailer (truncated or invalid DMG)"]
        return []

    return [f"{label}: unknown binary_format {binary_format!r}"]


def _verify_native_version(
    binary: Path, expected_name: str, expected_version: str
) -> list[str]:
    """Run `<binary> --version` on a matching host OS/arch and verify output."""
    if not os.access(binary, os.X_OK):
        chmod_exec(binary)
    try:
        run = subprocess.run(
            [str(binary), "--version"],
            capture_output=True,
            text=True,
            timeout=10,
            check=False,
            env={"PATH": os.environ.get("PATH", "/usr/bin:/bin"), "LC_ALL": "C"},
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
) -> dict[str, Any]:
    prov_bins: dict[str, str] = {}
    for role, rel in sorted(target.get("provenance_binaries", {}).items()):
        prov_bins[role] = sha256_file(top / rel)
    seed = "|".join(
        [
            project,
            version,
            channel,
            visibility,
            target_name,
            *(f"{k}={v}" for k, v in sorted(prov_bins.items())),
        ]
    )
    build_id = sha256_bytes(seed.encode("utf-8"))[:16]
    return {
        "schema": 1,
        "product": project,
        "version": version,
        "channel": channel,
        "target": target_name,
        "os": target["os"],
        "arch": target["arch"],
        "visibility": visibility,
        "repo": repo_slug,
        "binaries": prov_bins,
        "build_id": build_id,
    }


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
    prov_key = f"{expected_top}/zenith-release.json"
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
    ]
    for key, want in checks:
        if prov.get(key) != want:
            problems.append(
                f"{label}: zenith-release.json {key} is {prov.get(key)!r}, expected {want!r}"
            )
    if expected_visibility and prov.get("visibility") != expected_visibility:
        problems.append(
            f"{label}: zenith-release.json visibility is {prov.get('visibility')!r}, "
            f"expected {expected_visibility!r}"
        )
    if prov.get("channel") not in SAFE_CHANNELS:
        problems.append(
            f"{label}: zenith-release.json unknown channel {prov.get('channel')!r}"
        )
    bin_hashes = prov.get("binaries")
    if not isinstance(bin_hashes, dict):
        problems.append(f"{label}: zenith-release.json missing binaries digest map")
    else:
        for role, rel in target.get("provenance_binaries", {}).items():
            full = f"{expected_top}/{rel}"
            if full not in members:
                problems.append(f"{label}: missing binary {full}")
                continue
            got_hash = sha256_bytes(members[full])
            if bin_hashes.get(role) != got_hash:
                problems.append(
                    f"{label}: provenance digest mismatch for {role} ({rel})"
                )
            problems.extend(
                validate_binary_bytes(
                    f"{label}:{rel}", members[full], target["binary_format"]
                )
            )
    for req_rel in spec.get("required_updater_files", []):
        if f"{expected_top}/{req_rel}" not in members:
            problems.append(f"{label}: missing updater file {req_rel}")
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
    if fmt in ("exe", "dmg"):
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


def pack_target(
    repo: Repo,
    target_name: str,
    bin_dir: Path,
    out_dir: Path | None,
    *,
    channel: str = "stable",
    visibility: str = "public",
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
    patterns = compiled_forbid(spec)
    host_os, host_arch = _host_os_arch()
    native_exec = target["os"] == host_os and target["arch"] == host_arch

    with tempfile.TemporaryDirectory(prefix="zenith-rel-") as tmp:
        top_name = target["top"].replace("{version}", version)
        top = Path(tmp) / top_name
        top.mkdir(parents=True)
        for rel in spec.get("ship", []):
            src = repo.root / rel
            if not src.exists():
                return None, [f"missing shipped path {rel}"]
            copy_entry(src, top / rel)
        if target.get("launcher"):
            launcher = repo.root / target["launcher"]
            copy_entry(launcher, top / target["launcher"])
            chmod_exec(top / target["launcher"])

        bin_errors: list[str] = []
        all_bins = dict(target.get("binaries", {}))
        for src_name, dst_rel in all_bins.items():
            src_bin = bin_dir / src_name
            if not src_bin.is_file():
                return None, [f"missing built binary {src_bin}"]
            raw_bin = src_bin.read_bytes()
            bin_errors.extend(
                validate_binary_bytes(src_name, raw_bin, target["binary_format"])
            )
            dst_bin = top / dst_rel
            copy_entry(src_bin, dst_bin)
            if target["os"] != "windows":
                chmod_exec(dst_bin)
        if bin_errors:
            return None, bin_errors

        if native_exec:
            for role, rel in target.get("provenance_binaries", {}).items():
                bin_errors.extend(_verify_native_version(top / rel, role, version))
            if bin_errors:
                return None, bin_errors

        for src_name, dst_rel in target.get("aliases", {}).items():
            src_bin = bin_dir / src_name
            if not src_bin.is_file():
                return None, [f"missing built binary {src_bin}"]
            dst_bin = top / dst_rel
            copy_entry(src_bin, dst_bin)

        prov = _provenance_record(
            project=spec.get("project", "Zenith"),
            repo_slug=spec.get("repo", "TANK-12/Zenith"),
            version=version,
            channel=channel,
            visibility=visibility,
            target_name=target_name,
            target=target,
            top=top,
        )
        (top / "zenith-release.json").write_text(
            json.dumps(prov, indent=2) + "\n", encoding="utf-8"
        )

        scan_errors: list[str] = []
        for item in sorted(top.rglob("*")):
            if item.is_file():
                rel_label = item.relative_to(top).as_posix()
                scan_errors.extend(scan_bytes(rel_label, item.read_bytes(), patterns))
        if scan_errors:
            return None, scan_errors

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
