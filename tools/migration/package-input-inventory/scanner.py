#!/usr/bin/env python3
"""Derive the closed package/build/runtime input inventory from the filesystem."""
from __future__ import annotations

import argparse
import fnmatch
import hashlib
import json
import os
import re
import subprocess
import shutil
import sys
import tomllib
from pathlib import Path, PurePosixPath

GIT_ENVIRONMENT_KEYS = (
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
)

EXCLUDED = {".git", "target", "build", "out", "node_modules"}
CONFIG_SUFFIXES = {".toml", ".yaml", ".yml", ".conf", ".json", ".properties"}
SOURCE_SUFFIXES = {".rs", ".proto", ".c", ".cc", ".cpp", ".h", ".hpp", ".s", ".S", ".a", ".so"}
SERVICE_SUFFIXES = {".service", ".container", ".socket", ".timer"}
SPECIAL_NAMES = {"Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "rust-toolchain", "build.rs", "Dockerfile", "Makefile"}
REFERENCE_TEXT = {".rs", ".toml", ".yaml", ".yml", ".conf", ".json", ".service", ".container", ".socket", ".timer", ".sh"}


def canonical(value: object) -> bytes:
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode()


def sha_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha(path: Path) -> str:
    return sha_bytes(path.read_bytes())


def relative(root: Path, path: Path) -> str:
    return path.relative_to(root).as_posix()

def python_cache(path: Path) -> bool:
    return "__pycache__" in path.parts or path.suffix in {".pyc", ".pyo"}


def safe_path(root: Path, base: Path, value: str, source: str) -> Path:
    if "\x00" in value or not value.strip():
        raise ValueError(f"invalid empty/NUL reference from {source}")
    pure = PurePosixPath(value.replace("\\", "/"))
    candidate = (base / Path(*pure.parts)).resolve(strict=False)
    try:
        candidate.relative_to(root)
    except ValueError as error:
        raise ValueError(f"path escape from {source}: {value}") from error
    return candidate


def git_environment() -> dict[str, str]:
    environment = os.environ.copy()
    for name in GIT_ENVIRONMENT_KEYS:
        environment.pop(name, None)
    environment.update({
        "GIT_CONFIG_NOSYSTEM": "1",
        "GIT_CONFIG_GLOBAL": os.devnull,
        "GIT_OPTIONAL_LOCKS": "0",
        "LC_ALL": "C",
    })
    return environment


def git(root: Path, args: list[str], *, text: bool = False) -> subprocess.CompletedProcess:
    result = subprocess.run(
        ["git", "--no-replace-objects", "-c", "core.safeRepository=*", *args],
        cwd=root, env=git_environment(), stdout=subprocess.PIPE, stderr=subprocess.PIPE,
        text=text, check=False,
    )
    if result.returncode:
        detail = result.stderr.strip() if text else result.stderr.decode("utf-8", "replace").strip()
        raise ValueError(f"sealed Git command failed: {detail[:240]}")
    return result


def git_path(value: bytes, source: str) -> str:
    try:
        path = value.decode("utf-8")
    except UnicodeDecodeError as error:
        raise ValueError(f"{source} path is not UTF-8") from error
    if not path or "\0" in path or PurePosixPath(path).is_absolute() or ".." in PurePosixPath(path).parts:
        raise ValueError(f"invalid {source} path: {path!r}")
    return path


def live_submodule_files(root: Path, prefix: str) -> set[str]:
    seen: dict[str, str] = {}
    files_found: set[str] = set()
    for base, dirs, files in os.walk(root, followlinks=False):
        base_path = Path(base)
        if base_path == root:
            dirs[:] = [name for name in dirs if name != ".git"]
            files = [name for name in files if name != ".git"]
        for name in sorted(dirs):
            path = base_path / name
            if path.is_symlink():
                raise ValueError(f"symlinked submodule input is forbidden: {prefix}/{path.relative_to(root).as_posix()}")
        for name in [*sorted(dirs), *sorted(files)]:
            path = base_path / name
            relative_path = path.relative_to(root).as_posix()
            folded = relative_path.casefold()
            previous = seen.get(folded)
            if previous is not None and previous != relative_path:
                raise ValueError(f"case-colliding submodule paths: {prefix}/{previous} and {prefix}/{relative_path}")
            seen[folded] = relative_path
            if name in files:
                if path.is_symlink() or not path.is_file():
                    raise ValueError(f"symlinked or non-file submodule input is forbidden: {prefix}/{relative_path}")
                files_found.add(relative_path)
    return files_found


def submodule_inputs(root: Path, prefix: str, commit: str) -> dict[str, dict[str, str | bytes]]:
    checkout = root / prefix
    if not checkout.is_dir() or checkout.is_symlink():
        raise ValueError(f"submodule checkout is unavailable: {prefix}")
    head = git(checkout, ["rev-parse", "--verify", "HEAD"], text=True).stdout.strip()
    if head != commit:
        raise ValueError(f"submodule gitlink pin mismatch: {prefix}")
    live_files = live_submodule_files(checkout, prefix)
    tree = git(checkout, ["ls-tree", "-r", "-z", commit]).stdout
    entries: dict[str, dict[str, str | bytes]] = {}
    folded: dict[str, str] = {}
    for record in tree.split(b"\0"):
        if not record:
            continue
        metadata, separator, raw_path = record.partition(b"\t")
        match = re.fullmatch(rb"([0-9]{6}) blob ([0-9a-f]{40})", metadata)
        if not separator or not match:
            raise ValueError(f"unsupported tracked submodule entry in {prefix}")
        mode = match.group(1).decode()
        path = git_path(raw_path, "submodule")
        canonical = path.casefold()
        if canonical in folded and folded[canonical] != path:
            raise ValueError(f"case-colliding submodule paths: {prefix}/{folded[canonical]} and {prefix}/{path}")
        folded[canonical] = path
        if mode == "120000":
            raise ValueError(f"symlinked submodule input is forbidden: {prefix}/{path}")
        if mode not in {"100644", "100755"}:
            raise ValueError(f"unsupported submodule input mode {mode}: {prefix}/{path}")
        blob = match.group(2).decode()
        data = git(checkout, ["cat-file", "blob", blob]).stdout
        live = checkout / Path(*PurePosixPath(path).parts)
        if not live.is_file() or live.is_symlink() or live.read_bytes() != data:
            raise ValueError(f"submodule worktree drift: {prefix}/{path}")
        entries[f"{prefix}/{path}"] = {
            "source": f"submodule:{commit}:{path}",
            "gitlink": commit,
            "blob": blob,
            "mode": mode,
            "data": data,
        }
    if live_files != {path.removeprefix(prefix + "/") for path in entries}:
        raise ValueError(f"dirty or untracked submodule input: {prefix}")
    index = git(checkout, ["ls-files", "-z", "--stage"]).stdout
    indexed: dict[str, tuple[str, str]] = {}
    for record in index.split(b"\0"):
        if not record:
            continue
        metadata, separator, raw_path = record.partition(b"\t")
        match = re.fullmatch(rb"([0-9]{6}) ([0-9a-f]{40}) 0", metadata)
        if not separator or not match:
            raise ValueError(f"conflicted or malformed submodule index: {prefix}")
        indexed[git_path(raw_path, "submodule index")] = (match.group(1).decode(), match.group(2).decode())
    expected = {path.removeprefix(prefix + "/"): (str(entry["mode"]), str(entry["blob"])) for path, entry in entries.items()}
    if indexed != expected:
        raise ValueError(f"dirty or untracked submodule input: {prefix}")
    for entry in entries.values():
        entry.pop("mode")
    return entries


def tracked(root: Path) -> tuple[set[str], dict[str, dict[str, str | bytes]]]:
    result = git(root, ["ls-files", "-z", "--stage"]).stdout
    regular: set[str] = set()
    submodules: dict[str, dict[str, str | bytes]] = {}
    for record in result.split(b"\0"):
        if not record:
            continue
        metadata, separator, raw_path = record.partition(b"\t")
        match = re.fullmatch(rb"([0-9]{6}) ([0-9a-f]{40}) ([0-3])", metadata)
        if not separator or not match or match.group(3) != b"0":
            raise ValueError("conflicted or malformed superproject index")
        mode = match.group(1).decode()
        path = git_path(raw_path, "superproject")
        if mode == "160000":
            submodules.update(submodule_inputs(root, path, match.group(2).decode()))
        elif mode in {"100644", "100755"}:
            regular.add(path)
        elif mode == "120000":
            raise ValueError(f"symlinked package candidate is forbidden: {path}")
        else:
            raise ValueError(f"unsupported superproject input mode {mode}: {path}")
    return regular, submodules


def all_files(root: Path):
    for base, dirs, files in os.walk(root, followlinks=False):
        base_path = Path(base)
        kept = []
        for name in sorted(dirs):
            path = base_path / name
            if python_cache(path):
                raise ValueError(f"generated Python bytecode is forbidden: {relative(root, path)}")
            if name in EXCLUDED:
                continue
            if path.is_symlink():
                raise ValueError(f"symlinked directory is forbidden: {relative(root, path)}")
            kept.append(name)
        dirs[:] = kept
        for name in sorted(files):
            path = base_path / name
            if python_cache(path):
                raise ValueError(f"generated Python bytecode is forbidden: {relative(root, path)}")
            if path.is_symlink():
                raise ValueError(f"symlinked package candidate is forbidden: {relative(root, path)}")
            if path.is_file():
                yield path


def seed(path: str, file: Path) -> bool:
    if path.startswith("java-tron/"):
        return path.startswith("java-tron/protocol/src/main/protos/") and file.suffix == ".proto"
    if path.startswith("rust-tron/"):
        return file.name in SPECIAL_NAMES or file.suffix in SOURCE_SUFFIXES | CONFIG_SUFFIXES | SERVICE_SUFFIXES or "/scripts/" in path or "/packaging/" in path or "/composition/" in path
    if path in {"Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "rust-toolchain"}:
        return True
    if path.startswith(("scripts/", "packaging/")) or file.name.startswith("Dockerfile") or file.suffix in SERVICE_SUFFIXES:
        return True
    return False

def expand_target(root: Path, target: Path, source: str, globs: tuple[str, ...] = ()) -> set[Path]:
    if not target.exists():
        raise ValueError(f"missing referenced input from {source}: {relative(root, target)}")
    if target.is_symlink():
        raise ValueError(f"symlinked referenced input from {source}: {relative(root, target)}")
    if target.is_file():
        return {target}
    if not target.is_dir():
        raise ValueError(f"non-file reference from {source}: {relative(root, target)}")
    result = set()
    for path in all_files(target):
        rel = path.relative_to(target).as_posix()
        if not globs or any(fnmatch.fnmatchcase(rel, pattern) for pattern in globs):
            result.add(path)
    return result


def cargo_refs(root: Path, manifest: Path) -> set[Path]:
    source = relative(root, manifest)
    try:
        doc = tomllib.loads(manifest.read_text(encoding="utf-8"))
    except (tomllib.TOMLDecodeError, UnicodeError) as error:
        raise ValueError(f"invalid Cargo manifest {source}: {error}") from error
    refs: set[Path] = set()
    parent = manifest.parent
    package = doc.get("package", {}) if isinstance(doc.get("package", {}), dict) else {}
    include = tuple(package.get("include", ())) if isinstance(package.get("include", ()), list) else ()
    exclude = tuple(package.get("exclude", ())) if isinstance(package.get("exclude", ()), list) else ()
    package_files = expand_target(root, parent, source)
    if include:
        package_files = {p for p in package_files if any(fnmatch.fnmatchcase(p.relative_to(parent).as_posix(), x) for x in include)}
    if exclude:
        package_files = {p for p in package_files if not any(fnmatch.fnmatchcase(p.relative_to(parent).as_posix(), x) for x in exclude)}
    refs.update(package_files)
    build = package.get("build")
    if isinstance(build, str):
        refs.update(expand_target(root, safe_path(root, parent, build, source), source))
    sections = [doc.get("dependencies", {}), doc.get("dev-dependencies", {}), doc.get("build-dependencies", {})]
    target = doc.get("target", {})
    if isinstance(target, dict):
        for cfg in target.values():
            if isinstance(cfg, dict):
                sections.extend(cfg.get(k, {}) for k in ("dependencies", "dev-dependencies", "build-dependencies"))
    workspace = doc.get("workspace", {})
    if isinstance(workspace, dict):
        sections.append(workspace.get("dependencies", {}))
        for member in workspace.get("members", ()) if isinstance(workspace.get("members", ()), list) else ():
            refs.update(expand_target(root, safe_path(root, parent, member, source), source))
    for section in sections:
        if not isinstance(section, dict):
            continue
        for spec in section.values():
            if isinstance(spec, dict) and isinstance(spec.get("path"), str):
                refs.update(expand_target(root, safe_path(root, parent, spec["path"], source), source))
    return refs


def textual_refs(root: Path, path: Path) -> set[Path]:
    source = relative(root, path)
    if path.suffix not in REFERENCE_TEXT and path.name not in {"build.rs", "Dockerfile", "Makefile"}:
        return set()
    try:
        text = path.read_text(encoding="utf-8")
    except UnicodeError as error:
        raise ValueError(f"non-UTF-8 reference source {source}") from error
    values = set(re.findall(r'(?:include(?:_str|_bytes)?!|rerun-if-changed\s*=)\s*\(?\s*["\']([^"\']+)', text))
    if path.suffix in {".toml", ".yaml", ".yml", ".conf", ".json", ".service", ".container", ".socket", ".timer"} or path.name in {"Dockerfile", "Makefile"}:
        values.update(re.findall(r'(?m)^\s*(?:include|env_file|dockerfile|context|file|source|script|command)\s*[:=]\s*["\']?([^"\'\s,)#]+)', text))
    if path.suffix in {".sh", ".service", ".container"} or path.name.startswith("Dockerfile"):
        values.update(re.findall(r'(?<![A-Za-z0-9_.-])((?:\.\.?/)?(?:tools|scripts|packaging|rust-tron|fixtures|java-tron)/[A-Za-z0-9_./-]+)', text))
    refs = set()
    for value in values:
        if value.startswith(("http://", "https://", "$", "${")):
            continue
        base = root if value.startswith(("tools/", "scripts/", "packaging/", "rust-tron/", "fixtures/", "java-tron/")) else path.parent
        target = safe_path(root, base, value, source)
        refs.update(expand_target(root, target, source))
    return refs


def kind(path: Path, name: str) -> str:
    if path.name in {"Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "rust-toolchain"}:
        return "rust-build-selection"
    if path.name == "build.rs" or path.suffix in {".proto", ".c", ".cc", ".cpp", ".h", ".hpp", ".a", ".so"}:
        return "codegen-build"
    if name.startswith(("scripts/", "rust-tron/scripts/")):
        return "operator-script"
    if path.name.startswith("Dockerfile") or path.suffix in SERVICE_SUFFIXES or "compose" in path.name or "packaging/" in name or "composition/" in name:
        return "service-composition"
    if path.suffix in SOURCE_SUFFIXES:
        return "implementation-source"
    return "runtime-configuration"

def executable_identity(name: str, required_by: set[str], configuration: tuple[str, ...] = ()) -> dict:
    config = []
    values = {variable: os.environ.get(variable) for variable in configuration}
    for variable, value in values.items():
        config.append({"name": variable, "resolution": "set" if value is not None else "unset", "value": value or "", "value_sha256": hashlib.sha256(value.encode()).hexdigest() if value is not None else ""})
    configured = values.get("PROTOC") if name == "protoc" else None
    resolved = configured or shutil.which(name)
    if resolved is None:
        return {"name": name, "kind": "executable", "required_by": sorted(required_by), "resolution": "unresolved", "path": "", "sha256": "", "version": "", "configuration": config}
    candidate = Path(resolved)
    if not candidate.is_absolute():
        candidate = Path(shutil.which(resolved) or resolved)
    try:
        path = candidate.resolve(strict=True)
    except OSError:
        return {"name": name, "kind": "executable", "required_by": sorted(required_by), "resolution": "unresolved", "path": "", "sha256": "", "version": "", "configuration": config}
    if not path.is_file():
        return {"name": name, "kind": "executable", "required_by": sorted(required_by), "resolution": "unresolved", "path": "", "sha256": "", "version": "", "configuration": config}
    version_result = subprocess.run([str(path), "--version"], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, check=False, timeout=10)
    version = version_result.stdout.strip().splitlines()[0][:240] if version_result.stdout.strip() else f"exit:{version_result.returncode}"
    return {"name": name, "kind": "executable", "required_by": sorted(required_by), "resolution": "resolved", "path": path.as_posix(), "sha256": sha(path), "version": version, "configuration": config}


def ambient_dependencies(root: Path, selected: set[Path]) -> list[dict]:
    requirements: dict[tuple[str, tuple[str, ...]], set[str]] = {}
    for path in selected:
        source = relative(root, path)
        try:
            text = path.read_text(encoding="utf-8")
        except (UnicodeError, OSError):
            continue
        if path.name == "build.rs" and re.search(r"(?:prost_build::Config::new\(\)|prost_build::compile_protos)", text):
            requirements.setdefault(("protoc", ("PROTOC", "PROTOC_INCLUDE")), set()).add(source)
        first = text.splitlines()[0] if text else ""
        shebang = re.fullmatch(r"#!\s*(/[^\s]+)(?:\s+([^\s]+).*)?", first)
        if shebang:
            executable = shebang.group(2) if Path(shebang.group(1)).name == "env" and shebang.group(2) else Path(shebang.group(1)).name
            requirements.setdefault((Path(executable).name, ()), set()).add(source)
    return [executable_identity(name, sources, config) for (name, config), sources in sorted(requirements.items())]


def inventory(root: Path) -> dict:
    tracked_paths, submodule_paths = tracked(root)
    selected = {p for p in all_files(root) if seed(relative(root, p), p)}
    queue = list(selected)
    while queue:
        path = queue.pop()
        refs = cargo_refs(root, path) if path.name == "Cargo.toml" else textual_refs(root, path)
        for ref in refs:
            name = relative(root, ref)
            if name not in tracked_paths and name not in submodule_paths:
                raise ValueError(f"untracked package input: {name}")
            if ref not in selected:
                selected.add(ref)
                queue.append(ref)
    items = []
    for path in sorted(selected):
        name = relative(root, path)
        submodule = submodule_paths.get(name)
        if submodule is not None:
            items.append({
                "path": name,
                "sha256": sha_bytes(submodule["data"]),
                "kind": kind(path, name),
                "source": submodule["source"],
                "gitlink": submodule["gitlink"],
                "blob": submodule["blob"],
            })
        elif name in tracked_paths:
            items.append({"path": name, "sha256": sha(path), "kind": kind(path, name)})
        else:
            raise ValueError(f"untracked package input: {name}")
    ambient = ambient_dependencies(root, selected)
    bound = {"inputs": items, "ambient_dependencies": ambient}
    return {"schema": "package-input-inventory/v1", **bound, "inventory_digest": hashlib.sha256(canonical(bound)).hexdigest()}


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=Path.cwd())
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args()
    try:
        data = inventory(args.root.resolve())
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        print(f"package-input-inventory: error: {error}", file=sys.stderr)
        return 1
    print(json.dumps(data, sort_keys=True, separators=(",", ":") if args.json else (",", ": "), indent=None if args.json else 2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
