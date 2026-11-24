"""Find the repo, read its registries and list its units.

A unit is a folder directly inside an area (registry/areas.json). It is
described by its own native manifest (registry/manifests.json says which
files count and where each keeps its name, summary and Zenith section) and a
README.md. Nothing here names a unit: everything comes from the registries
and the folders, so the repo can grow without editing this tool.
"""

from __future__ import annotations

import fnmatch
import json
import os
import subprocess
import tomllib
from dataclasses import asdict, dataclass, field
from pathlib import Path
from typing import Any

TOOL_DIR = Path(__file__).resolve().parent.parent
DEFAULT_ROOT = TOOL_DIR.parent.parent
REGISTRY_REL = "tools/zenith-dev/registry"
SKIP_DIRS = {".git", "node_modules", "__pycache__", ".venv", "target", ".ruff_cache"}


def dig(data: Any, dotted: str) -> Any:
    """Return data["a"]["b"] for "a.b", or None when any step is missing."""
    if not dotted:
        return data
    for part in dotted.split("."):
        if not isinstance(data, dict) or part not in data:
            return None
        data = data[part]
    return data


def as_list(value: Any) -> list[str]:
    """None, a string or a list of strings as a list; TypeError otherwise."""
    if value is None:
        return []
    if isinstance(value, str):
        return [value]
    if isinstance(value, list) and all(isinstance(v, str) for v in value):
        return list(value)
    raise TypeError("must be a string or a list of strings")


def shown(name: str) -> str:
    """A file name as printable text: bytes that are not UTF-8 become \\xNN."""
    return name.encode("utf-8", "surrogateescape").decode("utf-8", "backslashreplace")


def ignore_rules(text: str) -> list[tuple[str, bool, bool]]:
    """The simple .gitignore lines as (pattern, anchored, folders only).
    Negations (!) are not supported and are left out."""
    rules = []
    for line in text.splitlines():
        line = line.strip()
        if not line or line.startswith(("#", "!")):
            continue
        folders = line.endswith("/")
        line = line.rstrip("/")
        anchored = "/" in line
        rules.append((line.lstrip("/"), anchored, folders))
    return rules


def ignored(rel: str, rules: list[tuple[str, bool, bool]]) -> bool:
    parts = rel.split("/")
    for pattern, anchored, folders in rules:
        # Every leading folder of the path, then (unless folders only) the file.
        ends = range(1, len(parts) if folders else len(parts) + 1)
        for end in ends:
            if anchored:
                if fnmatch.fnmatchcase("/".join(parts[:end]), pattern):
                    return True
            elif fnmatch.fnmatchcase(parts[end - 1], pattern):
                return True
    return False


@dataclass
class Unit:
    id: str
    path: str
    kind: str
    area: str
    manifest: str | None = None
    name: str = ""
    summary: str = ""
    entry: list[str] = field(default_factory=list)
    tests: list[str] | None = None
    uses: list[str] = field(default_factory=list)
    readme: str | None = None
    problems: list[str] = field(default_factory=list)

    def to_json(self) -> dict[str, Any]:
        data = asdict(self)
        data.pop("problems")
        return data


class Repo:
    def __init__(self, root: Path | None = None) -> None:
        self.root = (root or DEFAULT_ROOT).resolve()
        self._registry: dict[str, dict[str, Any]] = {}
        self._units: list[Unit] | None = None
        # Problems found while reading the repo itself, reported by check:
        # unit folders that are links, and names or text that are not UTF-8.
        # Dicts so each is said once, in the order found.
        self.scan_problems: dict[str, None] = {}
        self.read_problems: dict[str, None] = {}

    def registry(self, name: str) -> dict[str, Any]:
        if name not in self._registry:
            path = self.root / REGISTRY_REL / f"{name}.json"
            self._registry[name] = json.loads(path.read_text(encoding="utf-8"))
        return self._registry[name]

    def rel(self, path: Path) -> str:
        """The repo-relative path, keeping a symbolic link's own name when the
        path is inside the root; ValueError when it is not inside at all."""
        path = Path(os.path.abspath(path))
        try:
            return path.relative_to(self.root).as_posix()
        except ValueError:
            return path.resolve().relative_to(self.root).as_posix()

    def read(self, path: Path) -> str:
        """A text file as UTF-8. Text that is not UTF-8 is read with
        replacement characters and noted in read_problems."""
        data = path.read_bytes()
        try:
            return data.decode("utf-8")
        except UnicodeDecodeError:
            self.read_problems[f"{shown(self.rel(path))} is not UTF-8"] = None
            return data.decode("utf-8", "replace")

    def files(self) -> list[str]:
        """Repo-relative paths of every file git would track. Without git,
        every file minus what the root .gitignore names (its simple lines)."""
        try:
            out = subprocess.run(
                ["git", "ls-files", "-co", "--exclude-standard", "-z"],
                cwd=self.root,
                capture_output=True,
                check=True,
            ).stdout
            names = [os.fsdecode(p) for p in out.split(b"\0") if p]
        except (OSError, subprocess.CalledProcessError):
            gitignore = self.root / ".gitignore"
            rules = ignore_rules(self.read(gitignore)) if gitignore.is_file() else []
            names = [
                path.relative_to(self.root).as_posix() for path in self.root.rglob("*")
            ]
            names = [n for n in names if not ignored(n, rules)]
        found = []
        for name in names:
            if SKIP_DIRS & set(Path(name).parts) or not (self.root / name).is_file():
                continue
            if shown(name) != name:
                self.read_problems[f"a file name is not UTF-8: {shown(name)}"] = None
                continue
            found.append(name)
        return sorted(found)

    def match(self, patterns: list[str], files: list[str] | None = None) -> list[str]:
        pool = self.files() if files is None else files
        return [
            f
            for f in pool
            if any(
                fnmatch.fnmatch(Path(f).name, p) or fnmatch.fnmatch(f, p)
                for p in patterns
            )
        ]

    def units(self) -> list[Unit]:
        if self._units is None:
            self._units = self._scan()
        return self._units

    def unit(self, key: str) -> Unit | None:
        for unit in self.units():
            if key in (unit.id, unit.path, unit.name):
                return unit
        return None

    def unit_by_module(self, module: str) -> Unit | None:
        """The unit a language-level module name refers to, such as the Rust
        crate path zenith_core for the unit zenith-core."""
        for unit in self.units():
            if module in (unit.id.replace("-", "_"), unit.name.replace("-", "_")):
                return unit
        return None

    def unit_of(self, rel_path: str) -> Unit | None:
        for unit in self.units():
            if rel_path == unit.path or rel_path.startswith(unit.path + "/"):
                return unit
        return None

    def _scan(self) -> list[Unit]:
        manifests = self.registry("manifests")["manifests"]
        units: list[Unit] = []
        for area in self.registry("areas")["areas"]:
            base = self.root / area["path"]
            if not base.is_dir():
                continue
            for folder in sorted(p for p in base.iterdir() if p.is_dir()):
                if folder.name in SKIP_DIRS or folder.name.startswith("."):
                    continue
                if folder.is_symlink():
                    self.scan_problems[
                        f"{self.rel(folder)} is a symbolic link; a unit must be a real folder"
                    ] = None
                    continue
                units.append(self._read_unit(folder, area, manifests))
        return units

    def _read_unit(
        self, folder: Path, area: dict[str, Any], manifests: list[dict[str, Any]]
    ) -> Unit:
        unit = Unit(
            id=folder.name, path=self.rel(folder), kind=area["kind"], area=area["path"]
        )
        readme = folder / "README.md"
        unit.readme = self.rel(readme) if readme.is_file() else None
        found = [m for m in manifests if (folder / m["file"]).is_file()]
        # The area's own manifest wins when a folder holds several.
        found.sort(key=lambda m: m["file"] != area.get("new", {}).get("manifest"))
        if not found:
            names = ", ".join(m["file"] for m in manifests)
            unit.problems.append(f"no manifest (one of {names})")
            return unit
        spec = found[0]
        unit.manifest = spec["file"]
        try:
            data = load_manifest(folder / spec["file"], spec["format"])
        except (ValueError, TypeError, tomllib.TOMLDecodeError) as exc:
            unit.problems.append(f"{spec['file']} does not parse: {exc}")
            return unit
        unit.name = str(dig(data, spec["name"]) or folder.name)
        meta = dig(data, spec["meta"])
        if meta is None:
            meta = {}
        if not isinstance(meta, dict):
            unit.problems.append(
                f"{spec['file']}: {spec['meta']} must be a table (object)"
            )
            meta = {}
        summary = meta.get("summary") or self._inherit(spec, dig(data, spec["summary"]))
        if summary is not None and not isinstance(summary, str):
            unit.problems.append(f"{spec['file']}: the summary must be a string")
            summary = None
        unit.summary = summary or ""
        lists: dict[str, list[str] | None] = {}
        for key in ("entry", "tests", "uses"):
            try:
                value = meta.get(key)
                lists[key] = None if value is None else as_list(value)
            except TypeError as exc:
                unit.problems.append(f"{spec['file']}: {spec['meta']}.{key} {exc}")
                lists[key] = []
        unit.entry = lists["entry"] or []
        unit.tests = lists["tests"]
        unit.uses = lists["uses"] or []
        if not unit.summary:
            unit.problems.append(f"{spec['file']} has no summary/description")
        if unit.tests is None:
            unit.problems.append(
                f"{spec['file']} declares no tests command ([] if it has none)"
            )
        for entry in unit.entry:
            if not (folder / entry).exists():
                unit.problems.append(f"entry point {entry} does not exist")
        return unit

    def _inherit(self, spec: dict[str, Any], value: Any) -> Any:
        """Resolve a field a manifest takes from its workspace root, such as
        Cargo's description.workspace = true (manifests.json 'workspace')."""
        rule = spec.get("workspace")
        if (
            not rule
            or not isinstance(value, dict)
            or value.get("workspace") is not True
        ):
            return value
        root = self.root / rule["file"]
        try:
            data = load_manifest(root, spec["format"])
        except (OSError, ValueError, TypeError, tomllib.TOMLDecodeError):
            return None
        return dig(data, f"{rule['table']}.{spec['summary'].split('.')[-1]}")


def load_manifest(path: Path, fmt: str) -> dict[str, Any]:
    text = path.read_bytes().decode("utf-8")
    if fmt == "toml":
        return tomllib.loads(text)
    data = json.loads(text)
    if not isinstance(data, dict):
        raise TypeError("manifest is not an object")
    return data
