"""Build and audit relocatable Zenith release archives from registry/release.json."""

from __future__ import annotations

import datetime as dt
import hashlib
import json
import os
import re
import shutil
import stat
import subprocess
import tarfile
import tempfile
import tomllib
import zipfile
from pathlib import Path
from typing import Any

from .repo import Repo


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
    if not re.fullmatch(r"\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?", version):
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


def audit_repo(repo: Repo) -> list[str]:
    """Scan tracked and unignored files plus git history for secrets or personal paths."""
    spec = repo.registry("release")
    _, problems = read_version(repo, spec)
    for rel in spec.get("ship", []):
        if not (repo.root / rel).exists():
            problems.append(f"missing shipped path {rel}")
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


def update_manifest(
    out_dir: Path,
    version: str,
    license_id: str | None,
    target_name: str,
    target: dict[str, Any],
    archive: Path,
) -> None:
    manifest_path = out_dir / "release-manifest.json"
    if manifest_path.is_file():
        doc = json.loads(manifest_path.read_text("utf-8"))
    else:
        doc = {
            "project": "Zenith",
            "version": version,
            "date": dt.date.today().isoformat(),
            "release_notes": "docs/RELEASE-NOTES.md",
            "files": [],
        }
    doc["version"] = version
    if license_id:
        doc["license"] = license_id
    digest = sha256_file(archive)
    entry = {
        "target": target_name,
        "os": target["os"],
        "arch": target["arch"],
        "name": archive.name,
        "size_bytes": archive.stat().st_size,
        "sha256": digest,
    }
    files = [f for f in doc.get("files", []) if f.get("name") != archive.name]
    files.append(entry)
    files.sort(key=lambda f: f["name"])
    doc["files"] = files
    manifest_path.write_text(json.dumps(doc, indent=2) + "\n", encoding="utf-8")
    sums = [f"{f['sha256']}  {f['name']}" for f in files]
    (out_dir / "SHA256SUMS").write_text("\n".join(sums) + "\n", encoding="utf-8")


def pack_target(
    repo: Repo, target_name: str, bin_dir: Path, out_dir: Path | None
) -> tuple[Path | None, list[str]]:
    spec = repo.registry("release")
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
        all_bins = dict(target.get("binaries", {}))
        for src_name, dst_rel in all_bins.items():
            src_bin = bin_dir / src_name
            if not src_bin.is_file():
                return None, [f"missing built binary {src_bin}"]
            dst_bin = top / dst_rel
            copy_entry(src_bin, dst_bin)
            if target["os"] != "windows":
                chmod_exec(dst_bin)
        for src_name, dst_rel in target.get("aliases", {}).items():
            src_bin = bin_dir / src_name
            if not src_bin.is_file():
                return None, [f"missing built binary {src_bin}"]
            dst_bin = top / dst_rel
            copy_entry(src_bin, dst_bin)

        scan_errors: list[str] = []
        for item in sorted(top.rglob("*")):
            if item.is_file():
                rel_label = item.relative_to(top).as_posix()
                scan_errors.extend(scan_bytes(rel_label, item.read_bytes(), patterns))
        if scan_errors:
            return None, scan_errors

        ext = target["format"]
        archive = dest_dir / f"zenith-{version}-{target_name}.{ext}"
        write_archive(top, archive, ext)
        shutil.copy2(
            repo.root / "docs" / "RELEASE-NOTES.md",
            dest_dir / f"RELEASE-NOTES-{version}.md",
        )
        license_id = read_license(repo, spec)
        update_manifest(dest_dir, version, license_id, target_name, target, archive)
        return archive, []
