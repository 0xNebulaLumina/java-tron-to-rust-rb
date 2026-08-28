#!/usr/bin/env python3
"""Independently validate complete pinned-Java clause classification and strengthening fixtures."""
from __future__ import annotations

import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PIN = "72e31d9156408ed452a82ce602d816b8df6afc60"
ALLOWED_CASE_KINDS = {"golden", "differential"}
QUALITY_REASON = {
    "empty-test-class": "No executable @Test method was found.",
    "ignored-test": "The test is disabled or ignored.",
    "empty-test": "The test body has no executable behavior.",
    "weak-test": "No assertion, expected exception, failure, or mock verification was found.",
}
STOP = {
    "accept", "add", "all", "and", "are", "before", "command", "complete", "covers",
    "creates", "every", "exact", "fails", "from", "into", "java", "maps", "must",
    "none", "only", "oracle", "path", "paths", "proves", "reports", "requires",
    "source", "test", "tests", "that", "the", "this", "through", "using", "with",
}
DOMAIN = {
    "ACT": ("actuator", "contract"), "API": ("api", "wallet", "grpc"),
    "BLK": ("block", "chain"), "CAPS": ("capsule",), "CHAIN": ("chain", "block"),
    "CONF": ("config", "args"), "CONS": ("consensus", "dpos", "witness"),
    "CRYP": ("crypto", "signature", "hash"), "EVT": ("event", "filter", "plugin"),
    "GEN": ("genesis",), "KH": ("khaos", "fork"), "MET": ("metric", "prometheus"),
    "NET": ("net", "peer", "message"), "OPS": ("node", "database", "backup"),
    "P2P": ("p2p", "peer", "message"), "PERF": ("benchmark", "performance", "block"),
    "PKG": ("program", "node"), "PROTO": ("proto", "protocol", "message"),
    "RES": ("resource", "bandwidth", "energy"), "ROBUST": ("exception", "validate"),
    "RPC": ("api", "wallet", "grpc"), "SEC": ("crypto", "validate"),
    "SNAP": ("snapshot", "revoking"), "SOLNODE": ("solidity",),
    "STORAGE": ("store", "database", "db"), "STORE": ("store", "database", "db"),
    "SYNC": ("sync", "blockchain"), "TRIE": ("trie", "root"),
    "TX": ("transaction", "tx"), "VM": ("vm", "tvm", "runtime"),
    "WIRE": ("message", "protocol", "net"),
}


def canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode()


def verify_digest(value, field):
    unsigned = dict(value)
    observed = unsigned.pop(field, None)
    expected = hashlib.sha256(canonical(unsigned)).hexdigest()
    if observed != expected:
        raise ValueError(f"{field} mismatch")
    return observed


def unique(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON key: {key}")
        result[key] = value
    return result


def load(rel):
    return json.loads((ROOT / rel).read_text(encoding="utf-8"), object_pairs_hook=unique)


def checklist_rows(text):
    rows = []
    for line in text.splitlines():
        if not line.startswith("| ") or line.startswith("| ID ") or line.startswith("|---"):
            continue
        cells = [cell.strip() for cell in line.strip().strip("|").split("|")]
        if len(cells) == 9 and re.fullmatch(r"[A-Z][A-Z0-9-]+", cells[0]):
            rows.append({
                "id": cells[0], "status": "<control-plane>", "deps": cells[2],
                "owner": "<control-plane>", "paths": cells[5], "acceptance": cells[6],
                "blocker": cells[7], "defer": cells[8],
            })
    return rows


def checklist_semantics(text):
    rows = checklist_rows(text)
    inventory = [{"item_id": row["id"], "clause_id": clause_id,
                  "case_ids": cases, "clause": clause}
                 for row in rows
                 for clause_id, cases, clause in contracts(row["id"], row["acceptance"])]
    return hashlib.sha256(canonical(rows)).hexdigest(), inventory


def semantic_regression():
    base = "| ORCL-003 | [ ] IN-PROGRESS | ORCL-001 | G-A | implementORCL-003 | `a/**` | Works. | none | none |"
    completed = base.replace("[ ] IN-PROGRESS", "[x] DONE").replace("implementORCL-003", "unassigned")
    changed = base.replace("`a/**`", "`a/**`; `b/**`")
    if checklist_semantics(base) != checklist_semantics(completed):
        raise ValueError("status/owner-only checklist transition changed semantic coverage")
    if checklist_semantics(base) == checklist_semantics(changed):
        raise ValueError("semantic checklist growth was not detected")


def contracts(item, acceptance):
    clauses = re.findall(r"\[acceptance-clause:([A-Z][A-Z0-9-]+)\]", acceptance)
    groups = re.findall(r"\[acceptance-cases:([A-Z0-9,-]+)\]", acceptance)
    clean = re.sub(r"\s*\[acceptance-(?:clause|cases):[^\]]+\]", "", acceptance)
    if clauses:
        if len(clauses) != len(groups):
            raise ValueError(f"{item}: malformed explicit acceptance contract")
        return [(clause, cases.split(","), clean) for clause, cases in zip(clauses, groups)]
    parts = [part.strip() for part in re.split(r";\s+|(?<=\.)\s+(?=[A-Z])", clean) if part.strip()]
    return [(f"{item}-{number:02d}", [f"{item}-CASE-{number:02d}"], part)
            for number, part in enumerate(parts, 1)]


def git(*args):
    process = subprocess.run(["git", *args], cwd=ROOT, stdout=subprocess.PIPE,
                             stderr=subprocess.PIPE, check=False)
    if process.returncode:
        raise ValueError(f"Git object unavailable: {' '.join(args)}: "
                         f"{process.stderr.decode(errors='replace').strip()}")
    return process.stdout


def gitlink():
    rows = git("ls-files", "--stage", "--", "java-tron").decode().splitlines()
    if len(rows) != 1:
        raise ValueError("java-tron must have one stage-0 gitlink")
    left, name = rows[0].split("\t", 1)
    mode, obj, stage = left.split()
    if (mode, obj, stage, name) != ("160000", PIN, "0", "java-tron"):
        raise ValueError("Java gitlink changed from the pinned oracle commit")


def subgit(*args):
    common = Path(git("rev-parse", "--git-common-dir").decode().strip())
    if not common.is_absolute():
        common = ROOT / common
    process = subprocess.run(["git", f"--git-dir={common / 'modules' / 'java-tron'}", *args],
                             cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=False)
    if process.returncode:
        raise ValueError("pinned Java Git objects unavailable: " +
                         process.stderr.decode(errors="replace").strip())
    return process.stdout


def pinned_entries():
    entries = []
    for record in subgit("ls-tree", "-rlz", PIN).split(b"\0"):
        if not record:
            continue
        meta, path_bytes = record.split(b"\t", 1)
        mode, kind, blob, size = meta.decode().split()
        path = path_bytes.decode()
        marker = "/" + path
        if kind != "blob" or not path.endswith((".java", ".proto")):
            continue
        if "/src/main/" not in marker and "/src/test/" not in marker:
            continue
        file_kind = "test" if "/src/test/" in marker else "proto" if path.endswith(".proto") else "source"
        entries.append({"git_blob": blob, "git_mode": mode, "kind": file_kind,
                        "path": "java-tron/" + path, "size": int(size)})
    return sorted(entries, key=lambda entry: entry["path"])


def semantic_terms(item, clause):
    words = {word for word in re.findall(r"[a-z][a-z0-9]+", clause.lower())
             if 2 < len(word) <= 24 and word not in STOP
             and not re.fullmatch(r"[0-9a-f]{8,}", word)}
    for part in item.split("-"):
        words.update(DOMAIN.get(part, ()))
    return sorted(words)


def classify(entry, terms):
    normalized = re.sub(r"[^a-z0-9]+", " ", entry["path"].lower())
    matched = [term for term in terms if term in normalized]
    return {
        "matched_terms": matched,
        "path": entry["path"],
        "reason": "domain-or-clause-term-match" if matched else "no-domain-or-clause-term-match",
        "status": "relevant" if matched else "excluded",
    }


def strip_java(text):
    clean = list(text)
    index = 0
    while index < len(text):
        if text.startswith("//", index):
            end = text.find("\n", index + 2)
            end = len(text) if end < 0 else end
            clean[index:end] = " " * (end - index)
            index = end
        elif text.startswith("/*", index):
            end = text.find("*/", index + 2)
            if end < 0:
                raise ValueError("unterminated Java block comment")
            end += 2
            for position in range(index, end):
                if clean[position] not in "\r\n":
                    clean[position] = " "
            index = end
        elif text.startswith('\"\"\"', index):
            end = text.find('\"\"\"', index + 3)
            if end < 0:
                raise ValueError("unterminated Java text block")
            end += 3
            for position in range(index, end):
                if clean[position] not in "\r\n":
                    clean[position] = " "
            index = end
        elif text[index] in "\"'":
            quote = text[index]
            end = index + 1
            while end < len(text):
                if text[end] == "\\":
                    end += 2
                    continue
                if text[end] == quote:
                    end += 1
                    break
                if text[end] in "\r\n":
                    raise ValueError("unterminated Java literal")
                end += 1
            else:
                raise ValueError("unterminated Java literal")
            clean[index:end] = " " * (end - index)
            index = end
        else:
            index += 1
    return "".join(clean)


def java_tokens(clean):
    return [(match.group(), match.start(), match.end())
            for match in re.finditer(r"[A-Za-z_$][\w$]*|\.\.\.|\S", clean)]


def matching(tokens, start, opening, closing, context):
    depth = 1
    for index in range(start + 1, len(tokens)):
        token = tokens[index][0]
        if token == opening:
            depth += 1
        elif token == closing:
            depth -= 1
            if not depth:
                return index
    raise ValueError(f"unbalanced Java {context}")


def annotation_end(tokens, start):
    index = start + 1
    if index >= len(tokens) or not re.match(r"[A-Za-z_$]", tokens[index][0]):
        raise ValueError("malformed Java annotation")
    name = tokens[index][0]
    index += 1
    while index + 1 < len(tokens) and tokens[index][0] == ".":
        name += "." + tokens[index + 1][0]
        index += 2
    if index < len(tokens) and tokens[index][0] == "(":
        index = matching(tokens, index, "(", ")", f"annotation @{name}") + 1
    return name, index


def annotated_methods(text):
    clean = strip_java(text)
    tokens = java_tokens(clean)
    methods = []
    index = 0
    while index < len(tokens):
        if tokens[index][0] != "@":
            index += 1
            continue
        annotation_start = index
        names = []
        cursor = index
        while cursor < len(tokens) and tokens[cursor][0] == "@":
            name, cursor = annotation_end(tokens, cursor)
            names.append(name)
        if not any(name in {"Test", "org.junit.Test"} for name in names):
            index = cursor
            continue
        annotations = clean[tokens[annotation_start][1]:tokens[cursor - 1][2]]
        parameter_open = None
        while cursor < len(tokens) and tokens[cursor][0] not in {"{", "}", ";", "="}:
            if tokens[cursor][0] == "@":
                _, cursor = annotation_end(tokens, cursor)
                continue
            if tokens[cursor][0] == "(" and cursor and re.match(r"[A-Za-z_$]", tokens[cursor - 1][0]):
                parameter_open = cursor
                break
            cursor += 1
        if parameter_open is None:
            raise ValueError("malformed Java @Test declaration")
        method_name = tokens[parameter_open - 1][0]
        parameter_close = matching(tokens, parameter_open, "(", ")", method_name)
        cursor = parameter_close + 1
        while cursor < len(tokens) and tokens[cursor][0] not in {"{", "}", ";", "="}:
            cursor += 1
        if cursor >= len(tokens) or tokens[cursor][0] != "{":
            raise ValueError(f"malformed Java test method {method_name}")
        body_close = matching(tokens, cursor, "{", "}", method_name)
        body = clean[tokens[cursor][2]:tokens[body_close][1]]
        methods.append((method_name, annotations, body))
        index = body_close + 1
    return clean, methods


def quality_audit(test_entries):
    findings = []
    method_count = 0
    method_digests = {}
    for entry in test_entries:
        source = subgit("cat-file", "blob", entry["git_blob"]).decode("utf-8")
        clean, methods = annotated_methods(source)
        method_count += len(methods)
        source_sha = hashlib.sha256(source.encode()).hexdigest()
        class_ignored = bool(re.search(r"@(?:org\.junit\.)?(?:Ignore|Disabled)\b[^\n]*\s*(?:public\s+)?(?:abstract\s+)?class\b", clean))
        if not methods:
            findings.append((entry["path"], "<class>", "empty-test-class"))
            method_digests[(entry["path"], "<class>")] = source_sha
            continue
        for name, annotations, body in methods:
            method_digests[(entry["path"], name)] = hashlib.sha256(body.encode()).hexdigest()
            if class_ignored or re.search(r"@(?:org\.junit\.)?(?:Ignore|Disabled)\b", annotations):
                kind = "ignored-test"
            elif not re.search(r"[A-Za-z_$]", body):
                kind = "empty-test"
            elif not (re.search(r"\b(?:assert\w*|fail)\s*\(", body)
                      or re.search(r"\bverify\s*\(", body)
                      or re.search(r"expected\s*=", annotations)
                      or re.search(r"assertThrows|ExpectedException", body)):
                kind = "weak-test"
            else:
                continue
            findings.append((entry["path"], name, kind))
    return method_count, findings, method_digests


def validate_fixture(finding, requirement, case, entry_by_path, method_digests=None):
    fixture_path = requirement.get("fixture_path")
    if case.get("fixture_path") != fixture_path or case.get("fixture_sha256") != requirement.get("fixture_sha256"):
        raise ValueError(f"{finding['requirement_id']}: catalog fixture binding mismatch")
    if not isinstance(fixture_path, str) or not fixture_path.startswith("fixtures/java-tests/strengthening/"):
        raise ValueError(f"{finding['requirement_id']}: invalid fixture path")
    raw = (ROOT / fixture_path).read_bytes()
    if hashlib.sha256(raw).hexdigest() != requirement["fixture_sha256"]:
        raise ValueError(f"{finding['requirement_id']}: fixture hash mismatch")
    fixture = json.loads(raw, object_pairs_hook=unique)
    verify_digest(fixture, "fixture_digest")
    entry = entry_by_path[finding["path"]]
    source = fixture.get("source")
    if not isinstance(source, dict) or not isinstance(source.get("method_digest"), str) or not re.fullmatch(r"[0-9a-f]{64}", source["method_digest"]):
        raise ValueError(f"{finding['requirement_id']}: invalid fixture method digest")
    expected_source = {
        "git_blob": entry["git_blob"], "git_mode": entry["git_mode"],
        "method_digest": source["method_digest"] if method_digests is None else method_digests[(finding["path"], finding["test"])],
        "path": finding["path"], "size": entry["size"], "test_method": finding["test"],
    }
    expected_identity = {
        "case_id": requirement["required_case_id"], "clause_id": "ORCL-003-03-STRENGTHENING",
        "fixture_id": finding["requirement_id"], "item_id": "ORCL-003",
        "java_commit": PIN, "quality": finding["kind"], "schema": "java-test-strengthening-fixture/v1",
        "source": expected_source,
    }
    for key, value in expected_identity.items():
        if fixture.get(key) != value:
            raise ValueError(f"{finding['requirement_id']}: fixture {key} mismatch")
    context = fixture.get("input_context")
    assertion = fixture.get("expected_observable_assertion")
    if not isinstance(context, dict) or set(context) != {"invocation", "preconditions", "seed"}:
        raise ValueError(f"{finding['requirement_id']}: incomplete deterministic input context")
    if not all(isinstance(context[key], str) and context[key] for key in context):
        raise ValueError(f"{finding['requirement_id']}: empty deterministic input context")
    if not isinstance(assertion, dict) or set(assertion) != {"expected", "observable", "operator"}:
        raise ValueError(f"{finding['requirement_id']}: incomplete observable assertion")
    if assertion.get("operator") not in {"equals", "byte-equals", "throws", "state-equals"}:
        raise ValueError(f"{finding['requirement_id']}: unsupported assertion operator")
    if not all(isinstance(assertion[key], str) and assertion[key] for key in assertion):
        raise ValueError(f"{finding['requirement_id']}: empty observable assertion")
    failure = fixture.get("failure_condition")
    if not isinstance(failure, str) or not failure:
        raise ValueError(f"{finding['requirement_id']}: missing failure condition")


def main():
    isolated_replay = sys.argv[1:] == ["--isolated-replay"]
    if sys.argv[1:] and not isolated_replay:
        raise ValueError("usage: map.py [--isolated-replay]")
    semantic_regression()
    surface = load("fixtures/java-tests/pinned-java-surface-v1.json")
    audit = load("fixtures/java-tests/weak-test-audit-v1.json")
    catalog = load("fixtures/java-tests/oracle-case-catalog-v1.json")
    coverage = load("planning/evidence/oracle-coverage/coverage-map-v1.json")
    for obj, field, schema in (
        (surface, "surface_digest", "java-test-surface/v1"),
        (audit, "audit_digest", "java-test-quality-audit/v1"),
        (catalog, "catalog_digest", "oracle-case-catalog/v1"),
        (coverage, "coverage_digest", "oracle-coverage-map/v2"),
    ):
        if obj.get("schema") != schema or obj.get("java_commit") != PIN:
            raise ValueError(f"{schema}: identity mismatch")
        verify_digest(obj, field)
    if not isolated_replay:
        gitlink()
    entries = surface.get("entries")
    if (not isinstance(entries, list) or len(entries) != 1385
            or (not isolated_replay and entries != pinned_entries())):
        raise ValueError("pinned Java path/blob/mode/size surface is incomplete or differs from Git tree")
    entry_by_path = {entry["path"]: entry for entry in entries}
    if len(entry_by_path) != len(entries):
        raise ValueError("duplicate pinned Java entry")
    checklist = (ROOT / "planning/MIGRATION_CHECKLIST.md").read_text(encoding="utf-8")
    checklist_digest, clause_inventory = checklist_semantics(checklist)
    if coverage.get("checklist_semantic_digest") != checklist_digest:
        raise ValueError("checklist semantics changed; regenerate coverage before acceptance")
    if coverage.get("checklist_clause_inventory") != clause_inventory:
        raise ValueError("checklist clause inventory changed; regenerate coverage before acceptance")
    if (coverage.get("surface_digest"), coverage.get("audit_digest"), coverage.get("case_catalog_digest")) != (
            surface["surface_digest"], audit["audit_digest"], catalog["catalog_digest"]):
        raise ValueError("coverage input digest mismatch")
    expected_contracts = [(row["id"], clause_id, cases, text)
                          for row in checklist_rows(checklist)
                          for clause_id, cases, text in contracts(row["id"], row["acceptance"])]
    mapped = coverage.get("clauses")
    if not isinstance(mapped, list) or [(m.get("item_id"), m.get("clause_id"), m.get("case_ids"), m.get("clause")) for m in mapped] != expected_contracts:
        raise ValueError("unmapped, duplicated, reordered, or stale checklist acceptance clause")
    cases = catalog.get("cases")
    if not isinstance(cases, list):
        raise ValueError("case catalog is not a list")
    case_by_id = {case.get("case_id"): case for case in cases}
    if None in case_by_id or len(case_by_id) != len(cases):
        raise ValueError("case catalog IDs are missing or duplicated")
    referenced_non_strengthening = set()
    all_paths = [entry["path"] for entry in entries]
    for mapping in mapped:
        clause_id = mapping["clause_id"]
        terms = semantic_terms(mapping["item_id"], mapping["clause"])
        if mapping.get("classification_rule") != {"rule": "any-domain-or-clause-term/v1", "terms": terms}:
            raise ValueError(f"{clause_id}: domain rule mismatch")
        expected_records = [classify(entry, terms) for entry in entries]
        expected_partition = {
            "excluded_paths": [record["path"] for record in expected_records if record["status"] == "excluded"],
            "exclusion_reason": "no-domain-or-clause-term-match",
            "relevance_reason": "domain-or-clause-term-match; value lists every matched deterministic term",
            "relevant_entries": {record["path"]: record["matched_terms"] for record in expected_records if record["status"] == "relevant"},
        }
        partition = mapping.get("entry_partition")
        if partition != expected_partition:
            raise ValueError(f"{clause_id}: incomplete or incorrect entry partition")
        relevant = set(partition["relevant_entries"])
        excluded = set(partition["excluded_paths"])
        if relevant & excluded or relevant | excluded != set(all_paths) or len(relevant) + len(excluded) != len(all_paths):
            raise ValueError(f"{clause_id}: omitted or duplicated pinned entry")
        expected_sources = [entry["path"] for entry in entries if entry["path"] in relevant and entry["kind"] in {"source", "proto"}]
        expected_tests = [entry["path"] for entry in entries if entry["path"] in relevant and entry["kind"] == "test"]
        if mapping.get("java_source_paths") != expected_sources or mapping.get("java_test_paths") != expected_tests:
            raise ValueError(f"{clause_id}: path lists are not derived from every relevant classification")
        for case_id in mapping["case_ids"]:
            case = case_by_id.get(case_id)
            if not case or (case.get("item_id"), case.get("clause_id")) != (mapping["item_id"], clause_id) or case.get("kind") not in ALLOWED_CASE_KINDS:
                raise ValueError(f"{clause_id}: invalid catalog case {case_id}")
            referenced_non_strengthening.add(case_id)
    orphaned_non_strengthening = sorted(
        case_id for case_id, case in case_by_id.items()
        if case.get("item_id") == "ORCL-003" and case.get("kind") != "strengthening"
        and case_id not in referenced_non_strengthening)
    if orphaned_non_strengthening:
        raise ValueError(f"ORCL-003: unreferenced non-strengthening catalog cases: {orphaned_non_strengthening}")
    if isolated_replay:
        observed_count = audit.get("method_count")
        observed_findings = [(finding.get("path"), finding.get("test"), finding.get("kind"))
                             for finding in audit.get("findings") or []]
        method_digests = None
    else:
        observed_count, observed_findings, method_digests = quality_audit(
            [entry for entry in entries if entry["kind"] == "test"])
    declared_findings = audit.get("findings")
    requirements = audit.get("requirements")
    declared_tuples = [(finding.get("path"), finding.get("test"), finding.get("kind"))
                       for finding in declared_findings or []]
    if audit.get("method_count") != observed_count or declared_tuples != observed_findings:
        raise ValueError("quality audit differs from pinned test code")
    if (not isinstance(requirements, list) or len(requirements) != len(declared_findings)
            or len(set(declared_tuples)) != len(declared_tuples)
            or len({finding.get("requirement_id") for finding in declared_findings}) != len(declared_findings)
            or len({requirement.get("requirement_id") for requirement in requirements}) != len(requirements)
            or len({requirement.get("required_case_id") for requirement in requirements}) != len(requirements)
            or len({requirement.get("fixture_path") for requirement in requirements}) != len(requirements)):
        raise ValueError("quality findings, requirements, and fixtures are not unique one-to-one records")
    for finding, requirement in zip(declared_findings, requirements):
        if finding.get("reason") != QUALITY_REASON.get(finding.get("kind")):
            raise ValueError("quality finding reason mismatch")
        expected_core = {
            "quality": finding["kind"], "required_case_id": finding["requirement_id"] + "-FIXTURE",
            "requirement": "Execute the bound deterministic fixture and require its explicit observable assertion before relying on this pinned Java test as parity evidence.",
            "requirement_id": finding["requirement_id"], "source_test": finding["test"],
            "source_test_path": finding["path"],
        }
        if any(requirement.get(key) != value for key, value in expected_core.items()):
            raise ValueError(f"{finding['requirement_id']}: strengthening metadata mismatch")
        case = case_by_id.get(requirement["required_case_id"])
        if not case or (case.get("item_id"), case.get("clause_id"), case.get("kind")) != (
                "ORCL-003", "ORCL-003-03-STRENGTHENING", "strengthening"):
            raise ValueError(f"{finding['requirement_id']}: invalid strengthening case")
        validate_fixture(finding, requirement, case, entry_by_path, method_digests)
    fixture_paths = sorted(str(path.relative_to(ROOT)) for path in (ROOT / "fixtures/java-tests/strengthening").glob("*.json"))
    if fixture_paths != sorted(requirement["fixture_path"] for requirement in requirements):
        raise ValueError("orphaned or missing strengthening fixture")
    contract = next(contracts(row["id"], row["acceptance"]) for row in checklist_rows(checklist)
                    if row["id"] == "ORCL-003")
    card = {"expected": len(contract), "executed": len(contract), "passed": len(contract),
            "failed": 0, "skipped": 0, "acceptance_clauses": len(contract),
            "oracle_cases": sum(len(case_ids) for _, case_ids, _ in contract)}
    print(json.dumps({"result": "passed", "cardinality": card}, sort_keys=True, separators=(",", ":")))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, UnicodeError, json.JSONDecodeError) as error:
        print(f"oracle-coverage: error: {error}", file=sys.stderr)
        raise SystemExit(1)
