#!/usr/bin/env python3
"""Closed JSON Schema subset used only by the ORCL-002 published schemas."""
from __future__ import annotations

import math
import re
from typing import Any


class SchemaContractError(ValueError):
    pass


_ALLOWED = frozenset({
    "$schema", "$id", "$defs", "title", "$ref", "type", "additionalProperties",
    "required", "properties", "allOf", "if", "then", "const", "enum", "pattern",
    "minItems", "items", "propertyNames", "oneOf", "minimum", "maximum", "prefixItems",
})


def _json_number(value: Any) -> bool:
    return type(value) in {int, float} and (type(value) is int or math.isfinite(value))


def _type_matches(value: Any, expected: str) -> bool:
    return {
        "null": value is None,
        "boolean": type(value) is bool,
        "integer": type(value) is int,
        "number": _json_number(value),
        "string": isinstance(value, str),
        "array": isinstance(value, list),
        "object": isinstance(value, dict),
    }.get(expected, False)


class ClosedSchemaValidator:
    """Evaluate exactly the keyword vocabulary present in the two ORCL-002 schemas."""

    def __init__(self, schema: dict[str, Any]) -> None:
        if not isinstance(schema, dict):
            raise SchemaContractError("schema root must be an object")
        self.schema = schema
        self._check_schema(schema)

    def is_valid(self, instance: Any) -> bool:
        return self._valid(instance, self.schema)

    def _check_schema(self, schema: Any) -> None:
        if not isinstance(schema, dict):
            raise SchemaContractError("every schema node must be an object")
        unsupported = set(schema) - _ALLOWED
        if unsupported:
            raise SchemaContractError(f"unsupported schema keyword(s): {sorted(unsupported)}")
        for name in ("properties", "$defs"):
            if name in schema:
                if not isinstance(schema[name], dict):
                    raise SchemaContractError(f"{name} must be an object")
                for child in schema[name].values():
                    self._check_schema(child)
        for name in ("allOf", "oneOf", "prefixItems"):
            if name in schema:
                if not isinstance(schema[name], list):
                    raise SchemaContractError(f"{name} must be an array")
                for child in schema[name]:
                    self._check_schema(child)
        for name in ("if", "then", "items", "propertyNames"):
            if name in schema:
                self._check_schema(schema[name])
        additional = schema.get("additionalProperties")
        if isinstance(additional, dict):
            self._check_schema(additional)
        elif additional is not None and type(additional) is not bool:
            raise SchemaContractError("additionalProperties must be boolean or schema")
        reference = schema.get("$ref")
        if reference is not None:
            self._resolve(reference)

    def _resolve(self, reference: Any) -> dict[str, Any]:
        if not isinstance(reference, str) or not reference.startswith("#/"):
            raise SchemaContractError("only local JSON Pointer references are supported")
        node: Any = self.schema
        for raw in reference[2:].split("/"):
            token = raw.replace("~1", "/").replace("~0", "~")
            if not isinstance(node, dict) or token not in node:
                raise SchemaContractError(f"unresolved local reference: {reference}")
            node = node[token]
        if not isinstance(node, dict):
            raise SchemaContractError(f"reference does not name a schema: {reference}")
        return node

    def _valid(self, value: Any, schema: dict[str, Any]) -> bool:
        if "$ref" in schema and not self._valid(value, self._resolve(schema["$ref"])):
            return False
        if "type" in schema and (not isinstance(schema["type"], str) or not _type_matches(value, schema["type"])):
            return False
        if "const" in schema and (type(value) is not type(schema["const"]) or value != schema["const"]):
            return False
        if "enum" in schema and not any(type(value) is type(candidate) and value == candidate for candidate in schema["enum"]):
            return False
        if "pattern" in schema and isinstance(value, str) and re.search(schema["pattern"], value) is None:
            return False
        if "minimum" in schema and (not _json_number(value) or value < schema["minimum"]):
            return False
        if "maximum" in schema and (not _json_number(value) or value > schema["maximum"]):
            return False
        if "required" in schema:
            if not isinstance(value, dict) or not all(name in value for name in schema["required"]):
                return False
        if isinstance(value, dict):
            properties = schema.get("properties", {})
            if any(name in value and not self._valid(value[name], child) for name, child in properties.items()):
                return False
            if "propertyNames" in schema and any(not self._valid(name, schema["propertyNames"]) for name in value):
                return False
            extras = set(value) - set(properties)
            additional = schema.get("additionalProperties", True)
            if additional is False and extras:
                return False
            if isinstance(additional, dict) and any(not self._valid(value[name], additional) for name in extras):
                return False
        if isinstance(value, list):
            if "minItems" in schema and len(value) < schema["minItems"]:
                return False
            prefix = schema.get("prefixItems", [])
            if any(not self._valid(item, prefix[index]) for index, item in enumerate(value[:len(prefix)])):
                return False
            if "items" in schema and any(not self._valid(item, schema["items"]) for item in value[len(prefix):]):
                return False
        if "allOf" in schema and not all(self._valid(value, child) for child in schema["allOf"]):
            return False
        if "oneOf" in schema and sum(self._valid(value, child) for child in schema["oneOf"]) != 1:
            return False
        if "if" in schema and self._valid(value, schema["if"]) and "then" in schema and not self._valid(value, schema["then"]):
            return False
        return True
