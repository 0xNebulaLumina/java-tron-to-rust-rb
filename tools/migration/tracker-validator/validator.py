#!/usr/bin/env python3
"""Fail-closed ORCL-004 tracker, evidence, and package-closure validator."""
from __future__ import annotations

import argparse
import fnmatch
import hashlib
import json
import re
import os
import subprocess
import shutil
import tempfile
import sys
from pathlib import Path, PurePosixPath

PIN = "72e31d9156408ed452a82ce602d816b8df6afc60"
BOOT = "migration-bootstrap-evidence/v1"
STANDARD = "migration-evidence/v1"
ZERO = hashlib.sha256(b"").hexdigest()
STATUSES = {"DONE", "READY", "TODO", "BLOCKED", "DEFERRED", "IN-PROGRESS"}
BOOT_ITEMS = {"ORCL-001", "ORCL-002", "ORCL-004"}
CANON = "UTF-8 JSON, sorted keys, separators comma/colon, manifest_digest omitted"
POLICY_COMMAND = ["./tools/migration/tracker-validator/bootstrap_policy.py"]
HEX40 = re.compile(r"[0-9a-f]{40}\Z")
HEX64 = re.compile(r"[0-9a-f]{64}\Z")
SCANNER_OVERRIDE: Path | None = None
TRACKER_COLUMNS = (
    ("ID", "id"),
    ("Status", "status"),
    ("Deps", "deps"),
    ("Group", "group"),
    ("Owner", "owner"),
    ("Owned paths", "paths"),
    ("Acceptance command/evidence", "acceptance"),
    ("Blocker", "blocker"),
    ("Defer", "defer"),
)
GIT_ENVIRONMENT_KEYS = (
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
)


def clean_git_environment() -> dict[str, str]:
    environment = os.environ.copy()
    for name in GIT_ENVIRONMENT_KEYS:
        environment.pop(name, None)
    return environment




def python_cache(path: str) -> bool:
    pure = PurePosixPath(path)
    return "__pycache__" in pure.parts or pure.suffix in {".pyc", ".pyo"}


class Error(Exception):
    pass


def canonical(value: object) -> bytes:
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode()


def digest(value: object) -> str:
    return hashlib.sha256(canonical(value)).hexdigest()


def unique_object(pairs, source):
    result = {}
    for key, value in pairs:
        if key in result:
            raise Error(f"duplicate JSON key {key!r} in {source}")
        result[key] = value
    return result


def load(path: Path):
    try:
        return json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=lambda pairs: unique_object(pairs, path))
    except (OSError, UnicodeError, json.JSONDecodeError) as error:
        raise Error(f"cannot read JSON {path}: {error}") from error


def split_markdown_row(line: str) -> list[str]:
    """Split a Markdown table row without treating escaped/code-span pipes as delimiters."""
    content = line.strip()
    if not content.startswith("|") or not content.endswith("|"):
        raise ValueError("row lacks outer delimiters")
    content = content[1:-1]
    cells, cell = [], []
    code_ticks = 0
    index = 0
    while index < len(content):
        char = content[index]
        if char == "`":
            end = index + 1
            while end < len(content) and content[end] == "`":
                end += 1
            ticks = end - index
            if code_ticks == 0:
                code_ticks = ticks
            elif code_ticks == ticks:
                code_ticks = 0
            cell.append(content[index:end])
            index = end
            continue
        if char == "\\":
            end = index + 1
            while end < len(content) and content[end] == "\\":
                end += 1
            slashes = end - index
            if end < len(content) and content[end] == "|" and slashes % 2:
                cell.extend("\\" * (slashes - 1))
                cell.append("|")
                index = end + 1
                continue
            cell.extend("\\" * slashes)
            index = end
            continue
        if char == "|" and code_ticks == 0:
            cells.append("".join(cell).strip())
            cell = []
        else:
            cell.append(char)
        index += 1
    cells.append("".join(cell).strip())
    return cells


def rows(
    root: Path,
    revision: str | None = None,
    *,
    input_source_blob: str | None = None,
    validator_source_blob: str | None = None,
    source_git_dir: Path | None = None,
    source_label: str | None = None,
):
    source_label = source_label or (revision if revision else "working tree")
    try:
        if input_source_blob:
            command = ["git", f"--git-dir={source_git_dir}", f"--work-tree={root}", "cat-file", "blob", input_source_blob]
            result = subprocess.run(command, env=clean_git_environment(), stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=False)
            if result.returncode:
                raise Error(f"cannot read tracker source {source_label} blob {input_source_blob}")
            text = result.stdout.decode("utf-8")
        else:
            text = git(root, ["show", f"{revision}:planning/MIGRATION_CHECKLIST.md"], text=True) if revision else (root / "planning/MIGRATION_CHECKLIST.md").read_text(encoding="utf-8")
        lines = text.splitlines()
    except (OSError, UnicodeError) as error:
        raise Error(f"cannot read tracker: {error}") from error
    required_names = [name for name, _ in TRACKER_COLUMNS]
    field_by_name = dict(TRACKER_COLUMNS)
    starts = []
    for index, line in enumerate(lines):
        if not line.strip().startswith("|"):
            continue
        try:
            names = split_markdown_row(line)
        except ValueError:
            continue
        if names and names[0] == "ID":
            if names != required_names:
                raise Error(f"tracker line {index + 1}: item table header must define {required_names!r}, got {names!r}")
            starts.append((index, names))
    if not starts:
        raise Error("tracker contains no canonical item tables")
    out = {}
    for start, names in starts:
        fields = [field_by_name[name] for name in names]
        if start + 1 >= len(lines):
            raise Error(f"tracker line {start + 2}: item table separator is missing")
        try:
            separators = split_markdown_row(lines[start + 1])
        except ValueError:
            separators = []
        if len(separators) != len(names) or any(not re.fullmatch(r":?-+:?", cell) for cell in separators):
            raise Error(f"tracker line {start + 2}: item table separator is malformed")
        for number in range(start + 2, len(lines)):
            line = lines[number]
            if not line.startswith("|"):
                break
            cells = split_markdown_row(line)
            if revision is not None and len(names) == 9 and len(cells) == 10 and cells[-2:] == ["none", "none"]:
                cells.pop()
                print(
                    f"validate-tracker: normalized legacy duplicate-none cell at tracker line {number + 1}; "
                    f"source={source_label} blob={input_source_blob or 'unavailable'}",
                    file=sys.stderr,
                )
            if len(cells) != len(names):
                sources = f"source={source_label} input_source_blob={input_source_blob or 'unavailable'} validator_source_blob={validator_source_blob or 'unavailable'}"
                raise Error(f"tracker line {number + 1}: malformed row has {len(cells)} cells, header defines {len(names)}; {sources}; raw={json.dumps(line, ensure_ascii=True)}; cells={json.dumps(cells, ensure_ascii=True)}")
            values = dict(zip(fields, cells))
            item, status = values["id"], values["status"]
            if not re.fullmatch(r"[A-Z][A-Z0-9-]+", item):
                raise Error(f"tracker line {number + 1}: malformed row ID {item!r}")
            match = re.fullmatch(r"\[([ x])\] (DONE|READY|TODO|BLOCKED|DEFERRED|IN-PROGRESS)", status)
            if not match:
                raise Error(f"{item}: invalid status syntax")
            if item in out:
                raise Error(f"duplicate tracker ID {item}")
            values["checked"] = match.group(1) == "x"
            values["status"] = match.group(2)
            values["deps"] = [] if values["deps"] in {"—", "none"} else [value.strip() for value in values["deps"].split(",")]
            values["paths"] = re.findall(r"`([^`]+)`", values["paths"])
            out[item] = values
    if not out:
        raise Error("no checklist rows parsed")
    return out

def required_decisions(row):
    """Derive explicit decision gates from canonical tracker fields."""
    references = set(row["deps"])
    references.update(re.findall(r"DEC-[A-Z0-9-]+", row["blocker"]))
    references.update(re.findall(r"DEC-[A-Z0-9-]+", row["acceptance"]))
    return sorted(reference for reference in references if reference.startswith("DEC-"))


def check_status(records):
    for row in records.values():
        status, owner = row["status"], row["owner"]
        if (status == "DONE") != row["checked"]:
            raise Error(f"{row['id']}: checkbox/status mismatch")
        decision = row["id"].startswith("DEC-")
        if decision and owner == "unassigned":
            raise Error(f"{row['id']}: decision row requires accountable owner")
        if not decision and status in {"TODO", "READY", "DONE"} and owner != "unassigned":
            raise Error(f"{row['id']}: {status} owner must be unassigned")
        if status in {"BLOCKED", "DEFERRED", "IN-PROGRESS"} and owner == "unassigned":
            raise Error(f"{row['id']}: {status} requires owner")
        if status == "BLOCKED" and row["blocker"] == "none":
            raise Error(f"{row['id']}: BLOCKED requires blocker")
        if status == "DEFERRED" and row["defer"] == "none":
            raise Error(f"{row['id']}: DEFERRED requires defer record")
        if status not in {"BLOCKED", "TODO", "READY"} and row["blocker"] != "none":
            raise Error(f"{row['id']}: incoherent blocker")


def dependency_closure(records, item):
    seen, stack = set(), list(records[item]["deps"])
    while stack:
        dep = stack.pop()
        if dep in seen:
            continue
        if dep not in records:
            raise Error(f"{item}: unknown dependency {dep}")
        seen.add(dep)
        stack.extend(records[dep]["deps"])
    return seen


def check_deps(records):
    for row in records.values():
        for dep in row["deps"]:
            if dep not in records:
                raise Error(f"{row['id']}: unknown dependency {dep}")
        if row["status"] in {"READY", "IN-PROGRESS", "DONE"}:
            bad = sorted(dep for dep in dependency_closure(records, row["id"]) if records[dep]["status"] != "DONE")
            if bad:
                raise Error(f"{row['id']}: {row['status']} with incomplete transitive dependencies {bad}")
        if row["status"] == "TODO" and row["deps"]:
            complete = all(records[dep]["status"] == "DONE" for dep in dependency_closure(records, row["id"]))
            if complete:
                raise Error(f"{row['id']}: TODO has complete transitive dependencies; mark it READY")
    color = {}
    def visit(item, trail):
        if color.get(item) == 1:
            raise Error("dependency cycle: " + " -> ".join(trail + [item]))
        if color.get(item) == 2:
            return
        color[item] = 1
        for dep in records[item]["deps"]:
            visit(dep, trail + [item])
        color[item] = 2
    for item in records:
        visit(item, [])


def norm_pattern(pattern):
    pattern = pattern.rstrip(";")
    if pattern.startswith("./"):
        pattern = pattern[2:]
    if not pattern or pattern.startswith("/") or ".." in PurePosixPath(pattern).parts:
        raise Error(f"unsafe owned path {pattern}")
    return pattern


def overlaps(left, right):
    left, right = norm_pattern(left), norm_pattern(right)
    left_root = left[:-3] if left.endswith("/**") else left
    right_root = right[:-3] if right.endswith("/**") else right
    return left == right or (left.endswith("/**") and (right_root == left_root or right_root.startswith(left_root + "/"))) or (right.endswith("/**") and (left_root == right_root or left_root.startswith(right_root + "/")))


def check_paths(root, records, *, validator_source_blob: str | None = None):
    entries = []
    for row in records.values():
        for path in row["paths"] + [f"planning/evidence/{row['id']}/**"]:
            entries.append((row["id"], norm_pattern(path)))
    for index, (owner, path) in enumerate(entries):
        for other_owner, other in entries[index + 1:]:
            if owner != other_owner and overlaps(path, other):
                raise Error(f"ownership overlap: {owner}:{path} and {other_owner}:{other}")
    active = {row["id"] for row in records.values() if row["status"] == "IN-PROGRESS"}
    head_exists = subprocess.run(["git", "rev-parse", "--verify", "HEAD"], cwd=root, env=clean_git_environment(), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=False).returncode == 0
    if head_exists:
        head_blob = git(root, ["rev-parse", "HEAD:planning/MIGRATION_CHECKLIST.md"], text=True).strip()
        head_git_dir = Path(git(root, ["rev-parse", "--absolute-git-dir"], text=True).strip())
        head_records = rows(root, "HEAD", input_source_blob=head_blob, validator_source_blob=validator_source_blob, source_git_dir=head_git_dir, source_label="prior revision HEAD")
    else:
        head_records = records
    if set(head_records) != set(records):
        raise Error("tracker rows may not be added or removed during an ownership transition")

    completing = set()
    assigning = set()
    reopening = set()
    readiness_rollbacks = set()
    active_rollbacks = set()
    readiness_advances = set()
    for item, before in head_records.items():
        after = records[item]
        changed_fields = {key for key in before if before[key] != after[key]}
        transition = (before["status"], after["status"])
        if transition == ("IN-PROGRESS", "DONE"):
            if changed_fields != {"checked", "status", "owner"} or after["owner"] != "unassigned":
                raise Error(f"{item}: DONE transition must atomically change only checkbox, status, and owner")
            completing.add(item)
        elif transition == ("READY", "IN-PROGRESS"):
            allowed = {"status", "owner", "paths", "acceptance"}
            if not changed_fields <= allowed or not {"status", "owner"} <= changed_fields or before["owner"] != "unassigned" or after["owner"] == "unassigned":
                raise Error(f"{item}: assignment must atomically change one READY row to IN-PROGRESS with a named owner")
            assigning.add(item)
        elif transition == ("DONE", "IN-PROGRESS"):
            allowed = {"checked", "status", "owner", "acceptance"}
            marker = re.search(r"\[review-fix:([a-z0-9]+(?:-[a-z0-9]+)*)\]", after["acceptance"])
            control_owner = "planning/MIGRATION_CHECKLIST.md" in before["paths"]
            evidence_prefix = f"planning/evidence/{item}/"
            staged = git(root, ["diff", "--cached", "--name-only", "--diff-filter=ACMRD"], text=True).splitlines()
            evidence_unchanged = not any(path == evidence_prefix[:-1] or path.startswith(evidence_prefix) for path in staged)
            if changed_fields != allowed or after["owner"] == "unassigned" or not control_owner or not marker or not evidence_unchanged:
                raise Error(f"{item}: DONE reopen requires a checklist-owning control row, named maintainer, unchanged prior evidence, and [review-fix:reason]")
            reopening.add(item)
        elif transition == ("TODO", "READY"):
            if changed_fields != {"status"} or before["owner"] != "unassigned" or after["owner"] != before["owner"]:
                raise Error(f"{item}: completion-dependent READY advance must change only status with owner remaining unassigned")
            readiness_advances.add(item)
        elif transition == ("READY", "TODO"):
            if changed_fields != {"status"} or before["owner"] != "unassigned" or after["owner"] != before["owner"]:
                raise Error(f"{item}: reopen-dependent READY rollback must change only status with owner remaining unassigned")
            readiness_rollbacks.add(item)
        elif transition == ("IN-PROGRESS", "TODO"):
            if changed_fields != {"status", "owner"} or before["owner"] == "unassigned" or after["owner"] != "unassigned":
                raise Error(f"{item}: reopen-dependent active rollback must change only status and owner to TODO/unassigned")
            active_rollbacks.add(item)
        elif before["status"] != after["status"]:
            raise Error(f"{item}: unauthorized status transition {before['status']} -> {after['status']}")

    if len(completing) > 1:
        raise Error(f"multiple atomic DONE transitions staged: {sorted(completing)}")
    if len(assigning) > 1:
        raise Error(f"multiple atomic assignments staged: {sorted(assigning)}")
    if len(reopening) > 1:
        raise Error(f"multiple control rows reopened: {sorted(reopening)}")
    rollback_items = readiness_rollbacks | active_rollbacks
    if rollback_items and len(reopening) != 1:
        raise Error(f"dependent rollback requires exactly one authorized control-row reopen: {sorted(rollback_items)}")
    if readiness_advances and len(completing) != 1:
        raise Error(f"READY advance requires exactly one authorized completion: {sorted(readiness_advances)}")
    if completing:
        completed = next(iter(completing))
        dependents = {completed}
        changed = True
        while changed:
            expanded = dependents | {
                item for item, row in head_records.items()
                if any(dep in dependents for dep in row["deps"])
            }
            changed = expanded != dependents
            dependents = expanded
        unrelated = sorted(readiness_advances - (dependents - {completed}))
        if unrelated:
            raise Error(f"READY advance is limited to transitive dependents of completed {completed}: {unrelated}")
        incomplete = sorted(
            item for item in readiness_advances
            if any(records[dep]["status"] != "DONE" for dep in dependency_closure(records, item))
        )
        if incomplete:
            raise Error(f"READY advance requires complete transitive dependencies: {incomplete}")
        blocked = sorted(item for item in readiness_advances if records[item]["blocker"] != "none")
        if blocked:
            raise Error(f"READY advance requires unblocked dependents: {blocked}")
    if reopening:
        reopened = next(iter(reopening))
        dependents = {reopened}
        changed = True
        while changed:
            expanded = dependents | {
                item for item, row in head_records.items()
                if any(dep in dependents for dep in row["deps"])
            }
            changed = expanded != dependents
            dependents = expanded
        invalid_dependents = sorted(
            item for item in dependents - {reopened}
            if head_records[item]["status"] == "DONE"
        )
        if invalid_dependents:
            raise Error(f"cannot reopen {reopened} with DONE transitive dependents: {invalid_dependents}")
        unrelated = sorted(rollback_items - (dependents - {reopened}))
        if unrelated:
            raise Error(f"dependent rollback is limited to transitive dependents of reopened {reopened}: {unrelated}")
        missing_active_rollbacks = sorted(
            item for item in dependents - {reopened}
            if head_records[item]["status"] == "IN-PROGRESS" and item not in active_rollbacks
        )
        if missing_active_rollbacks:
            raise Error(f"cannot reopen {reopened} without rolling active transitive dependents back to TODO/unassigned: {missing_active_rollbacks}")
    if sum(bool(group) for group in (completing, assigning, reopening)) > 1:
        raise Error("assignment, completion, and review-fix transitions may not be mixed")

    changed = git(root, ["diff", "--cached", "--name-only", "--diff-filter=ACMRD"], text=True).splitlines()
    if assigning:
        assigned = next(iter(assigning))
        mixed = [path for path in changed if path != "planning/MIGRATION_CHECKLIST.md" and assigned in match_owner(path, records)]
        if mixed:
            raise Error(f"{assigned}: assignment commit may not stage implementation paths: {mixed}")
    authorized = active | completing | assigning | reopening
    for path in changed:
        if python_cache(path):
            raise Error(f"staged generated Python bytecode is forbidden: {path}")
        owners = match_owner(path, records)
        active_owners = sorted(set(owners) & authorized)
        if path == "planning/MIGRATION_CHECKLIST.md" and len(completing | assigning | reopening) == 1:
            active_owners = sorted(completing | assigning | reopening)
        if len(active_owners) != 1:
            raise Error(f"staged changed path {path} is not owned by exactly one active/transitioning row: {active_owners}")


def git(root, args, *, text=False):
    result = subprocess.run(["git", *args], cwd=root, env=clean_git_environment(), stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=text, check=False)
    if result.returncode:
        raise Error(f"git {' '.join(args)} failed")
    return result.stdout


def check_pins(root):
    for path in (root / "planning/MIGRATION_PLAN.md", root / "planning/MIGRATION_CHECKLIST.md"):
        if PIN not in path.read_text(encoding="utf-8"):
            raise Error(f"pinned Java commit missing from {path}")
    line = git(root, ["ls-files", "--stage", "--", "java-tron"], text=True).strip().splitlines()
    if len(line) != 1:
        raise Error("java-tron must have exactly one staged gitlink")
    match = re.fullmatch(r"160000 ([0-9a-f]{40}) 0\tjava-tron", line[0])
    if not match or match.group(1) != PIN:
        raise Error("java-tron staged gitlink pin/mode mismatch")
    head_entry = git(root, ["ls-tree", "HEAD", "--", "java-tron"], text=True).strip()
    if head_entry != f"160000 commit {PIN}\tjava-tron":
        raise Error("java-tron HEAD gitlink pin/mode mismatch")
    checked = subprocess.run(["git", "-C", str(root / "java-tron"), "rev-parse", "HEAD"], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=False)
    if checked.returncode or checked.stdout.strip() != PIN:
        raise Error("checked-out java-tron HEAD pin mismatch")
    if not (root / "java-tron/protocol/src/main/protos").is_dir():
        raise Error("canonical java-tron proto tree is unavailable")


def closed(value, keys, description):
    if not isinstance(value, dict) or set(value) != set(keys):
        raise Error(f"{description} has missing or extra fields")
    return value


def valid_path(path):
    return isinstance(path, str) and path and not path.startswith("/") and ".." not in PurePosixPath(path).parts and "\x00" not in path


def staged_binding(root, binding, description="binding"):
    closed(binding, {"path", "role", "git_mode", "git_blob", "sha256"}, description)
    path = binding["path"]
    if not valid_path(path) or binding["role"] not in {"input", "output", "implementation", "staged-candidate"} or binding["git_mode"] not in {"100644", "100755", "120000", "160000"} or not HEX40.fullmatch(binding["git_blob"]) or not HEX64.fullmatch(binding["sha256"]):
        raise Error(f"invalid {description}: {path!r}")
    lines = git(root, ["ls-files", "--stage", "--", path], text=True).splitlines()
    expected = f"{binding['git_mode']} {binding['git_blob']} 0\t{path}"
    if lines != [expected]:
        raise Error(f"index binding mismatch {path}")
    data = git(root, ["cat-file", "blob", binding["git_blob"]])
    if hashlib.sha256(data).hexdigest() != binding["sha256"]:
        raise Error(f"stale staged binding {path}")


def bootstrap_digest(manifest):
    unsigned = dict(manifest); unsigned.pop("manifest_digest", None)
    return digest(unsigned)

def archived_binding(root, binding, description):
    closed(binding, {"path", "git_mode", "git_blob", "sha256"}, description)
    if not valid_path(binding["path"]) or binding["git_mode"] not in {"100644", "100755"} or not HEX40.fullmatch(binding["git_blob"]) or not HEX64.fullmatch(binding["sha256"]):
        raise Error(f"invalid {description}")
    expected = f"{binding['git_mode']} blob {binding['git_blob']}\t{binding['path']}"
    if git(root, ["ls-tree", "HEAD", "--", binding["path"]], text=True).splitlines() != [expected]:
        raise Error(f"archived path/mode/blob mismatch: {binding['path']}")
    data = git(root, ["cat-file", "blob", binding["git_blob"]])
    if hashlib.sha256(data).hexdigest() != binding["sha256"]:
        raise Error(f"stale {description}: {binding['path']}")


def validate_bootstrap_shape(manifest, item):
    closed(manifest, {"schema", "item_id", "bootstrap_scope", "validator", "cardinality", "inputs", "outputs", "result", "source", "manifest_digest"}, f"{item} bootstrap manifest")
    if manifest["schema"] != BOOT or manifest["item_id"] != item or manifest["bootstrap_scope"] != ["ORCL-001", "ORCL-002", "ORCL-004"] or manifest["result"] != "passed":
        raise Error(f"{item}: invalid bootstrap identity/scope/result")
    cardinality = closed(manifest["cardinality"], {"expected", "executed", "passed", "failed", "skipped"}, f"{item} bootstrap cardinality")
    if any(type(v) is not int or v < 0 for v in cardinality.values()) or cardinality["executed"] != cardinality["expected"] or cardinality["passed"] != cardinality["expected"] or cardinality["failed"] or cardinality["skipped"]:
        raise Error(f"{item}: invalid bootstrap cardinality")
    if manifest["source"] != {"java_gitlink_commit": PIN}:
        raise Error(f"{item}: stale Java pin")
    md = closed(manifest["manifest_digest"], {"algorithm", "canonicalization", "value"}, f"{item} bootstrap digest")
    if md["algorithm"] != "sha256" or md["value"] != bootstrap_digest(manifest):
        raise Error(f"{item}: bootstrap digest mismatch")


def run_policy(root, item, path):
    policy = "tools/migration/tracker-validator/bootstrap_policy.py"
    lines = git(root, ["ls-files", "--stage", "--", policy], text=True).splitlines()
    if len(lines) != 1:
        raise Error(f"{item}: staged bootstrap policy implementation missing")
    match = re.fullmatch(rf"100755 ([0-9a-f]{{40}}) 0\t{re.escape(policy)}", lines[0])
    if not match:
        raise Error(f"{item}: staged bootstrap policy implementation is invalid")
    import tempfile
    with tempfile.TemporaryDirectory(prefix="tracker-bootstrap-policy-") as temporary:
        controller = Path(temporary) / "bootstrap_policy.py"
        controller.write_bytes(git(root, ["cat-file", "blob", match.group(1)]))
        controller.chmod(0o500)
        environment = {"PATH": "/usr/bin:/bin", "LANG": "C", "LC_ALL": "C", "HOME": temporary, "TMPDIR": temporary, "PYTHONDONTWRITEBYTECODE": "1"}
        result = subprocess.run([sys.executable, "-B", "-I", "-E", str(controller), "--repo-root", str(root), path.relative_to(root).as_posix()], cwd=root, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=environment, timeout=1800, check=False)
    if result.returncode:
        raise Error(f"{item}: bound bootstrap policy failed: {result.stderr.decode('utf-8', 'replace')[:300]}")


def schema_validate(value, schema, root_schema, location="$"):
    if "$ref" in schema:
        reference = schema["$ref"]
        if not isinstance(reference, str) or not reference.startswith("#/"):
            raise Error(f"{location}: unsupported evidence schema reference")
        target = root_schema
        for part in reference[2:].split("/"):
            if not isinstance(target, dict) or part not in target:
                raise Error(f"{location}: unresolved evidence schema reference")
            target = target[part]
        schema_validate(value, target, root_schema, location)
        return
    expected_type = schema.get("type")
    types = {"object": dict, "array": list, "string": str, "integer": int}
    if expected_type in types and (not isinstance(value, types[expected_type]) or expected_type == "integer" and isinstance(value, bool)):
        raise Error(f"{location}: evidence schema type mismatch")
    if "const" in schema and value != schema["const"]:
        raise Error(f"{location}: evidence schema const mismatch")
    if "enum" in schema and value not in schema["enum"]:
        raise Error(f"{location}: evidence schema enum mismatch")
    if isinstance(value, dict):
        required = schema.get("required", [])
        if not isinstance(required, list) or any(key not in value for key in required):
            raise Error(f"{location}: evidence schema required field missing")
        properties = schema.get("properties", {})
        if schema.get("additionalProperties") is False and set(value) - set(properties):
            raise Error(f"{location}: evidence schema additional field")
        for key, child in value.items():
            subschema = properties.get(key, schema.get("additionalProperties"))
            if isinstance(subschema, dict):
                schema_validate(child, subschema, root_schema, f"{location}.{key}")
    if isinstance(value, list):
        if len(value) < schema.get("minItems", 0) or "maxItems" in schema and len(value) > schema["maxItems"]:
            raise Error(f"{location}: evidence schema array cardinality")
        if isinstance(schema.get("items"), dict):
            for index, child in enumerate(value):
                schema_validate(child, schema["items"], root_schema, f"{location}[{index}]")
    if isinstance(value, str) and "pattern" in schema and re.fullmatch(schema["pattern"], value) is None:
        raise Error(f"{location}: evidence schema pattern mismatch")
    if isinstance(value, int) and not isinstance(value, bool) and value < schema.get("minimum", value):
        raise Error(f"{location}: evidence schema minimum")


def validate_against_standard_schema(root, manifest):
    schema = load(root / "tools/migration/evidence-schema/evidence-v1.schema.json")
    if not isinstance(schema, dict) or schema.get("$schema") != "https://json-schema.org/draft/2020-12/schema":
        raise Error("standard evidence schema is missing or unsupported")
    schema_validate(manifest, schema, schema)



def acceptance_contract(row):
    clauses = re.findall(r"\[acceptance-clause:([A-Z][A-Z0-9-]+)\]", row["acceptance"])
    case_groups = re.findall(r"\[acceptance-cases:([A-Z0-9,-]+)\]", row["acceptance"])
    if len(clauses) != len(case_groups) or not clauses:
        raise Error(f"{row['id']}: acceptance contract lacks atomic clause/case IDs")
    mapping = []
    for clause, group in zip(clauses, case_groups):
        cases = group.split(",")
        if not cases or any(not re.fullmatch(r"[A-Z][A-Z0-9-]+", case) for case in cases) or cases != sorted(set(cases)):
            raise Error(f"{row['id']}: acceptance cases are invalid, duplicated, or unsorted")
        mapping.append({"clause_id": clause, "case_ids": cases})
    if [entry["clause_id"] for entry in mapping] != sorted(set(entry["clause_id"] for entry in mapping)):
        raise Error(f"{row['id']}: acceptance clauses are invalid, duplicated, or unsorted")
    return mapping


def materialize_index(root, destination, tree=None, source_git_dir=None, source_object_dir=None):
    tree = tree or git(root, ["write-tree"], text=True).strip()
    git_dir = source_git_dir or Path(git(root, ["rev-parse", "--absolute-git-dir"], text=True).strip())
    clean_environment = clean_git_environment()
    metadata_command = ["git", f"--git-dir={git_dir}", f"--work-tree={root}"]
    head_result = subprocess.run([*metadata_command, "rev-parse", "HEAD"], env=clean_environment, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=False)
    if head_result.returncode:
        raise Error("could not resolve source HEAD")
    head = head_result.stdout.strip()
    objects = source_object_dir or Path(git(root, ["rev-parse", "--path-format=absolute", "--git-path", "objects"], text=True).strip())
    with tempfile.TemporaryDirectory(prefix="validate-tracker-materialize-") as temporary:
        index = Path(temporary) / "index"
        environment = clean_environment.copy()
        environment["GIT_INDEX_FILE"] = str(index)
        command = metadata_command
        for args in (["read-tree", tree], ["checkout-index", "--all", "--force", f"--prefix={destination}{os.sep}"]):
            result = subprocess.run([*command, *args], env=environment, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=False)
            if result.returncode:
                raise Error("could not materialize immutable staged checkout")
    init = subprocess.run(["git", "init", "-q", str(destination)], env=clean_environment, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=False)
    if init.returncode:
        raise Error("could not initialize staged repository metadata")
    alternate = destination / ".git/objects/info/alternates"
    alternate.parent.mkdir(parents=True, exist_ok=True)
    alternate.write_text(str(objects.resolve(strict=True)) + "\n", encoding="utf-8")
    for args in (["git", "read-tree", tree], ["git", "update-ref", "HEAD", head]):
        result = subprocess.run(args, cwd=destination, env=clean_environment, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=False)
        if result.returncode:
            raise Error("could not bind staged repository metadata")
    for line in git(root, ["ls-tree", "-r", tree], text=True).splitlines():
        match = re.fullmatch(r"160000 commit ([0-9a-f]{40})\t(.+)", line)
        if not match:
            continue
        commit, relative = match.groups()
        source = root / relative
        target = destination / relative
        if not source.is_dir():
            raise Error(f"staged gitlink checkout is unavailable: {relative}")
        clone = subprocess.run(["git", "clone", "-q", "--shared", "--no-checkout", str(source), str(target)], stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=False)
        checkout = subprocess.run(["git", "checkout", "-q", "--detach", commit], cwd=target, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=False) if clone.returncode == 0 else clone
        if checkout.returncode:
            raise Error(f"could not materialize staged gitlink: {relative}")
    for base, dirs, files in os.walk(destination):
        for name in dirs:
            path = Path(base) / name
            if path.is_symlink():
                raise Error("staged checkout contains symlinked directory")
            path.chmod(0o500)
        for name in files:
            path = Path(base) / name
            if path.is_symlink():
                raise Error("staged checkout contains symlink")
            path.chmod(0o500 if os.access(path, os.X_OK) else 0o400)
    destination.chmod(0o500)


def validate_replay_cardinality(envelope, card, item):
    execution_keys = ("expected", "executed", "passed", "failed", "skipped")
    if isinstance(envelope, dict) and set(envelope) == {"result", "cardinality"} and envelope["result"] == "passed":
        observed_cardinality = envelope["cardinality"]
        expected_cardinality = card
    elif isinstance(envelope, dict) and envelope.get("self_check") == "passed" and type(envelope.get("jvm_executions")) is int:
        count = envelope["jvm_executions"]
        observed_cardinality = {"expected": count, "executed": count, "passed": count, "failed": 0, "skipped": 0}
        expected_cardinality = {key: card[key] for key in execution_keys}
    elif isinstance(envelope, dict) and envelope.get("self_test") == "passed" and isinstance(envelope.get("cardinality"), dict):
        observed_cardinality = {key: envelope["cardinality"].get(key) for key in execution_keys}
        expected_cardinality = {key: card[key] for key in execution_keys}
    else:
        raise Error(f"{item}: staged command result envelope is unsupported")
    if observed_cardinality != expected_cardinality:
        raise Error(f"{item}: staged command cardinality/result mismatch")


def replay_standard(root, manifest, item):
    command = manifest["command"]
    implementation = command["argv"][0].removeprefix("./")
    keys = {(binding["path"], binding["role"]) for binding in manifest["bindings"]}
    if not valid_path(implementation) or (implementation, "implementation") not in keys:
        raise Error(f"{item}: command implementation must be repository-bound")
    outputs = [binding["path"] for binding in manifest["bindings"] if binding["role"] == "output"]
    with tempfile.TemporaryDirectory(prefix="tracker-standard-replay-") as temporary:
        checkout = Path(temporary) / "repo"
        checkout.mkdir(mode=0o700)
        materialize_index(root, checkout)
        checkout.chmod(0o700)
        for relative in outputs:
            path = checkout / relative
            current = path.parent
            while current != checkout:
                current.chmod(0o700)
                current = current.parent
            if path.exists():
                path.chmod(0o600)
        for variable in ("HOME", "TMPDIR"):
            value = command["environment"].get(variable)
            if value and valid_path(value):
                runtime_dir = checkout / value
                runtime_dir.mkdir(parents=True, exist_ok=True, mode=0o700)
        environment = dict(command["environment"])
        environment["PYTHONDONTWRITEBYTECODE"] = "1"
        result = subprocess.run(command["argv"], cwd=checkout, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=environment, timeout=1800, check=False)
        observed = {"exit_status": result.returncode, "stdout_sha256": hashlib.sha256(result.stdout).hexdigest(), "stderr_sha256": hashlib.sha256(result.stderr).hexdigest()}
        if observed != {key: command[key] for key in observed}:
            raise Error(f"{item}: staged command observation mismatch")
        try:
            envelope = json.loads(result.stdout, object_pairs_hook=lambda pairs: unique_object(pairs, "acceptance result"))
        except (UnicodeDecodeError, json.JSONDecodeError) as error:
            raise Error(f"{item}: staged command did not emit exact JSON result") from error
        validate_replay_cardinality(envelope, manifest["cardinality"], item)
        staged_by_path = {binding["path"]: binding for binding in manifest["bindings"]}
        for relative in outputs:
            produced = checkout / relative
            if not produced.is_file() or produced.is_symlink() or hashlib.sha256(produced.read_bytes()).hexdigest() != staged_by_path[relative]["sha256"]:
                raise Error(f"{item}: staged command output mismatch: {relative}")


TRACKER_REPLAY_EXEMPT_ARGV = [
    "./tools/migration/validate-tracker",
    "--check-status",
    "--check-deps",
    "--check-paths",
    "--check-pins",
    "--check-manifests",
    "--check-decisions",
    "--check-package-inputs",
    "--check-package-closure",
    "FRESH-001",
    "--package-scope",
    "planning/package-scope.json",
]
TRACKER_REPLAY_EXEMPT_BINDINGS = {
    ("planning/evidence/ORCL-001/manifest.json", "input"),
    ("planning/evidence/ORCL-002/manifest.json", "input"),
    ("planning/evidence/ORCL-004/bootstrap-migrations/ORCL-001.json", "output"),
    ("planning/evidence/ORCL-004/bootstrap-migrations/ORCL-002.json", "output"),
    ("planning/evidence/ORCL-004/migrated/ORCL-001.json", "output"),
    ("planning/evidence/ORCL-004/migrated/ORCL-002.json", "output"),
    ("planning/package-scope.json", "input"),
    ("tools/migration/evidence-schema/evidence-v1.schema.json", "input"),
    ("tools/migration/package-input-inventory/scanner.py", "input"),
    ("tools/migration/tracker-validator/bootstrap_policy.py", "input"),
    ("tools/migration/tracker-validator/validator.py", "input"),
    ("tools/migration/validate-tracker", "implementation"),
}


def standard_replay_required(manifest):
    command = manifest.get("command")
    bindings = manifest.get("bindings")
    if manifest.get("item_id") != "ORCL-004" or not isinstance(command, dict) or not isinstance(bindings, list):
        return True
    if command.get("argv") != TRACKER_REPLAY_EXEMPT_ARGV:
        return True
    binding_keys = []
    for binding in bindings:
        if not isinstance(binding, dict):
            return True
        binding_keys.append((binding.get("path"), binding.get("role")))
    return len(binding_keys) != len(TRACKER_REPLAY_EXEMPT_BINDINGS) or set(binding_keys) != TRACKER_REPLAY_EXEMPT_BINDINGS


def validate_standard(root, manifest, item, *, migrated=False, replay=True):
    validate_against_standard_schema(root, manifest)
    required = {"schema", "item_id", "command", "bindings", "acceptance_mapping", "cardinality", "decisions", "package", "result", "manifest_digest"}
    if migrated:
        required.add("bootstrap_migration")
    closed(manifest, required, f"{item} standard manifest")
    if manifest["schema"] != STANDARD or manifest["item_id"] != item or manifest["result"] != "passed":
        raise Error(f"{item}: invalid standard identity/result")
    command = closed(manifest["command"], {"argv", "exit_status", "stdout_sha256", "stderr_sha256", "environment"}, f"{item} command")
    if not isinstance(command["argv"], list) or not command["argv"] or not all(isinstance(x, str) and x for x in command["argv"]) or command["exit_status"] != 0 or not HEX64.fullmatch(command["stdout_sha256"]) or not HEX64.fullmatch(command["stderr_sha256"]) or not isinstance(command["environment"], dict) or not all(isinstance(k, str) and isinstance(v, str) for k, v in command["environment"].items()):
        raise Error(f"{item}: invalid command result")
    bindings = manifest["bindings"]
    if not isinstance(bindings, list) or not bindings:
        raise Error(f"{item}: exact bindings missing")
    keys = []
    for binding in bindings:
        staged_binding(root, binding, f"{item} binding")
        keys.append((binding["path"], binding["role"]))
    if keys != sorted(keys) or len(keys) != len(set(keys)) or len({path for path, _ in keys}) != len(keys):
        raise Error(f"{item}: bindings must be uniquely path-sorted")
    implementation = command["argv"][0].removeprefix("./")
    if not valid_path(implementation) or (implementation, "implementation") not in keys:
        raise Error(f"{item}: command implementation is not repository-bound and bound")
    tracker_row = rows(root)[item]
    mapping = manifest["acceptance_mapping"]
    expected_mapping = acceptance_contract(tracker_row)
    if mapping != expected_mapping:
        raise Error(f"{item}: evidence does not exactly map every named acceptance clause/case")
    card = closed(manifest["cardinality"], {"expected", "executed", "passed", "failed", "skipped", "acceptance_clauses", "oracle_cases"}, f"{item} cardinality")
    if any(type(v) is not int or v < 0 for v in card.values()) or card["executed"] != card["expected"] or card["passed"] != card["expected"] or card["failed"] or card["skipped"] or card["executed"] != card["passed"] + card["failed"] + card["skipped"]:
        raise Error(f"{item}: invalid standard cardinality")
    mapped_cases = [case for clause in mapping for case in clause["case_ids"]]
    if card["acceptance_clauses"] != len(mapping) or card["oracle_cases"] != len(mapped_cases) or len(mapped_cases) != len(set(mapped_cases)):
        raise Error(f"{item}: acceptance mapping cardinality is coarse, zero, or duplicated")
    decisions = manifest["decisions"]
    if not isinstance(decisions, list):
        raise Error(f"{item}: decisions must be an array")
    decision_ids = []
    for ref in decisions:
        closed(ref, {"id", "sha256"}, f"{item} decision reference")
        if not re.fullmatch(r"DEC-[A-Z0-9-]+", ref["id"]) or not HEX64.fullmatch(ref["sha256"]):
            raise Error(f"{item}: invalid decision reference")
        path = root / f"planning/decisions/{ref['id']}.json"
        if not path.is_file() or hashlib.sha256(path.read_bytes()).hexdigest() != ref["sha256"]:
            raise Error(f"{item}: stale decision digest {ref['id']}")
        decision_ids.append(ref["id"])
    if decision_ids != sorted(set(decision_ids)):
        raise Error(f"{item}: decisions must be unique and sorted")
    if decision_ids != required_decisions(tracker_row):
        raise Error(f"{item}: evidence decisions do not exactly match derived tracker decisions")
    package = closed(manifest["package"], {"classification", "inventory_digest", "ambient_dependencies"}, f"{item} package")
    if package["classification"] not in {"packaged", "non-packaged", "not-applicable"} or not HEX64.fullmatch(package["inventory_digest"]) or not isinstance(package["ambient_dependencies"], list):
        raise Error(f"{item}: invalid package binding")
    inventory = scan_inputs(root)
    expected_inventory = inventory["inventory_digest"] if package["classification"] == "packaged" else ZERO
    expected_ambient = inventory["ambient_dependencies"] if package["classification"] == "packaged" else []
    if package["inventory_digest"] != expected_inventory or package["ambient_dependencies"] != expected_ambient:
        raise Error(f"{item}: stale package inventory/ambient binding")
    if migrated:
        migration = closed(manifest["bootstrap_migration"], {"source_schema", "bootstrap_digest", "policy_command", "policy_exit_status"}, f"{item} bootstrap migration")
        expected_policy = POLICY_COMMAND + [f"planning/evidence/{item}/manifest.json"]
        if migration["source_schema"] != BOOT or not HEX64.fullmatch(migration["bootstrap_digest"]) or migration["policy_command"] != expected_policy or migration["policy_exit_status"] != 0:
            raise Error(f"{item}: invalid bootstrap migration provenance")
    md = closed(manifest["manifest_digest"], {"algorithm", "canonicalization", "value"}, f"{item} standard digest")
    unsigned = dict(manifest); unsigned.pop("manifest_digest")
    if md != {"algorithm": "sha256", "canonicalization": CANON, "value": digest(unsigned)}:
        raise Error(f"{item}: standard digest mismatch")
    if replay:
        replay_standard(root, manifest, item)
    elif standard_replay_required(manifest):
        raise Error(f"{item}: replay may only be skipped for the bound tracker validator")


def validate_migration_record(record, item, bootstrap, standard):
    closed(record, {"schema", "item_id", "source_schema", "bootstrap_manifest", "bootstrap_digest", "policy_command", "policy_exit_status", "standard_manifest", "standard_digest"}, f"{item} migration record")
    expected_policy = POLICY_COMMAND + [f"planning/evidence/{item}/manifest.json"]
    expected = {"schema": "bootstrap-migration-record/v1", "item_id": item, "source_schema": BOOT, "bootstrap_manifest": f"planning/evidence/{item}/manifest.json", "bootstrap_digest": bootstrap["manifest_digest"]["value"], "policy_command": expected_policy, "policy_exit_status": 0, "standard_manifest": f"planning/evidence/ORCL-004/migrated/{item}.json", "standard_digest": standard["manifest_digest"]["value"]}
    if record != expected:
        raise Error(f"{item}: migration record is stale or not closed")


def check_manifests(root, records):
    for item, row in records.items():
        path = root / f"planning/evidence/{item}/manifest.json"
        if row["status"] != "DONE":
            continue
        if not path.is_file():
            raise Error(f"{item}: DONE manifest missing")
        manifest = load(path)
        if manifest.get("schema") == BOOT:
            if item not in BOOT_ITEMS:
                raise Error(f"{item}: bootstrap schema forbidden")
            validate_bootstrap_shape(manifest, item)
            for binding in manifest["inputs"]:
                archived_binding(root, binding, f"{item} bootstrap input")
            for output in manifest["outputs"]:
                if set(output) != {"path", "sha256"} or not valid_path(output["path"]) or not HEX64.fullmatch(output["sha256"]):
                    raise Error(f"{item}: invalid bootstrap output")
                target = root / output["path"]
                if not target.is_file() or hashlib.sha256(target.read_bytes()).hexdigest() != output["sha256"]:
                    raise Error(f"{item}: stale output {output['path']}")
            record_path = root / f"planning/evidence/ORCL-004/bootstrap-migrations/{item}.json"
            standard_path = root / f"planning/evidence/ORCL-004/migrated/{item}.json"
            if not record_path.is_file() or not standard_path.is_file():
                raise Error(f"{item}: bootstrap is unmigrated")
            run_policy(root, item, path)
            standard = load(standard_path)
            validate_standard(root, standard, item, migrated=True, replay=standard_replay_required(standard))
            if standard["bootstrap_migration"]["bootstrap_digest"] != manifest["manifest_digest"]["value"]:
                raise Error(f"{item}: standard migration digest link mismatch")
            validate_migration_record(load(record_path), item, manifest, standard)
        else:
            validate_standard(root, manifest, item, replay=standard_replay_required(manifest))
    evidence = root / "planning/evidence"
    for path in evidence.glob("*/manifest.json"):
        manifest = load(path)
        if manifest.get("schema") == BOOT and manifest.get("item_id") not in BOOT_ITEMS:
            raise Error(f"unpermitted bootstrap manifest {path}")


def check_decisions(root, records):
    for item, row in records.items():
        decisions = required_decisions(row)
        for decision_id in decisions:
            if decision_id not in records or not decision_id.startswith("DEC-"):
                raise Error(f"{item}: unknown decision {decision_id}")
            if decision_id not in dependency_closure(records, item):
                raise Error(f"{item}: derived decision is not a dependency {decision_id}")
        if item.startswith("DEC-") and decisions:
            raise Error(f"{item}: decision row cannot require tracker decisions")
        if item.startswith("DEC-") and row["status"] == "DONE":
            path = root / f"planning/decisions/{item}.json"
            if not path.is_file():
                raise Error(f"{item}: decision record missing")
            decision = load(path)
            required = {"id", "owner", "alternatives", "constraints", "trigger", "deadline", "required_evidence", "selected_outcome", "attempted_resolution", "downstream_reentry"}
            if not required <= set(decision) or decision.get("id") != item or not decision.get("selected_outcome"):
                raise Error(f"{item}: incomplete decision record")
    for row in records.values():
        if row["status"] not in {"READY", "IN-PROGRESS", "DONE"}:
            continue
        pending = sorted(decision_id for decision_id in required_decisions(row) if records[decision_id]["status"] != "DONE")
        if pending:
            raise Error(f"{row['id']}: {row['status']} before required decisions {pending}")


def match_owner(path, records):
    found = []
    for row in records.values():
        for pattern in row["paths"] + [f"planning/evidence/{row['id']}/**"]:
            pattern = norm_pattern(pattern)
            if pattern.endswith("/**") and (path == pattern[:-3] or path.startswith(pattern[:-3] + "/")):
                found.append(row["id"])
            elif fnmatch.fnmatchcase(path, pattern):
                found.append(row["id"])
    return sorted(set(found))


def scan_inputs(root):
    scanner = SCANNER_OVERRIDE or (root / "tools/migration/package-input-inventory/scanner.py")
    command = [sys.executable, "-B", str(scanner), "--root", str(root), "--json"]
    environment = os.environ.copy()
    environment["PYTHONDONTWRITEBYTECODE"] = "1"
    result = subprocess.run(command, cwd=root, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, env=environment, check=False)
    if result.returncode:
        raise Error("package scanner failed: " + result.stderr.strip())
    try:
        value = json.loads(result.stdout, object_pairs_hook=lambda pairs: unique_object(pairs, "package scanner output"))
    except json.JSONDecodeError as error:
        raise Error("package scanner emitted invalid JSON") from error
    if not isinstance(value, dict) or set(value) != {"schema", "inputs", "inventory_digest", "ambient_dependencies"} or value["schema"] != "package-input-inventory/v1" or not isinstance(value["ambient_dependencies"], list) or not HEX64.fullmatch(value["inventory_digest"]):
        raise Error("package scanner emitted invalid closed envelope")
    if value["inventory_digest"] != digest({"inputs": value["inputs"], "ambient_dependencies": value["ambient_dependencies"]}):
        raise Error("package scanner inventory digest mismatch")
    names = []
    for ambient in value["ambient_dependencies"]:
        closed(ambient, {"name", "kind", "required_by", "resolution", "path", "sha256", "version", "configuration"}, "ambient dependency")
        if not isinstance(ambient["name"], str) or not ambient["name"] or ambient["kind"] != "executable" or ambient["resolution"] not in {"resolved", "unresolved"}:
            raise Error("invalid ambient dependency identity")
        if not isinstance(ambient["required_by"], list) or not ambient["required_by"] or ambient["required_by"] != sorted(set(ambient["required_by"])) or not all(valid_path(path) for path in ambient["required_by"]):
            raise Error(f"invalid ambient dependency consumers: {ambient['name']}")
        if ambient["resolution"] == "resolved":
            path = Path(ambient["path"])
            if not path.is_absolute() or not path.is_file() or not HEX64.fullmatch(ambient["sha256"]) or hashlib.sha256(path.read_bytes()).hexdigest() != ambient["sha256"] or not ambient["version"]:
                raise Error(f"stale resolved ambient dependency: {ambient['name']}")
        elif any(ambient[key] for key in ("path", "sha256", "version")):
            raise Error(f"unresolved ambient dependency carries false identity: {ambient['name']}")
        if not isinstance(ambient["configuration"], list):
            raise Error(f"invalid ambient configuration: {ambient['name']}")
        for config in ambient["configuration"]:
            closed(config, {"name", "resolution", "value", "value_sha256"}, "ambient configuration")
            if not isinstance(config["name"], str) or config["resolution"] not in {"set", "unset"} or config["resolution"] == "set" and (not config["value"] or not HEX64.fullmatch(config["value_sha256"]) or hashlib.sha256(config["value"].encode()).hexdigest() != config["value_sha256"]) or config["resolution"] == "unset" and (config["value"] or config["value_sha256"]):
                raise Error(f"invalid ambient configuration: {ambient['name']}")
        names.append(ambient["name"])
    if names != sorted(set(names)):
        raise Error("ambient dependencies must be unique and sorted")
    return value


def check_package(root, records, scope_path, closure):
    scope = load(scope_path)
    closed(scope, {"schema", "entries"}, "package scope")
    if scope["schema"] != "package-scope/v1" or not isinstance(scope["entries"], list):
        raise Error("invalid package-scope envelope")
    by_path = {}
    for entry in scope["entries"]:
        closed(entry, {"path", "classification", "owner", "sha256", "reason", "evidence"}, "package-scope entry")
        path = entry["path"]
        if not valid_path(path) or path in by_path or entry["classification"] not in {"packaged", "non-packaged"} or not HEX64.fullmatch(entry["sha256"]) or not isinstance(entry["reason"], str) or not isinstance(entry["evidence"], str):
            raise Error(f"invalid/duplicate package-scope entry {path!r}")
        by_path[path] = entry
    inventory = scan_inputs(root)
    inventory_paths = set()
    for obj in inventory["inputs"]:
        if not isinstance(obj, dict):
            raise Error("invalid package inventory input")
        fields = frozenset(obj)
        regular_fields = frozenset({"path", "sha256", "kind"})
        submodule_fields = regular_fields | {"source", "gitlink", "blob"}
        if fields not in {regular_fields, submodule_fields}:
            raise Error("package inventory input has invalid fields")
        path = obj["path"]
        if path in inventory_paths or not valid_path(path) or not HEX64.fullmatch(obj["sha256"]):
            raise Error(f"invalid/duplicate package inventory input {path!r}")
        if fields == submodule_fields:
            match = re.fullmatch(r"submodule:([0-9a-f]{40}):(.+)", obj["source"])
            if not match or match.group(1) != obj["gitlink"] or not HEX40.fullmatch(obj["gitlink"]) or not HEX40.fullmatch(obj["blob"]):
                raise Error(f"invalid submodule package inventory binding {path!r}")
            prefix, separator, nested = path.partition("/")
            if not separator or prefix != "java-tron" or nested != match.group(2):
                raise Error(f"submodule package inventory path mismatch {path!r}")
        elif path.startswith("java-tron/"):
            raise Error(f"unbound submodule package inventory input {path!r}")
        inventory_paths.add(path)
        owners = match_owner(path, records)
        entry = by_path.get(path)
        if entry and entry["classification"] == "non-packaged":
            if owners or entry["owner"] != "none" or entry["sha256"] != obj["sha256"] or not entry["reason"] or not entry["evidence"]:
                raise Error(f"stale/incomplete non-packaged classification {path}")
            continue
        if len(owners) != 1:
            raise Error(f"package input {path} has {len(owners)} owners: {owners}")
        if not entry or entry["classification"] != "packaged" or entry["owner"] != owners[0] or entry["sha256"] != obj["sha256"] or entry["reason"] or entry["evidence"]:
            raise Error(f"package classification mismatch {path}")
    stale = set(by_path) - inventory_paths
    if stale:
        raise Error(f"stale package-scope entries: {sorted(stale)}")
    if closure:
        if closure not in records:
            raise Error(f"unknown closure row {closure}")
        unresolved = [ambient["name"] for ambient in inventory["ambient_dependencies"] if ambient["resolution"] != "resolved"]
        if unresolved:
            raise Error(f"{closure}: unresolved required ambient dependencies: {sorted(unresolved)}")
        upstream = dependency_closure(records, closure)
        packaged = {entry["owner"] for entry in scope["entries"] if entry["classification"] == "packaged"}
        missing = packaged - upstream
        if missing:
            raise Error(f"{closure}: package owners outside dependency closure: {sorted(missing)}")


ORCL004_CHECK_CONTRACTS = {
    "status": ("ORCL-004-01-STATUS", "ORCL-004-STATUS"),
    "deps": ("ORCL-004-02-DEPS-FRONTIER", "ORCL-004-DEPS-FRONTIER"),
    "paths": ("ORCL-004-03-PATHS-TRANSITION-OWNERSHIP", "ORCL-004-PATHS-TRANSITION-OWNERSHIP"),
    "pins": ("ORCL-004-04-PINS", "ORCL-004-PINS"),
    "manifests": ("ORCL-004-05-MANIFESTS-BOOTSTRAP-MIGRATION", "ORCL-004-MANIFESTS-BOOTSTRAP-MIGRATION"),
    "decisions": ("ORCL-004-06-DECISIONS-MAPPING", "ORCL-004-DECISIONS-MAPPING"),
    "package-inputs": ("ORCL-004-07-PACKAGE-INPUTS", "ORCL-004-PACKAGE-INPUTS"),
    "package-closure": ("ORCL-004-08-PACKAGE-CLOSURE", "ORCL-004-PACKAGE-CLOSURE"),
}


def result_envelope(records, selected):
    declared = acceptance_contract(records["ORCL-004"])
    declared_by_clause = {entry["clause_id"]: entry["case_ids"] for entry in declared}
    expected_mapping = [ORCL004_CHECK_CONTRACTS[name] for name in selected]
    for clause, case in expected_mapping:
        if declared_by_clause.get(clause) != [case]:
            raise Error(f"ORCL-004: {clause} marker does not match its validator check family")
    count = len(expected_mapping)
    return {
        "cardinality": {
            "acceptance_clauses": count,
            "executed": count,
            "expected": count,
            "failed": 0,
            "oracle_cases": len({case for _, case in expected_mapping}),
            "passed": count,
            "skipped": 0,
        },
        "result": "passed",
    }


def main(argv=None):
    global SCANNER_OVERRIDE
    parser = argparse.ArgumentParser()
    for name in ("status", "deps", "paths", "pins", "manifests", "decisions", "package-inputs"):
        parser.add_argument("--check-" + name, action="store_true")
    parser.add_argument("--check-package-closure", metavar="ROW")
    parser.add_argument("--package-scope", type=Path)
    parser.add_argument("--repo-root", type=Path, default=Path.cwd())
    parser.add_argument("--staged-repo-root", type=Path, help=argparse.SUPPRESS)
    parser.add_argument("--staged-git-dir", type=Path, help=argparse.SUPPRESS)
    parser.add_argument("--staged-object-dir", type=Path, help=argparse.SUPPRESS)
    parser.add_argument("--staged-tree", help=argparse.SUPPRESS)
    parser.add_argument("--scanner", type=Path, help=argparse.SUPPRESS)
    parser.add_argument("--input-source-blob", help=argparse.SUPPRESS)
    parser.add_argument("--validator-source-blob", help=argparse.SUPPRESS)
    parser.add_argument("--diagnostics", action="store_true", help="emit a human-readable success diagnostic to stderr")
    args = parser.parse_args(argv)
    try:
        root = args.repo_root.resolve(strict=True)
        if not all((args.staged_repo_root, args.staged_git_dir, args.staged_object_dir, args.staged_tree, args.input_source_blob, args.validator_source_blob)):
            raise Error("staged repository, git directory, object directory, tree, tracker blob, and validator blob identities are all required")
        staged_temporary = None
        source_root = None
        source_git_dir = None
        source_object_dir = None
        if args.staged_repo_root:
            source_root = args.staged_repo_root.resolve(strict=True)
            source_git_dir = args.staged_git_dir.resolve(strict=True)
            source_object_dir = args.staged_object_dir.resolve(strict=True)
            staged_temporary = tempfile.TemporaryDirectory(prefix="validate-tracker-index-")
            root = Path(staged_temporary.name) / "repo"
            root.mkdir(mode=0o700)
            materialize_index(source_root, root, args.staged_tree, source_git_dir, source_object_dir)
        if args.scanner:
            SCANNER_OVERRIDE = args.scanner.resolve(strict=True)
        records = rows(source_root or root, input_source_blob=args.input_source_blob, validator_source_blob=args.validator_source_blob, source_git_dir=source_git_dir, source_label="staged tracker")
        selected = []
        if args.check_status:
            check_status(records)
            selected.append("status")
        if args.check_deps:
            check_deps(records)
            selected.append("deps")
        if args.check_paths:
            check_paths(root, records, validator_source_blob=args.validator_source_blob)
            selected.append("paths")
        if args.check_pins:
            check_pins(root)
            selected.append("pins")
        if args.check_manifests:
            check_manifests(root, records)
            selected.append("manifests")
        if args.check_decisions:
            check_decisions(root, records)
            selected.append("decisions")
        if args.check_package_inputs or args.check_package_closure:
            if not args.package_scope:
                raise Error("--package-scope is required")
            scope = args.package_scope if args.package_scope.is_absolute() else root / args.package_scope
            resolved = scope.resolve(strict=True)
            try:
                resolved.relative_to(root)
            except ValueError as error:
                raise Error("package-scope path escapes repository") from error
            check_package(root, records, resolved, args.check_package_closure)
            if args.check_package_inputs:
                selected.append("package-inputs")
            if args.check_package_closure:
                selected.append("package-closure")
        envelope = result_envelope(records, selected)
        print(json.dumps(envelope, sort_keys=True, separators=(",", ":")))
        if args.diagnostics:
            print(f"tracker valid: {len(records)} rows; {len(selected)} check families passed", file=sys.stderr)
        return 0
    except (Error, OSError, UnicodeError, subprocess.SubprocessError) as error:
        print(f"validate-tracker: error: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
