#!/usr/bin/env python3
"""Create or validate deterministic, staged, isolated migration-evidence/v1 evidence."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import stat
import subprocess
import sys
import tempfile
from pathlib import Path, PurePosixPath

SCHEMA = "migration-evidence/v1"
CANON = "UTF-8 JSON, sorted keys, separators comma/colon, manifest_digest omitted"
ZERO = hashlib.sha256(b"").hexdigest()
ENVIRONMENT = {"PATH": "/usr/bin:/bin", "LANG": "C", "LC_ALL": "C", "HOME": ".migration-home", "TMPDIR": ".migration-tmp", "PYTHONDONTWRITEBYTECODE": "1"}


def canonical(value: object) -> bytes:
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode()


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def safe(path: str) -> str:
    pure = PurePosixPath(path)
    if not path or path.startswith("/") or ".." in pure.parts or "\x00" in path:
        raise ValueError(f"unsafe repository path: {path!r}")
    return pure.as_posix()


def run(root: Path, argv: list[str], **kwargs):
    result = subprocess.run(argv, cwd=root, check=False, **kwargs)
    if result.returncode and kwargs.get("stdout") is not None:
        detail = result.stderr.decode("utf-8", "replace")[:240] if isinstance(result.stderr, bytes) else str(result.stderr)[:240]
        raise ValueError(f"{Path(argv[0]).name} failed: {detail}")
    return result

def load_source(path: Path, name: str):
    import types
    module = types.ModuleType(name)
    module.__file__ = str(path)
    exec(compile(path.read_bytes(), str(path), "exec"), module.__dict__)
    return module


def staged_binding(root: Path, path: str, role: str):
    path = safe(path)
    result = subprocess.run(["git", "ls-files", "--stage", "--", path], cwd=root, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=False)
    rows = result.stdout.splitlines() if result.returncode == 0 else []
    if len(rows) != 1:
        raise ValueError(f"{path}: must have exactly one stage-0 index entry")
    left, name = rows[0].split("\t", 1)
    mode, blob, stage = left.split()
    if stage != "0" or name != path or mode not in {"100644", "100755"}:
        raise ValueError(f"{path}: conflicted, symlinked, gitlinked, or ambiguous input")
    data_result = subprocess.run(["git", "cat-file", "blob", blob], cwd=root, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=False)
    if data_result.returncode:
        raise ValueError(f"{path}: staged blob is unavailable")
    return {"path": path, "role": role, "git_mode": mode, "git_blob": blob, "sha256": sha(data_result.stdout)}, data_result.stdout


def finish(manifest):
    manifest["manifest_digest"] = {"algorithm": "sha256", "canonicalization": CANON, "value": sha(canonical(manifest))}
    return manifest


def validate_digest(manifest, item):
    if not isinstance(manifest, dict) or manifest.get("schema") != SCHEMA or manifest.get("item_id") != item:
        raise ValueError("manifest identity/schema mismatch")
    unsigned = dict(manifest)
    md = unsigned.pop("manifest_digest", None)
    if not isinstance(md, dict) or md.get("algorithm") != "sha256" or md.get("canonicalization") != CANON or md.get("value") != sha(canonical(unsigned)):
        raise ValueError("manifest digest mismatch")


def materialize_index(root: Path, destination: Path):
    validator_path = root / "tools/migration/tracker-validator/validator.py"
    module = load_source(validator_path, "migration_staged_materializer")
    try:
        module.materialize_index(root, destination)
    except module.Error as error:
        raise ValueError(str(error)) from error


def allow_outputs(destination: Path, outputs: list[str]):
    destination.chmod(0o700)
    writable_dirs = {destination}
    for relative in outputs:
        path = destination / safe(relative)
        current = path.parent
        while current != destination:
            writable_dirs.add(current)
            current = current.parent
        if path.exists():
            path.chmod(0o600)
    for directory in sorted(writable_dirs, key=lambda p: len(p.parts)):
        directory.chmod(0o700)


def observed_result(stdout: bytes):
    try:
        value = json.loads(stdout.decode("utf-8"), object_pairs_hook=lambda pairs: unique(pairs))
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise ValueError("acceptance command must emit one closed UTF-8 JSON result") from error
    if not isinstance(value, dict) or set(value) != {"result", "cardinality"} or value["result"] != "passed":
        raise ValueError("acceptance result envelope must contain only passed result and cardinality")
    card = value["cardinality"]
    keys = {"expected", "executed", "passed", "failed", "skipped", "acceptance_clauses", "oracle_cases"}
    if not isinstance(card, dict) or set(card) != keys or any(type(card[k]) is not int or card[k] < 0 for k in keys):
        raise ValueError("acceptance cardinality is malformed")
    if card["executed"] != card["expected"] or card["passed"] != card["expected"] or card["executed"] != card["passed"] + card["failed"] + card["skipped"] or card["failed"] or card["skipped"]:
        raise ValueError("acceptance cardinality is not closed and passing")
    return card


def unique(pairs):
    value = {}
    for key, item in pairs:
        if key in value:
            raise ValueError(f"duplicate JSON result key: {key}")
        value[key] = item
    return value


def scanner(root: Path):
    environment = os.environ.copy()
    environment["PYTHONDONTWRITEBYTECODE"] = "1"
    result = subprocess.run([sys.executable, "-B", str(root / "tools/migration/package-input-inventory/scanner.py"), "--root", str(root), "--json"], cwd=root, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=environment, check=False)
    if result.returncode:
        raise ValueError("package inventory scanner failed: " + result.stderr.decode("utf-8", "replace")[:240])
    try:
        value = json.loads(result.stdout)
    except json.JSONDecodeError as error:
        raise ValueError("package inventory scanner emitted invalid JSON") from error
    bound = {"inputs": value.get("inputs"), "ambient_dependencies": value.get("ambient_dependencies")}
    if set(value) != {"schema", "inputs", "ambient_dependencies", "inventory_digest"} or value.get("schema") != "package-input-inventory/v1" or not isinstance(value.get("ambient_dependencies"), list) or value.get("inventory_digest") != sha(canonical(bound)):
        raise ValueError("package inventory scanner emitted an invalid digest/envelope")
    return value


def validate_standard(root: Path, manifest: object, item: str) -> None:
    if not isinstance(manifest, dict):
        raise ValueError("standard manifest must be a JSON object")
    path = root / "tools/migration/tracker-validator/validator.py"
    module = load_source(path, "migration_tracker_validator")
    try:
        module.validate_standard(root, manifest, item, migrated="bootstrap_migration" in manifest)
        module_rows = module.rows(root)
        acceptance_mapping = module.acceptance_contract(module_rows[item])
    except module.Error as error:
        raise ValueError(str(error)) from error


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("item")
    parser.add_argument("--manifest", type=Path, required=True)
    parser.add_argument("--input", action="append", default=[])
    parser.add_argument("--output", action="append", default=[])
    parser.add_argument("--decision", action="append", default=[])
    parser.add_argument("--package-classification", choices=["packaged", "non-packaged", "not-applicable"], default="not-applicable")
    parser.add_argument("command", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    root = Path.cwd().resolve()
    try:
        expected = root / f"planning/evidence/{args.item}/manifest.json"
        destination = args.manifest.resolve(strict=False)
        if destination != expected:
            raise ValueError(f"manifest path must be {expected.relative_to(root)}")
        if not args.command:
            manifest = json.loads(destination.read_text(encoding="utf-8"), object_pairs_hook=unique)
            validate_standard(root, manifest, args.item)
            print(manifest["manifest_digest"]["value"])
            return 0
        command = args.command[1:] if args.command[0] == "--" else args.command
        if not command:
            raise ValueError("empty command")
        inputs = [safe(path) for path in args.input]
        outputs = [safe(path) for path in args.output]
        decisions = [safe(path) for path in args.decision]
        if len(set(inputs + outputs + decisions)) != len(inputs + outputs + decisions):
            raise ValueError("input/output/decision paths must be unique and disjoint")
        implementation = safe(command[0].removeprefix("./"))
        if not (root / implementation).is_file():
            raise ValueError("command implementation must be a repository file")
        declared = [(path, "input") for path in inputs] + [(path, "output") for path in outputs] + [(path, "input") for path in decisions]
        if implementation not in {path for path, _ in declared}:
            declared.append((implementation, "implementation"))
        staged = {}
        bindings = []
        for path, role in declared:
            binding, data = staged_binding(root, path, role)
            bindings.append(binding)
            staged[path] = data
        if not bindings:
            raise ValueError("at least one exact staged binding is required")
        observed_inventory = scanner(root)
        with tempfile.TemporaryDirectory(prefix="migration-accept-") as temporary:
            isolated = Path(temporary) / "repo"
            isolated.mkdir(mode=0o700)
            materialize_index(root, isolated)
            allow_outputs(isolated, outputs)
            environment = dict(ENVIRONMENT)
            (isolated / environment["HOME"]).mkdir(mode=0o700)
            (isolated / environment["TMPDIR"]).mkdir(mode=0o700)
            result = subprocess.run(command, cwd=isolated, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=environment, check=False, timeout=1800)
            if result.returncode:
                sys.stderr.buffer.write(result.stderr)
                return result.returncode
            card = observed_result(result.stdout)
            for path in outputs:
                produced = isolated / path
                if not produced.is_file() or produced.is_symlink():
                    raise ValueError(f"declared output was not produced as a regular file: {path}")
                data = produced.read_bytes()
                if data != staged[path]:
                    raise ValueError(f"produced output differs from immutable staged binding: {path}")
        decision_refs = []
        for path in decisions:
            identifier = Path(path).stem
            if path != f"planning/decisions/{identifier}.json" or not identifier.startswith("DEC-"):
                raise ValueError(f"decision path is not canonical: {path}")
            decision_refs.append({"id": identifier, "sha256": sha(staged[path])})
        decision_refs.sort(key=lambda value: value["id"])
        package_digest = observed_inventory["inventory_digest"] if args.package_classification == "packaged" else ZERO
        validator_path = root / "tools/migration/tracker-validator/validator.py"
        validator_module = load_source(validator_path, "migration_tracker_mapping")
        acceptance_mapping = validator_module.acceptance_contract(validator_module.rows(root)[args.item])
        if card["acceptance_clauses"] != len(acceptance_mapping) or card["oracle_cases"] != len({case for clause in acceptance_mapping for case in clause["case_ids"]}):
            raise ValueError("observed cardinality does not exactly cover named acceptance clauses/cases")
        manifest = {
            "schema": SCHEMA,
            "item_id": args.item,
            "command": {"argv": command, "exit_status": result.returncode, "stdout_sha256": sha(result.stdout), "stderr_sha256": sha(result.stderr), "environment": environment},
            "bindings": sorted(bindings, key=lambda value: (value["path"], value["role"])),
            "acceptance_mapping": acceptance_mapping,
            "cardinality": card,
            "decisions": decision_refs,
            "package": {"classification": args.package_classification, "inventory_digest": package_digest, "ambient_dependencies": observed_inventory["ambient_dependencies"] if args.package_classification == "packaged" else []},
            "result": "passed",
        }
        finish(manifest)
        expected = root / f"planning/evidence/{args.item}/manifest.json"
        destination = args.manifest.resolve(strict=False)
        destination.parent.mkdir(parents=True, exist_ok=True)
        temporary = destination.with_name(destination.name + ".tmp")
        temporary.write_text(json.dumps(manifest, sort_keys=True, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
        os.replace(temporary, destination)
        print(manifest["manifest_digest"]["value"])
        return 0
    except (OSError, ValueError, json.JSONDecodeError, subprocess.SubprocessError) as error:
        print(f"accept: error: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
