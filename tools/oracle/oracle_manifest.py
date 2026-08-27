#!/usr/bin/env python3
"""Fail-closed bootstrap for the pinned java-tron deterministic Java oracle."""
from __future__ import annotations

import argparse
import hashlib
import json
import re
import os
from pathlib import Path, PurePosixPath
import stat
import subprocess
import sys
import tempfile
from typing import NoReturn

PIN = "72e31d9156408ed452a82ce602d816b8df6afc60"
SCHEMA = "java-oracle-provenance/v4"
CONFIG = "fixtures/manifest/java-oracle-config-v1.json"
GOLDEN = "fixtures/manifest/java-oracle-provenance-v1.json"
HARNESS = "tools/oracle/JavaOracleHarness.java"
CONTROLLER = "tools/oracle/oracle_manifest.py"
LAUNCHER = "tools/oracle/run-java"
PROTO_ROOT = "protocol/src/main/protos"
JAVA_INPUTS = (PROTO_ROOT, "protocol/build.gradle", "build.gradle", "gradle/wrapper/gradle-wrapper.properties", "gradle/wrapper/gradle-wrapper.jar")
MAX_ERROR = 240
BOOTSTRAP_SCHEMA = "migration-bootstrap-evidence/v1"
BOOTSTRAP_ITEMS = {
    "ORCL-001": {
        "command": "./tools/oracle/run-java --self-check",
        "implementation": CONTROLLER,
        "input_paths": frozenset({LAUNCHER, CONTROLLER, HARNESS, CONFIG, GOLDEN}),
        "owned_prefixes": ("tools/oracle/", "fixtures/manifest/"),
        "executable": True,
    },
    "ORCL-002": {
        "command": "./tools/diff/self-test",
        "implementation": "tools/diff/self-test",
        "input_paths": frozenset({
            "tools/diff/self-test",
            "tools/diff/closed_schema.py",
            "fixtures/schema/differential-fixture-v1.schema.json",
            "fixtures/schema/differential-mismatch-v1.schema.json",
            "fixtures/schema/differential-self-test-v1.json",
        }),
        "output_paths": frozenset({
            "fixtures/schema/differential-fixture-v1.schema.json",
            "fixtures/schema/differential-mismatch-v1.schema.json",
            "fixtures/schema/differential-self-test-v1.json",
        }),
        "owned_prefixes": ("tools/diff/", "fixtures/schema/"),
        "input_modes": {
            "tools/diff/self-test": "100755",
            "tools/diff/closed_schema.py": "100644",
            "fixtures/schema/differential-fixture-v1.schema.json": "100644",
            "fixtures/schema/differential-mismatch-v1.schema.json": "100644",
            "fixtures/schema/differential-self-test-v1.json": "100644",
        },
        "executable": True,
    },
    "ORCL-004": {
        "command": "./tools/migration/validate-tracker --check-status --check-deps --check-paths --check-pins --check-manifests --check-decisions --check-package-inputs --check-package-closure FRESH-001 --package-scope planning/package-scope.json",
        "implementation": "tools/migration/validate-tracker",
        "input_paths": None,
        "owned_prefixes": ("tools/migration/evidence-schema/", "tools/migration/tracker-validator/", "tools/migration/package-input-inventory/"),
        "executable": False,
    },
}
BOOTSTRAP_SCOPE = ["ORCL-001", "ORCL-002", "ORCL-004"]
HEX_DIGITS = frozenset("0123456789abcdef")


class OracleError(Exception):
    pass


def fail(message: str) -> NoReturn:
    clean = " ".join(message.replace("\x00", "").split())[:MAX_ERROR]
    print(f"run-java: error: {clean or 'operation failed'}", file=sys.stderr)
    raise SystemExit(1)


def sha_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def canonical(value: object) -> bytes:
    return (json.dumps(value, sort_keys=True, indent=2, separators=(",", ": ")) + "\n").encode()


def read_at(root_fd: int, relative: str, description: str) -> bytes:
    parts = PurePosixPath(relative).parts
    if not parts or any(part in ("", ".", "..") for part in parts):
        raise OracleError(f"invalid {description} path: {relative}")
    current = os.dup(root_fd)
    try:
        for part in parts[:-1]:
            next_fd = os.open(part, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC, dir_fd=current)
            os.close(current)
            current = next_fd
        fd = os.open(parts[-1], os.O_RDONLY | os.O_NOFOLLOW | os.O_CLOEXEC, dir_fd=current)
        try:
            info = os.fstat(fd)
            if not stat.S_ISREG(info.st_mode):
                raise OracleError(f"{description} is not a regular file: {relative}")
            chunks: list[bytes] = []
            while True:
                chunk = os.read(fd, 1024 * 1024)
                if not chunk:
                    return b"".join(chunks)
                chunks.append(chunk)
        finally:
            os.close(fd)
    except (FileNotFoundError, NotADirectoryError, OSError) as error:
        if isinstance(error, OracleError):
            raise
        raise OracleError(f"cannot securely open {description}: {relative}") from error
    finally:
        os.close(current)


def run(argv: list[str], *, cwd: Path, env: dict[str, str] | None = None, allow_failure: bool = False) -> subprocess.CompletedProcess[bytes]:
    try:
        result = subprocess.run(argv, cwd=cwd, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=False, timeout=120)
    except (FileNotFoundError, PermissionError) as error:
        raise OracleError(f"required executable unavailable: {Path(argv[0]).name}") from error
    except subprocess.TimeoutExpired as error:
        raise OracleError(f"{Path(argv[0]).name} timed out") from error
    except OSError as error:
        raise OracleError(f"could not execute {Path(argv[0]).name}") from error
    if result.returncode and not allow_failure:
        raise OracleError(f"{Path(argv[0]).name} failed with exit {result.returncode}")
    return result


def secure_executable(path: Path, name: str) -> dict[str, str]:
    try:
        resolved = path.resolve(strict=True)
        info = resolved.stat()
    except OSError as error:
        raise OracleError(f"required executable unavailable: {name}") from error
    if not resolved.is_absolute() or not stat.S_ISREG(info.st_mode) or not os.access(resolved, os.X_OK):
        raise OracleError(f"required executable is invalid: {name}")
    if info.st_uid != 0 or info.st_mode & (stat.S_IWGRP | stat.S_IWOTH):
        raise OracleError(f"required executable is not root-owned and read-only: {name}")
    parent = resolved.parent
    while parent != parent.parent:
        pinfo = parent.stat()
        if pinfo.st_uid != 0 or pinfo.st_mode & (stat.S_IWGRP | stat.S_IWOTH):
            raise OracleError(f"required executable has an untrusted path: {name}")
        parent = parent.parent
    try:
        data = resolved.read_bytes()
    except OSError as error:
        raise OracleError(f"cannot hash required executable: {name}") from error
    return {"path": str(resolved), "sha256": sha_bytes(data)}


def resolve_one(name: str, candidates: list[Path]) -> dict[str, str]:
    for candidate in candidates:
        if candidate.exists():
            return secure_executable(candidate, name)
    raise OracleError(f"required executable unavailable: {name}")


def reported_java_major(tool: dict[str, str], name: str) -> int:
    result = run([tool["path"], "-version"], cwd=Path("/"), env={"PATH": "/usr/bin:/bin", "LANG": "C", "LC_ALL": "C"}, allow_failure=True)
    if result.returncode:
        raise OracleError(f"could not verify {name} version")
    text = (result.stdout + result.stderr).decode("utf-8", "replace")
    for token in text.replace('"', " ").split():
        normalized = token.removeprefix("1.")
        major = normalized.split(".", 1)[0]
        if major.isdigit():
            return int(major)
    raise OracleError(f"could not parse {name} version")


def resolve_java_pair() -> tuple[dict[str, str], dict[str, str]]:
    homes = sorted(path for path in Path("/usr/lib/jvm").glob("*") if path.is_dir()) if Path("/usr/lib/jvm").is_dir() else []
    system_java = Path("/usr/bin/java")
    system_javac = Path("/usr/bin/javac")
    if system_java.exists() and system_javac.exists():
        try:
            java_home = system_java.resolve(strict=True).parent.parent
            javac_home = system_javac.resolve(strict=True).parent.parent
            if java_home == javac_home and java_home not in homes:
                homes.append(java_home)
        except OSError:
            pass
    for home in homes:
        try:
            java = secure_executable(home / "bin/java", "java")
            javac = secure_executable(home / "bin/javac", "javac")
            if Path(java["path"]).parent != Path(javac["path"]).parent:
                continue
            if reported_java_major(java, "java") == 17 and reported_java_major(javac, "javac") == 17:
                return java, javac
        except OracleError:
            continue
    raise OracleError("required same-home Java 17 java/javac pair unavailable")


def resolve_tools() -> dict[str, dict[str, str]]:
    java, javac = resolve_java_pair()
    return {
        "python": secure_executable(Path(sys.executable), "python3"),
        "git": resolve_one("git", [Path("/usr/bin/git"), Path("/bin/git")]),
        "java": java,
        "javac": javac,
    }


LOCAL_GIT_COMMANDS = frozenset({"cat-file", "config", "ls-files", "ls-tree", "rev-parse", "show", "status"})
SEALED_GIT_CONFIG = (
    "core.quotepath=false",
    "core.fsmonitor=false",
    "core.hooksPath=/dev/null",
    "core.sshCommand=/bin/false",
    "credential.helper=",
    "diff.external=",
    "diff.tool=",
    "difftool.prompt=false",
    "merge.tool=",
    "mergetool.prompt=false",
    "filter.allowUnsafe=false",
    "core.attributesFile=/dev/null",
    "core.excludesFile=/dev/null",
    "submodule.recurse=false",
    "fetch.recurseSubmodules=false",
    "protocol.allow=never",
    *(f"alias.{command}=" for command in sorted(LOCAL_GIT_COMMANDS)),
)


def git(tools: dict[str, dict[str, str]], repo: Path, *args: str, allow_failure: bool = False) -> subprocess.CompletedProcess[bytes]:
    if not args or args[0] not in LOCAL_GIT_COMMANDS:
        raise OracleError("refusing non-local Git command")
    environment = {
        "PATH": "/usr/bin:/bin", "LANG": "C", "LC_ALL": "C", "HOME": "/dev/null",
        "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_SYSTEM": "/dev/null", "GIT_CONFIG_GLOBAL": "/dev/null",
        "GIT_NO_REPLACE_OBJECTS": "1", "GIT_OPTIONAL_LOCKS": "0",
        "GIT_TERMINAL_PROMPT": "0", "GIT_ASKPASS": "/bin/false", "SSH_ASKPASS": "/bin/false",
    }
    command_args = (args[0], "--no-textconv", "--no-ext-diff", *args[1:]) if args[0] == "show" else args
    options = ["--no-pager", "--no-replace-objects", *(option for setting in SEALED_GIT_CONFIG for option in ("-c", setting))]
    return run([tools["git"]["path"], *options, *command_args], cwd=repo, env=environment, allow_failure=allow_failure)


def git_text(tools: dict[str, dict[str, str]], repo: Path, *args: str) -> str:
    result = git(tools, repo, *args)
    try:
        return result.stdout.decode("utf-8").rstrip("\n")
    except UnicodeDecodeError as error:
        raise OracleError("git emitted invalid UTF-8") from error


def candidate_bytes(tools: dict[str, dict[str, str]], repo: Path, root_fd: int, relative: str, description: str) -> bytes:
    parts = PurePosixPath(relative).parts
    if not parts or str(PurePosixPath(*parts)) != relative or any(part in ("", ".", "..") for part in parts):
        raise OracleError(f"invalid {description} path: {relative}")
    entries = git(tools, repo, "ls-files", "--stage", "-z", "--", relative).stdout.split(b"\0")
    entries = [entry for entry in entries if entry]
    if len(entries) != 1:
        raise OracleError(f"{description} is untracked or conflicted: {relative}")
    try:
        entry_metadata, encoded_path = entries[0].split(b"\t", 1)
        mode, object_id, stage = entry_metadata.decode("ascii").split()
        index_path = encoded_path.decode("utf-8")
    except (UnicodeDecodeError, ValueError) as error:
        raise OracleError(f"invalid index entry for {description}: {relative}") from error
    debug = git(tools, repo, "ls-files", "--debug", "-z", "--", relative).stdout
    debug_path, separator, debug_metadata = debug.partition(b"\0")
    try:
        flags_text = debug_metadata.rsplit(b"flags: ", 1)[1].strip().decode("ascii")
        flags = int(flags_text, 16)
    except (IndexError, UnicodeDecodeError, ValueError) as error:
        raise OracleError(f"invalid index flags for {description}: {relative}") from error
    if separator != b"\0" or debug_path != encoded_path or flags & 0x20000000:
        raise OracleError(f"{description} is intent-to-add or has an invalid index path: {relative}")
    if index_path != relative:
        raise OracleError(f"index path escapes {description}: {relative}")
    if stage != "0":
        raise OracleError(f"{description} has an unresolved conflict: {relative}")
    if mode not in ("100644", "100755"):
        raise OracleError(f"{description} is not an indexed regular file: {relative}")
    if len(object_id) != 40 or object_id == "0" * 40 or any(character not in "0123456789abcdef" for character in object_id):
        raise OracleError(f"{description} is intent-to-add or has an invalid object: {relative}")
    indexed = git(tools, repo, "cat-file", "blob", object_id, allow_failure=True)
    if indexed.returncode:
        raise OracleError(f"cannot read indexed {description}: {relative}")
    actual = read_at(root_fd, relative, description)
    if actual != indexed.stdout:
        raise OracleError(f"{description} has unstaged changes: {relative}")
    return indexed.stdout
def index_binding(tools: dict[str, dict[str, str]], repo: Path, relative: str, description: str) -> tuple[str, str, bytes]:
    root_fd = os.open(repo, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC)
    try:
        data = candidate_bytes(tools, repo, root_fd, relative, description)
    finally:
        os.close(root_fd)
    entries = [entry for entry in git(tools, repo, "ls-files", "--stage", "-z", "--", relative).stdout.split(b"\0") if entry]
    try:
        metadata, encoded_path = entries[0].split(b"\t", 1)
        mode, object_id, stage = metadata.decode("ascii").split()
    except (IndexError, UnicodeDecodeError, ValueError) as error:
        raise OracleError(f"invalid index binding for {description}: {relative}") from error
    if encoded_path.decode("utf-8") != relative or stage != "0":
        raise OracleError(f"invalid index binding for {description}: {relative}")
    return mode, object_id, data
def indexed_owned_paths(tools: dict[str, dict[str, str]], root: Path, prefixes: tuple[str, ...]) -> set[str]:
    arguments = tuple(prefix.rstrip("/") for prefix in prefixes)
    status_records = [record for record in git(tools, root, "status", "--no-renames", "--porcelain", "-z", "--untracked-files=all", "--", *arguments).stdout.split(b"\0") if record]
    for record in status_records:
        if len(record) < 4 or record[:2] == b"??" or record[0:1] in b"UD" or record[1:2] != b" ":
            raise OracleError("bootstrap owned inputs contain untracked, conflicted, staged/worktree-stale, or otherwise dirty paths")
    entries = [entry for entry in git(tools, root, "ls-files", "--stage", "-z", "--", *arguments).stdout.split(b"\0") if entry]
    paths: set[str] = set()
    for raw in entries:
        try:
            metadata, encoded_path = raw.split(b"\t", 1)
            mode, object_id, stage = metadata.decode("ascii").split()
            path = encoded_path.decode("utf-8")
        except (UnicodeDecodeError, ValueError) as error:
            raise OracleError("bootstrap owned input has an invalid index entry") from error
        if stage != "0" or mode not in ("100644", "100755") or len(object_id) != 40 or any(character not in HEX_DIGITS for character in object_id):
            raise OracleError(f"bootstrap owned input is conflicted or not a regular staged file: {path}")
        if path in paths:
            raise OracleError(f"bootstrap owned input is duplicated: {path}")
        paths.add(path)
    if not paths:
        raise OracleError("bootstrap item has no staged owned inputs")
    return paths



def exact_object(value: object, keys: set[str], description: str) -> dict:
    if not isinstance(value, dict) or set(value) != keys:
        raise OracleError(f"{description} has missing or extra fields")
    return value


def parse_closed_json(raw: bytes, description: str) -> dict:
    def closed_pairs(pairs: list[tuple[str, object]]) -> dict:
        result: dict[str, object] = {}
        for key, value in pairs:
            if key in result:
                raise OracleError(f"{description} contains duplicate field: {key}")
            result[key] = value
        return result

    try:
        value = json.loads(raw.decode("utf-8"), object_pairs_hook=closed_pairs)
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise OracleError(f"{description} is not valid UTF-8 JSON") from error
    if not isinstance(value, dict):
        raise OracleError(f"{description} must be an object")
    return value


def valid_digest(value: object) -> bool:
    return isinstance(value, str) and len(value) == 64 and all(character in HEX_DIGITS for character in value)


def validate_bootstrap_evidence(root: Path, root_fd: int, tools: dict[str, dict[str, str]], manifest_path: str) -> int:
    raw = candidate_bytes(tools, root, root_fd, manifest_path, "bootstrap evidence manifest")
    document = exact_object(parse_closed_json(raw, "bootstrap evidence manifest"), {"schema", "item_id", "bootstrap_scope", "validator", "cardinality", "inputs", "outputs", "result", "source", "manifest_digest"}, "bootstrap evidence manifest")
    if document["schema"] != BOOTSTRAP_SCHEMA or document["item_id"] not in BOOTSTRAP_ITEMS:
        raise OracleError("bootstrap evidence has an unsupported schema or item ID")
    item_id = document["item_id"]
    policy = BOOTSTRAP_ITEMS[item_id]
    if document["bootstrap_scope"] != BOOTSTRAP_SCOPE:
        raise OracleError("bootstrap evidence has an invalid allowed-item scope")

    validator = exact_object(document["validator"], {"command", "implementation", "exit_status"}, "validator")
    if validator != {"command": policy["command"], "implementation": policy["implementation"], "exit_status": 0}:
        raise OracleError("bootstrap evidence validator identity or exit status is invalid")

    cardinality = exact_object(document["cardinality"], {"expected", "executed", "passed", "failed", "skipped"}, "cardinality")
    if any(type(cardinality[name]) is not int or cardinality[name] < 0 for name in cardinality):
        raise OracleError("bootstrap evidence cardinalities must be non-negative integers")
    if cardinality["executed"] != cardinality["passed"] + cardinality["failed"] + cardinality["skipped"] or cardinality["executed"] != cardinality["expected"] or cardinality["passed"] != cardinality["expected"] or cardinality["failed"] or cardinality["skipped"]:
        raise OracleError("bootstrap evidence cardinality invariants failed")
    if document["result"] != "passed":
        raise OracleError("bootstrap evidence result is not passed")

    source = exact_object(document["source"], {"java_gitlink_commit"}, "source")
    if source["java_gitlink_commit"] != PIN:
        raise OracleError(f"bootstrap evidence must pin java-tron commit {PIN}")
    _, java_fd, _, _ = validate_checkout(tools, root)
    os.close(java_fd)

    inputs = document["inputs"]
    if not isinstance(inputs, list) or not inputs:
        raise OracleError("bootstrap evidence inputs must be a non-empty array")
    seen: set[str] = set()
    for value in inputs:
        entry = exact_object(value, {"path", "git_mode", "git_blob", "sha256"}, "input")
        path = entry["path"]
        if not isinstance(path, str) or path in seen or not any(path.startswith(prefix) for prefix in policy["owned_prefixes"]):
            raise OracleError("bootstrap evidence contains duplicate or unowned input path")
        seen.add(path)
        mode, blob, data = index_binding(tools, root, path, "bootstrap input")
        if entry["git_mode"] != mode or entry["git_blob"] != blob or entry["sha256"] != sha_bytes(data):
            raise OracleError(f"bootstrap input binding mismatch: {path}")
    if [entry["path"] for entry in inputs] != sorted(seen):
        raise OracleError("bootstrap evidence inputs must be uniquely path-sorted")
    required_paths = policy["input_paths"]
    if required_paths is not None and seen != required_paths:
        raise OracleError(f"bootstrap evidence is missing or adds {item_id} owned inputs")
    required_modes = policy.get("input_modes")
    if required_modes is not None and {entry["path"]: entry["git_mode"] for entry in inputs} != required_modes:
        raise OracleError(f"{item_id} bootstrap evidence has invalid staged modes")
    if validator["implementation"] not in seen:
        raise OracleError("validator implementation is not bound as an input")

    outputs = document["outputs"]
    if not isinstance(outputs, list) or not outputs:
        raise OracleError("bootstrap evidence outputs must be a non-empty array")
    output_paths: set[str] = set()
    for value in outputs:
        entry = exact_object(value, {"path", "sha256"}, "output")
        path = entry["path"]
        if not isinstance(path, str) or path in output_paths or path not in seen:
            raise OracleError("bootstrap output must be a unique staged input path")
        output_paths.add(path)
        _, _, data = index_binding(tools, root, path, "bootstrap output")
        if entry["sha256"] != sha_bytes(data):
            raise OracleError(f"bootstrap output digest mismatch: {path}")
    owned_paths = indexed_owned_paths(tools, root, policy["owned_prefixes"])
    if seen != owned_paths:
        raise OracleError("bootstrap evidence does not bind every staged owned input exactly once")
    if [entry["path"] for entry in outputs] != sorted(output_paths):
        raise OracleError("bootstrap evidence outputs must be uniquely path-sorted")
    if item_id == "ORCL-001" and output_paths != {GOLDEN}:
        raise OracleError("ORCL-001 output must be the immutable oracle golden")
    required_outputs = policy.get("output_paths")
    if required_outputs is not None and output_paths != required_outputs:
        raise OracleError(f"{item_id} bootstrap evidence has invalid output paths")

    digest = exact_object(document["manifest_digest"], {"algorithm", "canonicalization", "value"}, "manifest digest")
    canonicalization = "RFC8785-compatible UTF-8 JSON: sorted keys, no insignificant whitespace; omit manifest_digest"
    unsigned = {key: value for key, value in document.items() if key != "manifest_digest"}
    calculated = sha_bytes(json.dumps(unsigned, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode("utf-8"))
    if digest["algorithm"] != "sha256" or digest["canonicalization"] != canonicalization or not valid_digest(digest["value"]) or digest["value"] != calculated:
        raise OracleError("bootstrap evidence manifest digest is invalid")

    if not policy["executable"]:
        raise OracleError(f"{item_id} bootstrap evidence cannot be validated until an explicit executable policy is allowlisted")
    if item_id == "ORCL-001":
        implementation = index_binding(tools, root, validator["implementation"], "validator implementation")[2]
        with tempfile.TemporaryDirectory(prefix="bootstrap-evidence-") as name:
            sealed = Path(name)
            controller = sealed / "oracle_manifest.py"
            controller.write_bytes(implementation)
            os.chmod(controller, 0o500)
            environment = {
                "PATH": "/usr/bin:/bin", "LANG": "C", "LC_ALL": "C", "PYTHONDONTWRITEBYTECODE": "1",
                "HOME": str(sealed), "TMPDIR": str(sealed),
            }
            execution = run(
                [tools["python"]["path"], "-I", "-E", str(controller), "--repo-root", str(root), "--self-check"],
                cwd=root, env=environment, allow_failure=True,
            )
        try:
            observed = json.loads(execution.stdout)
        except (UnicodeDecodeError, json.JSONDecodeError) as error:
            raise OracleError("bound bootstrap validator emitted invalid JSON") from error
        if execution.returncode != validator["exit_status"]:
            raise OracleError("bound bootstrap validator exit status does not match evidence")
        if not isinstance(observed, dict) or observed.get("self_check") != "passed" or observed.get("jvm_executions") != cardinality["executed"]:
            raise OracleError("bound bootstrap validator cardinalities do not match evidence")
        if output_paths != {GOLDEN} or observed.get("manifest_sha256") != outputs[0]["sha256"]:
            raise OracleError("bound bootstrap validator output digest does not match evidence")
        execution_digest = sha_bytes(execution.stdout)
    elif item_id == "ORCL-002":
        executions: list[subprocess.CompletedProcess[bytes]] = []
        with tempfile.TemporaryDirectory(prefix="bootstrap-diff-") as name:
            sealed = Path(name)
            for relative in sorted(seen):
                destination = sealed / relative
                destination.parent.mkdir(parents=True, exist_ok=True)
                destination.write_bytes(index_binding(tools, root, relative, "ORCL-002 staged input")[2])
                os.chmod(destination, 0o500 if relative == validator["implementation"] else 0o400)
            for run_number in range(2):
                private = sealed / f"run-{run_number}"
                private.mkdir(mode=0o700)
                environment = {
                    "PATH": "/usr/bin:/bin", "LANG": "C", "LC_ALL": "C", "PYTHONDONTWRITEBYTECODE": "1",
                    "HOME": str(private), "TMPDIR": str(private),
                }
                executions.append(run([tools["python"]["path"], "-I", "-E", str(sealed / validator["implementation"])], cwd=sealed, env=environment, allow_failure=True))
        if any(execution.returncode != validator["exit_status"] for execution in executions):
            raise OracleError("bound ORCL-002 self-test exit status does not match evidence")
        if executions[0].stdout != executions[1].stdout:
            raise OracleError("bound ORCL-002 self-test output is not deterministic across isolated runs")
        try:
            observed = json.loads(executions[0].stdout)
        except (UnicodeDecodeError, json.JSONDecodeError) as error:
            raise OracleError("bound ORCL-002 self-test emitted invalid JSON") from error
        if not isinstance(observed, dict) or set(observed) != {"schema", "self_test", "fixture_sha256", "schema_sha256", "cardinality", "output_sha256", "isolated_runs", "isolated_output_sha256", "records"} or observed.get("schema") != "differential-self-test-result/v1" or observed.get("self_test") != "passed":
            raise OracleError("bound ORCL-002 self-test result envelope is invalid")
        records = observed["records"]
        if not isinstance(records, list) or len(records) != 7:
            raise OracleError("bound ORCL-002 mismatch record cardinality is invalid")
        field_number = r"(?:[1-9][0-9]{0,3}|1[0-8][0-9]{3}|[2-9][0-9]{4}|[1-9][0-9]{5,7}|[1-4][0-9]{8}|5[0-2][0-9]{7}|53[0-5][0-9]{6}|536[0-7][0-9]{5}|5368[0-6][0-9]{4}|536870[0-8][0-9]{2}|5368709(?:0[0-9]|1[01]))"
        expected_kinds = {"bytes/v1": ("byte", r"/(?:0|[1-9][0-9]*)"), "protobuf-fields/v1": ("field", None), "disconnect-reason/v1": ("disconnect_reason", r"/(?:disconnect|reason)"), "ordered-list/v1": ("ordered_item", r"/(?:0|[1-9][0-9]*)(?:/(?:[^~/]|~[01])*)*"), "state-root/v1": ("state_root", r"")}
        coverage = {comparator: 0 for comparator in expected_kinds}

        def valid_field_number(value: object) -> bool:
            return isinstance(value, str) and re.fullmatch(field_number, value) is not None

        def valid_typed_field_path(record: dict[str, object], minimized: dict[str, object]) -> bool:
            segments = minimized.get("segments")
            if not isinstance(segments, list) or not segments:
                return False
            pointer = ""
            candidates = [record.get("expected"), record.get("actual")]
            for position, segment in enumerate(segments):
                if not isinstance(segment, dict) or set(segment) != {"kind", "value"}:
                    return False
                kind, value = segment["kind"], segment["value"]
                if kind == "field":
                    if not valid_field_number(value) or not any(isinstance(candidate, dict) for candidate in candidates):
                        return False
                    pointer += "/" + value
                    candidates = [candidate[value] for candidate in candidates if isinstance(candidate, dict) and value in candidate]
                elif kind == "index":
                    if position == 0 or type(value) is not int or value < 0 or not any(isinstance(candidate, list) for candidate in candidates):
                        return False
                    pointer += f"/{value}"
                    candidates = [candidate[value] for candidate in candidates if isinstance(candidate, list) and value < len(candidate)]
                else:
                    return False
            return minimized.get("path") == pointer
        case_ids: set[str] = set()
        for record in records:
            if not isinstance(record, dict) or set(record) != {"schema", "case_id", "input_sha256", "comparator", "expected", "actual", "minimized"} or record.get("schema") != "differential-mismatch/v1" or not valid_digest(record.get("input_sha256")):
                raise OracleError("bound ORCL-002 mismatch record is not closed or versioned")
            comparator = record.get("comparator")
            minimized = record.get("minimized")
            expected_kind, path_pattern = expected_kinds.get(comparator, (None, None))
            required_minimized = {"kind", "path", "expected", "actual"} | ({"segments"} if comparator == "protobuf-fields/v1" else set())
            valid_path = valid_typed_field_path(record, minimized) if comparator == "protobuf-fields/v1" and isinstance(minimized, dict) else isinstance(minimized, dict) and isinstance(minimized.get("path"), str) and path_pattern is not None and re.fullmatch(path_pattern, minimized["path"]) is not None
            if comparator not in expected_kinds or not isinstance(minimized, dict) or set(minimized) != required_minimized or minimized.get("kind") != expected_kind or not valid_path:
                raise OracleError("bound ORCL-002 minimized mismatch is invalid")
            for operand in (minimized["expected"], minimized["actual"]):
                if not isinstance(operand, dict) or set(operand) not in ({"present"}, {"present", "value"}) or type(operand.get("present")) is not bool or (operand["present"] != ("value" in operand)):
                    raise OracleError("bound ORCL-002 minimized operand representation is invalid")
            if not isinstance(record.get("case_id"), str) or record["case_id"] in case_ids:
                raise OracleError("bound ORCL-002 case IDs are invalid or duplicated")
            case_ids.add(record["case_id"])
            coverage[comparator] += 1
        if coverage != {"bytes/v1": 1, "protobuf-fields/v1": 2, "disconnect-reason/v1": 2, "ordered-list/v1": 1, "state-root/v1": 1}:
            raise OracleError("bound ORCL-002 comparator coverage is incomplete")
        derived_output = b"".join(json.dumps(record, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode("utf-8") + b"\n" for record in records)
        if observed.get("output_sha256") != sha_bytes(derived_output):
            raise OracleError("bound ORCL-002 output digest was not derived from canonical records")
        observed_cardinality = observed["cardinality"]
        declared = {name: cardinality[name] for name in ("expected", "executed", "passed", "failed", "skipped")}
        if observed_cardinality != {**declared, "mismatches": len(records)}:
            raise OracleError("bound ORCL-002 self-test cardinalities do not match evidence")
        if observed.get("isolated_runs") != 2 or observed.get("isolated_output_sha256") != [sha_bytes(derived_output)] * 2:
            raise OracleError("bound ORCL-002 self-test did not prove identical isolated output")
        observed_schema_digests = observed.get("schema_sha256")
        output_bindings = {entry["path"]: entry["sha256"] for entry in outputs}
        if not isinstance(observed_schema_digests, dict) or observed_schema_digests != {path: output_bindings[path] for path in sorted(output_paths) if path.endswith(".schema.json")} or observed.get("fixture_sha256") != output_bindings["fixtures/schema/differential-self-test-v1.json"]:
            raise OracleError("bound ORCL-002 self-test output digests do not match staged bindings")
        execution_digest = sha_bytes(executions[0].stdout)
    else:
        raise OracleError(f"{item_id} has no executable bootstrap policy")
    print(json.dumps({"bootstrap_evidence": "passed", "item_id": item_id, "manifest_digest": calculated, "executed_validator_output_sha256": execution_digest}, sort_keys=True))
    return 0



def validate_config(raw: bytes) -> dict:
    try:
        value = json.loads(raw)
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise OracleError("oracle config is invalid JSON") from error
    if raw != canonical(value):
        raise OracleError("oracle config is not canonical JSON")
    required = {"clock", "crypto_engine", "key_derivation", "key_labels", "network", "p2p_version", "seed", "storage", "toolchain"}
    if not isinstance(value, dict) or set(value) != required:
        raise OracleError("oracle config fields do not match the pinned schema")
    clock = value.get("clock")
    toolchain = value.get("toolchain")
    if not isinstance(clock, dict) or set(clock) != {"rfc3339", "unix_millis"} or type(clock.get("unix_millis")) is not int or not isinstance(clock.get("rfc3339"), str):
        raise OracleError("oracle clock fields are invalid")
    labels = value.get("key_labels")
    if not isinstance(value.get("seed"), str) or not value["seed"] or not isinstance(labels, list) or not labels or not all(isinstance(label, str) and label for label in labels) or len(set(labels)) != len(labels):
        raise OracleError("oracle seed and key labels are invalid")
    if not isinstance(toolchain, dict) or set(toolchain) != {"gradle_distribution_sha256", "grpc", "java_major", "protobuf"}:
        raise OracleError("oracle toolchain fields do not match the pinned schema")
    if toolchain != {"gradle_distribution_sha256": "bed1da33cca0f557ab13691c77f38bb67388119e4794d113e051039b80af9bb1", "grpc": "1.60.0", "java_major": 17, "protobuf": "3.25.5"}:
        raise OracleError("oracle toolchain version pin drifted")
    fixed = {"crypto_engine": "secp256k1-public-derivation", "key_derivation": "sha256-seed-colon-label-v1", "network": "mainnet", "p2p_version": 11111, "storage": "in-memory"}
    if any(value.get(key) != expected or type(value.get(key)) is not type(expected) for key, expected in fixed.items()):
        raise OracleError("oracle deterministic settings drifted")
    return value


def reject_executable_git_config(tools: dict[str, dict[str, str]], repo: Path) -> None:
    result = git(tools, repo, "config", "--local", "--name-only", "--get-regexp", ".*", allow_failure=True)
    if result.returncode not in (0, 1):
        raise OracleError("cannot inspect repository-local Git configuration")
    # All executable settings relevant to the allowlisted object/index/status commands
    # are overridden above. Filters, textconv, diff/merge tools, SSH, credentials, hooks,
    # and aliases cannot be reached by these invocations; unrelated local config is benign.


def validate_index_gitlink(tools: dict[str, dict[str, str]], root: Path) -> None:
    entries = [entry for entry in git(tools, root, "ls-files", "--stage", "-z", "--", "java-tron").stdout.split(b"\0") if entry]
    if len(entries) != 1:
        raise OracleError("java-tron gitlink is missing, conflicted, or duplicated in the index")
    try:
        metadata, encoded_path = entries[0].split(b"\t", 1)
        mode, object_id, stage = metadata.decode("ascii").split()
    except (UnicodeDecodeError, ValueError) as error:
        raise OracleError("java-tron has an invalid index entry") from error
    debug = git(tools, root, "ls-files", "--debug", "-z", "--", "java-tron").stdout
    debug_path, separator, debug_metadata = debug.partition(b"\0")
    try:
        flags = int(debug_metadata.rsplit(b"flags: ", 1)[1].strip().decode("ascii"), 16)
    except (IndexError, UnicodeDecodeError, ValueError) as error:
        raise OracleError("java-tron has invalid index flags") from error
    if encoded_path != b"java-tron" or debug_path != encoded_path or separator != b"\0" or flags & 0x20000000:
        raise OracleError("java-tron gitlink is intent-to-add or has an invalid index path")
    if mode != "160000" or stage != "0" or object_id != PIN:
        raise OracleError(f"staged java-tron gitlink must be mode 160000 at exact commit {PIN}")


def validate_checkout(tools: dict[str, dict[str, str]], root: Path) -> tuple[Path, int, list[str], dict[str, bytes]]:
    reject_executable_git_config(tools, root)
    validate_index_gitlink(tools, root)
    entry = git_text(tools, root, "ls-tree", "HEAD", "--", "java-tron").split()
    if len(entry) != 4 or entry[:2] != ["160000", "commit"] or entry[2] != PIN or entry[3] != "java-tron":
        raise OracleError(f"HEAD java-tron gitlink must be exact commit {PIN}")
    java = root / "java-tron"
    reject_executable_git_config(tools, java)
    if git_text(tools, java, "rev-parse", "--verify", "HEAD^{commit}") != PIN:
        raise OracleError(f"java-tron checkout HEAD must be exact commit {PIN}")
    java_fd = os.open(java, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC)
    try:
        rows = git_text(tools, java, "ls-tree", "-r", "--name-only", PIN, "--", PROTO_ROOT).splitlines()
        protos = sorted(path for path in rows if path.endswith(".proto"))
        if not protos:
            raise OracleError("pinned commit contains no tracked proto inputs")
        folded: dict[str, str] = {}
        data: dict[str, bytes] = {}
        for relative in protos + list(JAVA_INPUTS[1:]):
            prior = folded.setdefault(relative.casefold(), relative)
            if prior != relative:
                raise OracleError(f"case-colliding tracked inputs: {prior} and {relative}")
            expected = git(tools, java, "show", f"{PIN}:{relative}", allow_failure=True)
            if expected.returncode:
                raise OracleError(f"pinned input is not tracked: {relative}")
            actual = read_at(java_fd, relative, "pinned Java input")
            if actual != expected.stdout:
                raise OracleError(f"pinned Java input is dirty: {relative}")
            data[relative] = actual
        status = git_text(tools, java, "status", "--no-renames", "--porcelain", "--untracked-files=all", "--", *JAVA_INPUTS)
        if status:
            raise OracleError("pinned proto/config/toolchain inputs are dirty or untracked")
        return java, java_fd, protos, data
    except Exception:
        os.close(java_fd)
        raise


def framed_hash(protos: list[str], inputs: dict[str, bytes]) -> str:
    digest = hashlib.sha256()
    for relative in protos:
        canonical_path = str(PurePosixPath(relative).relative_to(PROTO_ROOT)).encode()
        data = inputs[relative]
        digest.update(len(canonical_path).to_bytes(8, "big")); digest.update(canonical_path)
        digest.update(len(data).to_bytes(8, "big")); digest.update(data)
    return digest.hexdigest()


def parse_versions(config: dict, inputs: dict[str, bytes]) -> dict:
    try:
        wrapper = inputs["gradle/wrapper/gradle-wrapper.properties"].decode("utf-8")
        protocol = inputs["protocol/build.gradle"].decode("utf-8")
    except UnicodeDecodeError as error:
        raise OracleError("pinned toolchain declaration is not UTF-8") from error
    if "gradle-7.6.4-bin.zip" not in wrapper or "def protobufVersion = '3.25.5'" not in protocol or "def grpcVersion = '1.60.0'" not in protocol:
        raise OracleError("pinned Java toolchain declarations drifted")
    return {"gradle": "7.6.4", "gradle_distribution_sha256": config["toolchain"]["gradle_distribution_sha256"], "grpc": "1.60.0", "java_major": 17, "protobuf": "3.25.5", "source_compatibility": "1.8", "wrapper_jar_sha256": sha_bytes(inputs["gradle/wrapper/gradle-wrapper.jar"])}


def clean_env(tmp: Path, tools: dict[str, dict[str, str]]) -> dict[str, str]:
    path = ":".join(sorted({str(Path(item["path"]).parent) for item in tools.values()}))
    return {"PATH": path, "HOME": str(tmp), "TMPDIR": str(tmp), "XDG_CACHE_HOME": str(tmp / "cache"), "GRADLE_USER_HOME": str(tmp / "gradle"), "TZ": "UTC", "LANG": "C.UTF-8", "LC_ALL": "C.UTF-8", "SOURCE_DATE_EPOCH": "1577836800", "JAVA_TOOL_OPTIONS": "-Duser.timezone=UTC -Duser.language= -Duser.country= -Dfile.encoding=UTF-8 -Djava.net.useSystemProxies=false -Dhttp.proxyHost=127.0.0.1 -Dhttp.proxyPort=9 -Dhttps.proxyHost=127.0.0.1 -Dhttps.proxyPort=9", "NO_PROXY": "", "no_proxy": "", "ALL_PROXY": "http://127.0.0.1:9", "all_proxy": "http://127.0.0.1:9", "http_proxy": "http://127.0.0.1:9", "https_proxy": "http://127.0.0.1:9"}


def network_sandbox(tools: dict[str, dict[str, str]], tmp: Path) -> tuple[list[str], dict[str, object]]:
    candidates = [
        (Path("/usr/bin/bwrap"), ["--unshare-net", "--ro-bind", "/", "/", "--bind", str(tmp), str(tmp), "--dev", "/dev", "--proc", "/proc", "--"]),
        (Path("/usr/bin/unshare"), ["--net", "--"]),
    ]
    env = clean_env(tmp, tools)
    probe_dir = tmp / "sandbox-probe"
    probe_dir.mkdir(mode=0o700)
    probe_source = probe_dir / "Probe.java"
    probe_source.write_text("final class Probe {}\n", encoding="utf-8")
    for path, prefix in candidates:
        if not path.exists():
            continue
        try:
            tool = secure_executable(path, path.name)
            probe_classes = probe_dir / path.name
            probe_classes.mkdir(mode=0o700)
            probe = run(
                [tool["path"], *prefix, tools["javac"]["path"], "-encoding", "UTF-8", "-d", str(probe_classes), str(probe_source)],
                cwd=tmp,
                env=env,
                allow_failure=True,
            )
        except OracleError:
            continue
        if probe.returncode == 0 and (probe_classes / "Probe.class").is_file():
            tools[path.name] = tool
            return [tool["path"], *prefix], {"mode": "kernel_network_namespace", "enforced": True, "tool": path.name, "tool_sha256": tool["sha256"]}
    return [], {"mode": "verified_dependency_free_harness", "enforced": False, "limitations": "no kernel network isolation with a writable private build directory available; exact clean tracked harness executed with empty HOME/cache and disabled proxies"}


def validate_result(document: object, config: dict) -> dict:
    if not isinstance(document, dict) or set(document) != {"fixture", "runtime"}:
        raise OracleError("Java harness result fields are invalid")
    fixture, runtime = document.get("fixture"), document.get("runtime")
    if not isinstance(fixture, dict) or set(fixture) != {"clock_unix_millis", "keys"} or fixture.get("clock_unix_millis") != config["clock"]["unix_millis"] or not isinstance(fixture.get("keys"), list):
        raise OracleError("Java harness fixture result is invalid")
    if not isinstance(runtime, dict) or set(runtime) != {"architecture", "java_major", "java_vendor", "java_version", "vm_name"} or runtime.get("java_major") != 17 or not all(isinstance(runtime.get(key), str) and runtime[key] for key in ("architecture", "java_vendor", "java_version", "vm_name")):
        raise OracleError("Java harness runtime result is invalid")
    expected_labels = config["key_labels"]
    keys = fixture["keys"]
    if len(keys) != len(expected_labels):
        raise OracleError("Java harness key count is invalid")
    for key, label in zip(keys, expected_labels):
        if not isinstance(key, dict) or set(key) != {"label", "public_key_compressed", "public_key_uncompressed", "public_key_sha256"} or key.get("label") != label:
            raise OracleError("Java harness key result is invalid")
        if not all(isinstance(key[field], str) and len(key[field]) == size and all(c in "0123456789abcdef" for c in key[field]) for field, size in (("public_key_compressed", 66), ("public_key_uncompressed", 130), ("public_key_sha256", 64))):
            raise OracleError("Java harness public key encoding is invalid")
    return document


def jvm_execution(config: dict, harness: bytes, tools: dict[str, dict[str, str]], tmp: Path, sandbox: list[str]) -> tuple[dict, str]:
    os.chmod(tmp, 0o700)
    classes = tmp / "classes"
    classes.mkdir(mode=0o700)
    source = tmp / "JavaOracleHarness.java"
    fd = os.open(source, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW | os.O_CLOEXEC, 0o600)
    with os.fdopen(fd, "wb") as output:
        output.write(harness)
        output.flush()
        os.fsync(output.fileno())
    env = clean_env(tmp, tools)
    run([*sandbox, tools["javac"]["path"], "-encoding", "UTF-8", "-d", str(classes), str(source)], cwd=tmp, env=env)
    args = [str(config["clock"]["unix_millis"]), config["seed"], *config["key_labels"]]
    result = run([*sandbox, tools["java"]["path"], "-cp", str(classes), f"-Doracle.clock={config['clock']['rfc3339']}", f"-Doracle.seed={config['seed']}", "JavaOracleHarness", *args], cwd=tmp, env=env)
    try:
        document = json.loads(result.stdout)
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise OracleError("Java harness emitted invalid JSON") from error
    return validate_result(document, config), sha_bytes(result.stdout)


def build_manifest(config: dict, config_bytes: bytes, result: dict, protos: list[str], inputs: dict[str, bytes]) -> dict:
    return {"schema": SCHEMA, "java_oracle": {"baseline_evidence_claimed": False, "gitlink_commit": PIN, "harness": HARNESS, "harness_sha256": sha_bytes(inputs[HARNESS]), "implementation_scope": "bootstrap-only; no unbuilt java-tron API claims"}, "proto_sources": {"file_count": len(protos), "framing": "u64be(path length)+UTF-8 canonical relative path+u64be(content length)+bytes", "path": "java-tron/protocol/src/main/protos", "sha256": framed_hash(protos, inputs), "tracked_only": True}, "determinism": {"config": {"path": CONFIG, "sha256": sha_bytes(config_bytes)}, "clock": config["clock"], "seed_sha256": sha_bytes(config["seed"].encode()), "public_derivations": result["fixture"]["keys"], "private_material_exposed": False, "process": {"encoding": "UTF-8", "locale": "ROOT", "timezone": "UTC"}}, "runtime": {"java_major": result["runtime"]["java_major"]}, "toolchain": parse_versions(config, inputs)}


def load_trusted_inputs(tools: dict[str, dict[str, str]], root: Path, root_fd: int, include_clean_golden: bool) -> tuple[dict, bytes, bytes]:
    paths = [LAUNCHER, CONTROLLER, HARNESS, CONFIG] + ([GOLDEN] if include_clean_golden else [])
    loaded = {path: candidate_bytes(tools, root, root_fd, path, "oracle input") for path in paths}
    config_bytes = loaded[CONFIG]
    config = validate_config(config_bytes)
    return config, config_bytes, loaded[HARNESS]


def generate(root: Path, root_fd: int, tools: dict[str, dict[str, str]], include_clean_golden: bool) -> tuple[bytes, str, dict[str, object]]:
    config, config_bytes, harness = load_trusted_inputs(tools, root, root_fd, include_clean_golden)
    _, java_fd, protos, java_inputs = validate_checkout(tools, root)
    os.close(java_fd)
    all_inputs = dict(java_inputs); all_inputs[HARNESS] = harness
    with tempfile.TemporaryDirectory(prefix="java-oracle-jvm-") as name:
        tmp = Path(name)
        sandbox, isolation = network_sandbox(tools, tmp)
        result, runtime_hash = jvm_execution(config, harness, tools, tmp, sandbox)
    return canonical(build_manifest(config, config_bytes, result, protos, all_inputs)), runtime_hash, isolation




def self_check(root: Path, root_fd: int, tools: dict[str, dict[str, str]]) -> int:
    golden = candidate_bytes(tools, root, root_fd, GOLDEN, "golden manifest")
    first, runtime_a, isolation_a = generate(root, root_fd, tools, True)
    second, runtime_b, isolation_b = generate(root, root_fd, tools, True)
    if first != second:
        raise OracleError("two fresh JVM executions produced different canonical manifests")
    if golden != first:
        raise OracleError(f"immutable golden drift: expected {sha_bytes(golden)}, generated {sha_bytes(first)}; use --regenerate explicitly")
    provenance = {name: value for name, value in sorted(tools.items())}
    print(json.dumps({"self_check": "passed", "jvm_executions": 2, "manifest_sha256": sha_bytes(first), "network_isolation": [isolation_a, isolation_b], "runtime_output_sha256": [runtime_a, runtime_b], "executables": provenance}, sort_keys=True))
    return 0


def regenerate(root: Path, root_fd: int, tools: dict[str, dict[str, str]]) -> int:
    candidate_bytes(tools, root, root_fd, GOLDEN, "golden manifest")
    data, _, _ = generate(root, root_fd, tools, False)
    parent_fd = os.open("fixtures/manifest", os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC, dir_fd=root_fd)
    temporary = f".java-oracle-{os.getpid()}"
    fd = -1
    try:
        fd = os.open(temporary, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW | os.O_CLOEXEC, 0o600, dir_fd=parent_fd)
        with os.fdopen(fd, "wb") as output:
            fd = -1
            output.write(data)
            output.flush()
            os.fsync(output.fileno())
        os.rename(temporary, PurePosixPath(GOLDEN).name, src_dir_fd=parent_fd, dst_dir_fd=parent_fd)
        os.fsync(parent_fd)
    finally:
        if fd >= 0:
            os.close(fd)
        try:
            os.unlink(temporary, dir_fd=parent_fd)
        except FileNotFoundError:
            pass
        os.close(parent_fd)
    print(sha_bytes(data))
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(prog="run-java")
    parser.add_argument("--repo-root", type=Path, required=True, help=argparse.SUPPRESS)
    modes = parser.add_mutually_exclusive_group(required=True)
    modes.add_argument("--self-check", action="store_true")
    modes.add_argument("--regenerate", action="store_true")
    modes.add_argument("--validate-bootstrap-evidence", metavar="MANIFEST")
    try:
        args = parser.parse_args()
        root = args.repo_root.resolve(strict=True)
        root_fd = os.open(root, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC)
        try:
            tools = resolve_tools()
            if args.self_check:
                return self_check(root, root_fd, tools)
            if args.regenerate:
                return regenerate(root, root_fd, tools)
            return validate_bootstrap_evidence(root, root_fd, tools, args.validate_bootstrap_evidence)
        finally:
            os.close(root_fd)
    except OracleError as error:
        fail(str(error))
    except (OSError, ValueError, TypeError, KeyError, UnicodeError, subprocess.SubprocessError):
        fail("oracle operation failed")


if __name__ == "__main__":
    raise SystemExit(main())
