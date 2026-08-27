#!/usr/bin/env python3
"""Execute and authenticate an archived bootstrap evidence manifest."""
from __future__ import annotations

import argparse
import hashlib
import json
import shlex
import subprocess
import sys
from pathlib import Path, PurePosixPath

PIN = "72e31d9156408ed452a82ce602d816b8df6afc60"
SCHEMA = "migration-bootstrap-evidence/v1"
CANON = "RFC8785-compatible UTF-8 JSON: sorted keys, no insignificant whitespace; omit manifest_digest"
COMMANDS = {
    "ORCL-001": ["./tools/oracle/run-java", "--self-check"],
    "ORCL-002": ["./tools/diff/self-test"],
}
CARDINALITIES = {
    "ORCL-001": {"expected": 2, "executed": 2, "passed": 2, "failed": 0, "skipped": 0},
    "ORCL-002": {"expected": 12, "executed": 12, "passed": 12, "failed": 0, "skipped": 0},
}


def canonical(value: object) -> bytes:
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode()


def fail(message: str) -> None:
    raise ValueError(message)


def safe(value: str) -> str:
    pure = PurePosixPath(value)
    if not value or value.startswith("/") or ".." in pure.parts or "\x00" in value:
        fail(f"unsafe bootstrap path: {value!r}")
    return pure.as_posix()


def git(root: Path, *args: str, text: bool = False):
    result = subprocess.run(["git", *args], cwd=root, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=text, check=False)
    if result.returncode:
        fail(f"git {' '.join(args)} failed")
    return result.stdout


def archived_binding(root: Path, binding: object, item: str) -> None:
    if not isinstance(binding, dict) or set(binding) != {"path", "git_mode", "git_blob", "sha256"}:
        fail(f"{item}: malformed archived binding")
    path = safe(binding["path"])
    expected = f"{binding['git_mode']} blob {binding['git_blob']}\t{path}"
    rows = git(root, "ls-tree", "HEAD", "--", path, text=True).splitlines()
    if rows != [expected]:
        fail(f"{item}: archived HEAD path/mode/blob mismatch: {path}")
    data = git(root, "cat-file", "blob", binding["git_blob"])
    if hashlib.sha256(data).hexdigest() != binding["sha256"]:
        fail(f"{item}: archived blob digest mismatch: {path}")


def validate(root: Path, manifest_path: Path) -> dict:
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    item = manifest.get("item_id") if isinstance(manifest, dict) else None
    if item not in COMMANDS or manifest.get("schema") != SCHEMA:
        fail("unsupported bootstrap manifest")
    if manifest.get("bootstrap_scope") != ["ORCL-001", "ORCL-002", "ORCL-004"] or manifest.get("source") != {"java_gitlink_commit": PIN} or manifest.get("result") != "passed":
        fail(f"{item}: bootstrap identity/scope/result mismatch")
    unsigned = dict(manifest)
    digest = unsigned.pop("manifest_digest", None)
    expected_digest = hashlib.sha256(canonical(unsigned)).hexdigest()
    if digest != {"algorithm": "sha256", "canonicalization": CANON, "value": expected_digest}:
        fail(f"{item}: bootstrap manifest digest mismatch")
    validator = manifest.get("validator")
    command = COMMANDS[item]
    if validator != {"command": shlex.join(command), "implementation": command[0].removeprefix("./") if item == "ORCL-002" else "tools/oracle/oracle_manifest.py", "exit_status": 0}:
        fail(f"{item}: bootstrap validator binding mismatch")
    if manifest.get("cardinality") != CARDINALITIES[item]:
        fail(f"{item}: bootstrap cardinality does not match the bound validator policy")
    for binding in manifest.get("inputs", []):
        archived_binding(root, binding, item)
    for output in manifest.get("outputs", []):
        if not isinstance(output, dict) or set(output) != {"path", "sha256"}:
            fail(f"{item}: malformed bootstrap output")
        path = root / safe(output["path"])
        if not path.is_file() or hashlib.sha256(path.read_bytes()).hexdigest() != output["sha256"]:
            fail(f"{item}: bootstrap output mismatch: {output['path']}")
    environment = {"PATH": "/usr/bin:/bin", "LANG": "C", "LC_ALL": "C", "HOME": "/dev/null", "PYTHONDONTWRITEBYTECODE": "1"}
    result = subprocess.run(command, cwd=root, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=environment, check=False, timeout=1800)
    if result.returncode != validator["exit_status"]:
        fail(f"{item}: bound bootstrap validator failed: {result.stderr.decode('utf-8', 'replace')[:240]}")
    return {"item_id": item, "bootstrap_digest": expected_digest, "validator_exit_status": result.returncode, "validator_stdout_sha256": hashlib.sha256(result.stdout).hexdigest(), "validator_stderr_sha256": hashlib.sha256(result.stderr).hexdigest()}


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--repo-root", type=Path, default=Path.cwd())
    parser.add_argument("manifest", type=Path)
    args = parser.parse_args()
    try:
        root = args.repo_root.resolve(strict=True)
        manifest = args.manifest if args.manifest.is_absolute() else root / args.manifest
        print(json.dumps(validate(root, manifest), sort_keys=True, separators=(",", ":")))
        return 0
    except (OSError, ValueError, json.JSONDecodeError, subprocess.SubprocessError) as error:
        print(f"bootstrap-policy: error: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
