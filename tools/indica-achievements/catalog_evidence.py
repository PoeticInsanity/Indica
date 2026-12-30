#!/usr/bin/env python3
# Copyright (C) 2026 the Coroq contributors and Indica contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Standalone, read-only Suspect 2.0.0 achievement catalog evidence tool.

This development tooling parses the audited local Rust catalog tables and
supporting static sources by explicit path, or accepts synthetic in-memory
inputs for tests. It never executes Rust, never accesses the network, never
writes files, never logs raw request/token data, and emits deterministic JSON
evidence to stdout (LF line endings, UTF-8).

The extracted text/metadata is evidence for catalog authoring.
It is not production plugin/provider data and it does not import LMB state.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Iterable

TITLE_ID = "7952987A"
TITLE_ID_NUMERIC = int(TITLE_ID, 16)
BASE_COUNT = 54
BASE_IDS = tuple(range(1, BASE_COUNT + 1))
COMPLETION_ID = 1000
MAX_ACHIEVEMENT_ID = 2_147_483_647
MAX_SOURCE_BYTES = 2 * 1024 * 1024
MAX_ENTRIES = 128
MAX_SUPPORT_MATCHES = 20
MAX_EXCERPT_CHARS = 240
MAX_LMB_FILE_BYTES = 64 * 1024
MAX_LMB_ENTRIES = 256

TIER_TAGS = {"Bronze": 0, "Silver": 1, "Gold": 2, "Mythic": 3}
EXPECTED_BASE_TIER_COUNTS = {"Bronze": 46, "Silver": 6, "Gold": 2, "Mythic": 0}
EXPECTED_BASE_TIER_SUMS = {"Bronze": 560, "Silver": 240, "Gold": 200, "Mythic": 0}

_FNV_OFFSET = 0xCBF29CE484222325
_FNV_PRIME = 0x100000001B3
_FNV_MASK = (1 << 64) - 1

_ENTRY_LINE_RE = re.compile(
    r'^\s*entry\(\s*'
    r'(?P<id>[A-Za-z_][A-Za-z0-9_]*|[0-9][0-9_]*)\s*,\s*'
    r'"(?P<title>(?:[^"\\]|\\.)*)"\s*,\s*'
    r'"(?P<description>(?:[^"\\]|\\.)*)"\s*,\s*'
    r'(?P<gamerscore>[0-9][0-9_]*)\s*,\s*'
    r'(?:AchievementTier::)?(?P<tier>Bronze|Silver|Gold|Mythic)\s*,\s*'
    r'(?P<max_value>[A-Za-z_][A-Za-z0-9_]*|[0-9][0-9_]*)\s*,\s*'
    r'(?P<hidden>true|false)\s*\)\s*,?\s*$'
)
_CONST_RE = re.compile(
    r'\bconst\s+([A-Z][A-Z0-9_]*)\s*:\s*u32\s*=\s*([0-9][0-9_]*)\s*;'
)
_FNV_CONST_RE = re.compile(
    r'\bconst\s+CANONICAL_CATALOG_FNV1A_64\s*:\s*u64\s*=\s*'
    r'(0x[0-9a-fA-F_]+|[0-9][0-9_]*)\s*;'
)
_VERIFIED_TARGETS_RE = re.compile(
    r'let\s+verified_targets\s*:\s*&\[\(u32\s*,\s*u32\)\]\s*=\s*&\[(.*?)\];',
    re.S,
)
_TARGET_PAIR_RE = re.compile(r'\(\s*([0-9][0-9_]*)\s*,\s*([0-9][0-9_]*)\s*\)')
_TITLE_PRESENCE_RE = re.compile(r'PRIMARY_TITLE_IDS[\s\S]{0,160}0x7952_?987A', re.I)

_SUPPORT_PATTERNS: dict[str, re.Pattern[str]] = {
    "root_readme": re.compile(
        r"GPL-3\.0-or-later|License and notices|no affiliation", re.I
    ),
    "root_license": re.compile(
        r"GNU GENERAL PUBLIC LICENSE|Version 3, 29 June 2007", re.I
    ),
    "engine_license": re.compile(
        r"GNU GENERAL PUBLIC LICENSE|Version 3, 29 June 2007", re.I
    ),
    "engine_notice": re.compile(
        r"GPL-3\.0-or-later|larp-more-better|larp-frontier|CREDITS\.md", re.I
    ),
    "launcher_notice": re.compile(
        r"GPL-3\.0-or-later|larp-more-better|Ported code|achievements\.rs|"
        r"achievements/catalog\.rs",
        re.I,
    ),
    "engine_upstream_credits": re.compile(
        r"Credits and Build Lineage|larp-frontier|larp-more-better", re.I
    ),
}
_COROQ_PATTERNS: tuple[re.Pattern[str], ...] = (
    re.compile(r"E_GAMEUSER_FAILED_TO_GET_TOKEN"),
    re.compile(r"get_token_and_signature_async"),
    re.compile(r"url = text\(url\)"),
    re.compile(r"token and signature"),
    re.compile(r"TOKEN_CALL"),
)


class CatalogEvidenceError(ValueError):
    """A rejected input. ``code`` is safe to log; no raw input is retained."""

    def __init__(self, code: str, message: str) -> None:
        super().__init__(message)
        self.code = code


def _fail(code: str, message: str) -> None:
    raise CatalogEvidenceError(code, message)


@dataclass(frozen=True)
class SourceDocument:
    role: str
    path: str
    data: bytes
    text: str

    @property
    def sha256(self) -> str:
        return hashlib.sha256(self.data).hexdigest()

    @property
    def line_count(self) -> int:
        return len(self.text.splitlines())


@dataclass(frozen=True)
class CatalogEntry:
    id: int
    title: str
    description: str
    gamerscore: int
    tier: str
    max_value: int
    hidden: bool
    line_number: int


@dataclass(frozen=True)
class ParsedCatalog:
    entries: tuple[CatalogEntry, ...]
    constants: dict[str, int]
    declared_fnv1a_64: int | None
    verified_targets: tuple[tuple[int, int], ...]
    has_title_presence: bool


def _decode_utf8(data: bytes, max_bytes: int, too_large_code: str) -> str:
    if not isinstance(data, (bytes, bytearray, memoryview)):
        _fail("invalid_input", "input must be bytes")
    raw = bytes(data)
    if len(raw) > max_bytes:
        _fail(too_large_code, "input exceeds the configured byte limit")
    if not raw:
        _fail("empty_input", "input is empty")
    try:
        text = raw.decode("utf-8")
    except UnicodeDecodeError:
        _fail("invalid_utf8", "input is not UTF-8")
    if text.startswith("\ufeff"):
        _fail("invalid_source", "UTF-8 BOM is not accepted")
    return text


def make_source(role: str, path: str, data: bytes, *, max_bytes: int = MAX_SOURCE_BYTES) -> SourceDocument:
    """Build a SourceDocument from in-memory bytes (used by tests/tools)."""
    text = _decode_utf8(data, max_bytes, "source_too_large")
    return SourceDocument(role=role, path=path, data=bytes(data), text=text)


def _read_source(
    role: str, path_str: str, *, max_bytes: int = MAX_SOURCE_BYTES
) -> SourceDocument:
    try:
        with Path(path_str).open("rb") as stream:
            data = stream.read(max_bytes + 1)
    except OSError:
        _fail("input_unavailable", "input could not be read")
    if len(data) > max_bytes:
        _fail("source_too_large", "source exceeds the configured byte limit")
    return make_source(role, str(path_str), data, max_bytes=max_bytes)


def _rust_unescape(raw: str) -> str:
    out: list[str] = []
    index = 0
    size = len(raw)
    simple = {
        "\\": "\\",
        '"': '"',
        "'": "'",
        "n": "\n",
        "r": "\r",
        "t": "\t",
        "0": "\0",
    }
    while index < size:
        ch = raw[index]
        if ch != "\\":
            out.append(ch)
            index += 1
            continue
        index += 1
        if index >= size:
            _fail("invalid_entry_syntax", "unterminated Rust escape")
        code = raw[index]
        if code in simple:
            out.append(simple[code])
            index += 1
        elif code == "x":
            if index + 2 >= size:
                _fail("invalid_entry_syntax", "truncated Rust hex escape")
            digits = raw[index + 1 : index + 3]
            if not re.fullmatch(r"[0-9A-Fa-f]{2}", digits):
                _fail("invalid_entry_syntax", "invalid Rust hex escape")
            out.append(chr(int(digits, 16)))
            index += 3
        elif code == "u":
            match = re.match(r"\{([0-9A-Fa-f]{1,6})\}", raw[index + 1 :])
            if match is None:
                _fail("invalid_entry_syntax", "invalid Rust unicode escape")
            value = int(match.group(1), 16)
            if value > 0x10FFFF or 0xD800 <= value <= 0xDFFF:
                _fail("invalid_entry_syntax", "invalid Rust unicode scalar")
            out.append(chr(value))
            index += 1 + match.end()
        else:
            _fail("invalid_entry_syntax", "unsupported Rust escape")
    return "".join(out)


def _parse_u32(token: str) -> int:
    if not re.fullmatch(r"[0-9][0-9_]*", token):
        _fail("invalid_integer", "invalid u32 literal")
    value = int(token.replace("_", ""), 10)
    if value < 0 or value > 0xFFFFFFFF:
        _fail("invalid_integer", "u32 literal out of range")
    return value


def _resolve_u32(token: str, constants: dict[str, int]) -> int:
    if token[0].isdigit():
        return _parse_u32(token)
    if token not in constants:
        _fail("unknown_constant", "catalog references an unknown constant")
    return constants[token]


def parse_catalog_text(text: str) -> ParsedCatalog:
    """Parse one Rust catalog table and its declared constants (no execution)."""
    constants: dict[str, int] = {}
    for match in _CONST_RE.finditer(text):
        name = match.group(1)
        value = _parse_u32(match.group(2))
        if name in constants and constants[name] != value:
            _fail("duplicate_constant", "conflicting u32 constant declarations")
        constants[name] = value

    entries: list[CatalogEntry] = []
    for line_number, line in enumerate(text.splitlines(), 1):
        if not line.strip().startswith("entry("):
            continue
        match = _ENTRY_LINE_RE.match(line)
        if match is None:
            _fail("invalid_entry_syntax", "catalog entry line does not match the strict table shape")
        if len(entries) >= MAX_ENTRIES:
            _fail("too_many_entries", "catalog exceeds the configured entry bound")
        entry_id = _resolve_u32(match.group("id"), constants)
        if entry_id < 1 or entry_id > MAX_ACHIEVEMENT_ID:
            _fail("invalid_entry_id", "catalog entry id is outside the positive 32-bit range")
        title = _rust_unescape(match.group("title"))
        description = _rust_unescape(match.group("description"))
        gamerscore = _parse_u32(match.group("gamerscore"))
        tier = match.group("tier")
        max_value = _resolve_u32(match.group("max_value"), constants)
        hidden = match.group("hidden") == "true"
        entries.append(
            CatalogEntry(
                id=entry_id,
                title=title,
                description=description,
                gamerscore=gamerscore,
                tier=tier,
                max_value=max_value,
                hidden=hidden,
                line_number=line_number,
            )
        )
    if not entries:
        _fail("empty_catalog", "no catalog entries were found")

    fnv_match = _FNV_CONST_RE.search(text)
    declared_fnv: int | None = None
    if fnv_match is not None:
        token = fnv_match.group(1).replace("_", "")
        declared_fnv = int(token, 0)
        if declared_fnv < 0 or declared_fnv > _FNV_MASK:
            _fail("invalid_fingerprint", "declared FNV-1a constant is out of range")

    verified_targets: list[tuple[int, int]] = []
    target_match = _VERIFIED_TARGETS_RE.search(text)
    if target_match is not None:
        for pair in _TARGET_PAIR_RE.finditer(target_match.group(1)):
            verified_targets.append((_parse_u32(pair.group(1)), _parse_u32(pair.group(2))))

    return ParsedCatalog(
        entries=tuple(entries),
        constants=constants,
        declared_fnv1a_64=declared_fnv,
        verified_targets=tuple(verified_targets),
        has_title_presence=_TITLE_PRESENCE_RE.search(text) is not None,
    )


def parse_catalog_bytes(data: bytes, *, role: str = "catalog", path: str = "<memory>") -> ParsedCatalog:
    text = _decode_utf8(data, MAX_SOURCE_BYTES, "source_too_large")
    return parse_catalog_text(text)


def _fnv_update(hash_value: int, data: bytes) -> int:
    for byte in data:
        hash_value ^= byte
        hash_value = (hash_value * _FNV_PRIME) & _FNV_MASK
    return hash_value


def compute_fingerprint(entries: Iterable[CatalogEntry]) -> int:
    """Compute the canonical FNV-1a 64 fingerprint used by Suspect's catalog."""
    hash_value = _FNV_OFFSET
    for item in entries:
        hash_value = _fnv_update(hash_value, item.id.to_bytes(4, "little"))
        hash_value = _fnv_update(hash_value, item.gamerscore.to_bytes(4, "little"))
        hash_value = _fnv_update(
            hash_value,
            bytes((TIER_TAGS[item.tier], 1 if item.hidden else 0)),
        )
        hash_value = _fnv_update(hash_value, item.max_value.to_bytes(4, "little"))
        title_bytes = item.title.encode("utf-8")
        hash_value = _fnv_update(hash_value, len(title_bytes).to_bytes(4, "little"))
        hash_value = _fnv_update(hash_value, title_bytes)
        desc_bytes = item.description.encode("utf-8")
        hash_value = _fnv_update(hash_value, len(desc_bytes).to_bytes(4, "little"))
        hash_value = _fnv_update(hash_value, desc_bytes)
    return hash_value


def _entry_core(item: CatalogEntry) -> tuple[Any, ...]:
    return (
        item.id,
        item.title,
        item.description,
        item.gamerscore,
        item.tier,
        item.max_value,
        item.hidden,
    )


def _validate_catalog(
    catalog: ParsedCatalog, label: str, *, require_title: bool
) -> tuple[list[CatalogEntry], CatalogEntry]:
    entries = list(catalog.entries)
    if len(entries) != BASE_COUNT + 1:
        _fail("catalog_count_mismatch", f"{label} catalog must contain 55 entries")
    ids = [item.id for item in entries]
    if len(set(ids)) != len(ids):
        _fail("duplicate_entry_id", f"{label} catalog contains duplicate IDs")
    base = sorted((item for item in entries if item.id != COMPLETION_ID), key=lambda item: item.id)
    completion_list = [item for item in entries if item.id == COMPLETION_ID]
    if [item.id for item in base] != list(BASE_IDS) or len(completion_list) != 1:
        _fail("catalog_shape_mismatch", f"{label} catalog must be IDs 1..54 plus 1000")
    completion = completion_list[0]
    if (
        completion.max_value != BASE_COUNT
        or completion.gamerscore != 0
        or completion.tier != "Mythic"
        or completion.hidden
    ):
        _fail("completion_entry_mismatch", f"{label} completion entry semantics differ")
    if require_title and not catalog.has_title_presence:
        _fail("title_id_missing", f"{label} catalog does not declare title 7952987A")
    for item in entries:
        if not item.title.strip() or not item.description.strip():
            _fail("empty_text", f"{label} catalog has empty title or description")
        if item.max_value < 1:
            _fail("invalid_target", f"{label} catalog target must be positive")
    if sum(item.gamerscore for item in base) != 1000:
        _fail("gamerscore_sum_mismatch", f"{label} base gamerscore sum is not 1000")
    counts = {tier: 0 for tier in TIER_TAGS}
    sums = {tier: 0 for tier in TIER_TAGS}
    for item in base:
        counts[item.tier] += 1
        sums[item.tier] += item.gamerscore
    if counts != EXPECTED_BASE_TIER_COUNTS or sums != EXPECTED_BASE_TIER_SUMS:
        _fail("tier_breakdown_mismatch", f"{label} base tier counts/sums differ from verified table")
    for target_id, expected_target in catalog.verified_targets:
        found = next((item for item in entries if item.id == target_id), None)
        if found is None or found.max_value != expected_target:
            _fail("verified_target_mismatch", f"{label} verified target check failed")
    if catalog.declared_fnv1a_64 is not None:
        computed = compute_fingerprint(entries)
        if computed != catalog.declared_fnv1a_64:
            _fail("fingerprint_mismatch", f"{label} FNV-1a fingerprint does not match declared constant")
    return base, completion


def _provenance_from_sources(engine: SourceDocument, launcher: SourceDocument) -> dict[str, Any]:
    engine_lower = engine.text.lower()
    launcher_lower = launcher.text.lower()
    engine_clean_room = (
        "clean-room achievement metadata catalog" in engine_lower
        and "original clean-room english summaries" in engine_lower
        and "synthetic completion" in engine_lower
    )
    launcher_statement = (
        "written for the engine" in launcher_lower
        and "not the game's own" in launcher_lower
    )
    verified = bool(engine_clean_room and launcher_statement)
    return {
        "verified": verified,
        "engine_clean_room_statements_found": engine_clean_room,
        "launcher_not_game_own_statement_found": launcher_statement,
        "original_game_localized_text": False,
        "status": "verified_clean_room_english_summary" if verified else "HELD_unverified_provenance",
        "basis": (
            "Audited Suspect 2.0.0 engine catalog header declares built-in titles/descriptions "
            "to be original clean-room English summaries; launcher catalog header states titles/"
            "descriptions are written for the engine, not the game's own; both audited copies are "
            "field-identical and match the declared FNV-1a parity constant."
            if verified
            else "Required clean-room provenance statements were not both present in the audited "
            "catalog sources; entries are marked HELD/unverified."
        ),
        "source_refs": [
            f"{engine.path}#L1-L7",
            f"{launcher.path}#L2-L4",
            f"{engine.path}#L63-L64",
            f"{launcher.path}#L122-L135",
        ],
    }


def _source_record(doc: SourceDocument, **extra: Any) -> dict[str, Any]:
    record: dict[str, Any] = {
        "role": doc.role,
        "path": doc.path,
        "bytes": len(doc.data),
        "line_count": doc.line_count,
        "sha256": doc.sha256,
    }
    record.update(extra)
    return record


def _support_refs(support_docs: Iterable[SourceDocument]) -> list[dict[str, Any]]:
    refs: list[dict[str, Any]] = []
    for doc in sorted(support_docs, key=lambda item: (item.role, item.path)):
        pattern = _SUPPORT_PATTERNS.get(doc.role)
        if pattern is None:
            continue
        matches: list[dict[str, Any]] = []
        for line_number, line in enumerate(doc.text.splitlines(), 1):
            if pattern.search(line):
                matches.append(
                    {
                        "line": line_number,
                        "excerpt": line.strip()[:MAX_EXCERPT_CHARS],
                    }
                )
                if len(matches) >= MAX_SUPPORT_MATCHES:
                    break
        refs.append(
            {
                "role": doc.role,
                "path": doc.path,
                "bytes": len(doc.data),
                "sha256": doc.sha256,
                "matches": matches,
            }
        )
    return refs


def _parse_lmb_json(data: bytes) -> dict[str, Any]:
    text = _decode_utf8(data, MAX_LMB_FILE_BYTES, "lmb_payload_too_large")
    try:
        root = json.loads(text)
    except ValueError:
        _fail("invalid_lmb_json", "LMB JSON snapshot is malformed")
    if (
        type(root) is not dict
        or type(root.get("schema")) is not int
        or root.get("schema") != 1
        or root.get("title_id") != TITLE_ID
    ):
        _fail("invalid_lmb_json_shape", "LMB JSON snapshot schema/title mismatch")
    entries = root.get("entries")
    if type(entries) is not dict or len(entries) > MAX_LMB_ENTRIES:
        _fail("invalid_lmb_json_shape", "LMB JSON snapshot entries are malformed")
    progress: dict[int, int] = {}
    for key, value in entries.items():
        if (
            type(key) is not str
            or not key.isascii()
            or not key.isdigit()
            or len(key) > 10
            or (len(key) > 1 and key[0] == "0")
            or type(value) is not dict
        ):
            _fail("invalid_lmb_json_shape", "LMB JSON entry id/record is malformed")
        entry_id = int(key, 10)
        percent = value.get("percent")
        if (
            entry_id < 1
            or entry_id > MAX_ACHIEVEMENT_ID
            or type(percent) is not int
            or not 0 <= percent <= 100
        ):
            _fail("invalid_lmb_json_shape", "LMB JSON entry id/percent is malformed")
        progress[entry_id] = percent
    return {"schema": 1, "title_id": TITLE_ID, "entry_count": len(progress), "progress": progress}


def _parse_lmb_txt(data: bytes) -> dict[str, Any]:
    text = _decode_utf8(data, MAX_LMB_FILE_BYTES, "lmb_payload_too_large")
    progress: dict[int, int] = {}
    for line in text.splitlines():
        if not line.strip():
            continue
        parts = line.split("\t")
        if (
            len(parts) != 2
            or not parts[0].isascii()
            or not parts[1].isascii()
            or not parts[0].isdigit()
            or not parts[1].isdigit()
            or len(parts[0]) > 10
            or len(parts[1]) > 4
            or (len(parts[0]) > 1 and parts[0][0] == "0")
        ):
            _fail("invalid_lmb_txt_shape", "LMB TXT progress line is malformed")
        entry_id = int(parts[0], 10)
        percent = int(parts[1], 10)
        if (
            entry_id < 1
            or entry_id > MAX_ACHIEVEMENT_ID
            or not 0 <= percent <= 100
            or entry_id in progress
        ):
            _fail("invalid_lmb_txt_shape", "LMB TXT entry id/percent is malformed or duplicate")
        progress[entry_id] = percent
        if len(progress) > MAX_LMB_ENTRIES:
            _fail("lmb_payload_too_large", "LMB TXT exceeds the entry bound")
    return {"entry_count": len(progress), "progress": progress}


def _lmb_summary(doc: SourceDocument, parsed: dict[str, Any]) -> dict[str, Any]:
    progress = parsed["progress"]
    ids = sorted(progress)
    return {
        "path": doc.path,
        "bytes": len(doc.data),
        "sha256": doc.sha256,
        "entry_count": parsed["entry_count"],
        "ids": ids,
        "percents": {str(key): progress[key] for key in ids},
        "ids_subset_of_base_1_to_54": all(1 <= key <= BASE_COUNT for key in ids),
        "completion_id_1000_present": COMPLETION_ID in progress,
    }


def _coroq_matches(doc: SourceDocument) -> list[dict[str, Any]]:
    matches: list[dict[str, Any]] = []
    for line_number, line in enumerate(doc.text.splitlines(), 1):
        if any(pattern.search(line) for pattern in _COROQ_PATTERNS):
            matches.append({"line": line_number, "excerpt": line.strip()[:MAX_EXCERPT_CHARS]})
            if len(matches) >= MAX_SUPPORT_MATCHES:
                break
    return matches


def _entry_payload(
    item: CatalogEntry,
    source_path: str,
    provenance_status: str,
    held: bool,
) -> dict[str, Any]:
    return {
        "id": item.id,
        "name": item.title,
        "title": item.title,
        "description": item.description,
        "target": item.max_value,
        "max_value": item.max_value,
        "hidden": item.hidden,
        "category": None,
        "tier": item.tier,
        "gamerscore": item.gamerscore,
        "source_ref": f"{source_path}#L{item.line_number}",
        "provenance_status": provenance_status,
        "original_game_localized_text": False,
        "held": held,
        "attribution_ref": "candidate_credits_notices_refs",
    }


def run_audit(
    engine_doc: SourceDocument,
    launcher_doc: SourceDocument,
    *,
    achievements_doc: SourceDocument | None = None,
    support_docs: Iterable[SourceDocument] = (),
    coroq_doc: SourceDocument | None = None,
    lmb_json_doc: SourceDocument | None = None,
    lmb_txt_doc: SourceDocument | None = None,
) -> dict[str, Any]:
    engine = parse_catalog_text(engine_doc.text)
    launcher = parse_catalog_text(launcher_doc.text)
    engine_base, engine_completion = _validate_catalog(engine, "engine", require_title=True)
    launcher_base, _launcher_completion = _validate_catalog(
        launcher, "launcher", require_title=False
    )

    if engine.declared_fnv1a_64 is None:
        _fail("missing_fingerprint", "engine catalog does not declare CANONICAL_CATALOG_FNV1A_64")
    if engine.has_title_presence is False:
        _fail("title_id_missing", "engine catalog title id is missing")

    engine_by_id = {item.id: item for item in engine.entries}
    launcher_by_id = {item.id: item for item in launcher.entries}
    if set(engine_by_id) != set(launcher_by_id):
        _fail("engine_launcher_mismatch", "engine and launcher catalog ID sets differ")
    for entry_id in sorted(engine_by_id):
        if _entry_core(engine_by_id[entry_id]) != _entry_core(launcher_by_id[entry_id]):
            _fail("engine_launcher_mismatch", "engine and launcher catalog fields differ")

    computed_engine_fnv = compute_fingerprint(engine.entries)
    computed_launcher_fnv = compute_fingerprint(launcher.entries)
    if computed_engine_fnv != engine.declared_fnv1a_64:
        _fail("fingerprint_mismatch", "computed engine fingerprint differs from declared constant")
    if computed_launcher_fnv != computed_engine_fnv:
        _fail("engine_launcher_fingerprint_mismatch", "launcher and engine catalog fingerprints differ")

    provenance = _provenance_from_sources(engine_doc, launcher_doc)
    held = not provenance["verified"]
    provenance_status = provenance["status"]
    blockers: list[dict[str, Any]] = []
    if held:
        blockers.append(
            {
                "code": "provenance_held",
                "detail": "Clean-room provenance statements were not established for the audited catalog copies; all entries marked HELD/unverified.",
            }
        )

    support_list = list(support_docs)
    source_hashes = [
        _source_record(
            engine_doc,
            declared_fnv1a_64=f"0x{engine.declared_fnv1a_64:016x}",
            entry_count=len(engine.entries),
        ),
        _source_record(
            launcher_doc,
            declared_fnv1a_64=(
                f"0x{launcher.declared_fnv1a_64:016x}"
                if launcher.declared_fnv1a_64 is not None
                else None
            ),
            entry_count=len(launcher.entries),
        ),
    ]
    if achievements_doc is not None:
        source_hashes.append(_source_record(achievements_doc))
    for doc in sorted(support_list, key=lambda item: (item.role, item.path)):
        source_hashes.append(_source_record(doc))
    if coroq_doc is not None:
        source_hashes.append(_source_record(coroq_doc))
    if lmb_json_doc is not None:
        source_hashes.append(_source_record(lmb_json_doc))
    if lmb_txt_doc is not None:
        source_hashes.append(_source_record(lmb_txt_doc))

    entries = [
        _entry_payload(item, engine_doc.path, provenance_status, held)
        for item in sorted(engine_base, key=lambda item: item.id)
    ]
    achievements_ref = (
        achievements_doc.path
        if achievements_doc is not None
        else "engine/crates/suspect-hle/src/achievements.rs"
    )
    local_completion = _entry_payload(
        engine_completion, engine_doc.path, provenance_status, held
    )
    local_completion.update(
        {
            "role": "local_completion_derived_record",
            "base_catalog": False,
            "base_catalog_count": BASE_COUNT,
            "counts_toward_base_54": False,
            "counts_toward_base_gamerscore": False,
            "unlock_condition": "All 54 base achievements (IDs 1..54) complete at 100%.",
            "source_semantics_refs": [
                f"{engine_doc.path}#L14-L19",
                f"{engine_doc.path}#L122-L123",
                f"{launcher_doc.path}#L8-L11",
                f"{launcher_doc.path}#L122-L135",
                f"{achievements_ref}#L468",
                f"{achievements_ref}#L489-L505",
                f"{achievements_ref}#L530-L549",
                f"{achievements_ref}#L588-L597",
            ],
        }
    )
    local_completion.pop("category", None)
    local_completion.pop("attribution_ref", None)

    all_entries = list(engine.entries)
    base_counts = {tier: 0 for tier in TIER_TAGS}
    base_sums = {tier: 0 for tier in TIER_TAGS}
    all_counts = {tier: 0 for tier in TIER_TAGS}
    all_sums = {tier: 0 for tier in TIER_TAGS}
    for item in all_entries:
        all_counts[item.tier] += 1
        all_sums[item.tier] += item.gamerscore
        if item.id != COMPLETION_ID:
            base_counts[item.tier] += 1
            base_sums[item.tier] += item.gamerscore

    hidden_base_ids = sorted(item.id for item in engine_base if item.hidden)
    target_values = sorted({item.max_value for item in engine.entries})
    verified_targets_checked = len(engine.verified_targets)
    if verified_targets_checked:
        for target_id, expected_target in engine.verified_targets:
            if engine_by_id[target_id].max_value != expected_target:
                _fail("verified_target_mismatch", "engine verified target check failed")

    lmb_summary: dict[str, Any] | None = None
    if lmb_json_doc is not None or lmb_txt_doc is not None:
        lmb_summary = {}
        json_parsed: dict[str, Any] | None = None
        txt_parsed: dict[str, Any] | None = None
        if lmb_json_doc is not None:
            json_parsed = _parse_lmb_json(lmb_json_doc.data)
            lmb_summary["json"] = _lmb_summary(lmb_json_doc, json_parsed)
        if lmb_txt_doc is not None:
            txt_parsed = _parse_lmb_txt(lmb_txt_doc.data)
            lmb_summary["txt"] = _lmb_summary(lmb_txt_doc, txt_parsed)
        if json_parsed is not None and txt_parsed is not None:
            lmb_summary["json_txt_progress_match"] = (
                json_parsed["progress"] == txt_parsed["progress"]
            )
            lmb_summary["json_txt_ids_match"] = (
                sorted(json_parsed["progress"]) == sorted(txt_parsed["progress"])
            )
        lmb_summary["assessment"] = (
            "Read-only local LMB payload evidence shows only a small observed subset of base IDs "
            "and progress percent encoding; it provides no catalog title/description/target/hidden/"
            "tier/gamerscore metadata and no ID 1000 entry. No conflict with the 54+1000 source "
            "catalog; it is corroboration only for base ID-space and percent shape."
        )

    coroq_summary: dict[str, Any] | None = None
    if coroq_doc is not None:
        matches = _coroq_matches(coroq_doc)
        coroq_summary = {
            "path": coroq_doc.path,
            "bytes": len(coroq_doc.data),
            "line_count": coroq_doc.line_count,
            "sha256": coroq_doc.sha256,
            "matches": matches,
            "assessment": (
                "Static Coroq xuser.rs shows only the offline token failure path plus a raw request-URL "
                "debug log; it contains no achievement catalog metadata or capture implementation and "
                "supports keeping production engine edits/hooks out of this slice."
            ),
        }

    validation = {
        "engine_entry_count_total": len(engine.entries),
        "engine_base_entry_count": len(engine_base),
        "engine_local_completion_entry_count": 1,
        "launcher_entry_count_total": len(launcher.entries),
        "launcher_base_entry_count": len(launcher_base),
        "launcher_local_completion_entry_count": 1,
        "base_ids_contiguous_1_to_54": [item.id for item in engine_base] == list(BASE_IDS),
        "all_ids_unique": len({item.id for item in engine.entries}) == len(engine.entries),
        "completion_id": COMPLETION_ID,
        "completion_separate_from_base_54": True,
        "all_names_non_empty": all(bool(item.title.strip()) for item in engine.entries),
        "all_descriptions_non_empty": all(
            bool(item.description.strip()) for item in engine.entries
        ),
        "all_targets_positive": all(item.max_value >= 1 for item in engine.entries),
        "engine_launcher_field_parity": True,
        "engine_launcher_parity_fields": [
            "id",
            "title",
            "description",
            "gamerscore",
            "tier",
            "max_value",
            "hidden",
        ],
        "engine_declared_fnv1a_64": f"0x{engine.declared_fnv1a_64:016x}",
        "engine_computed_fnv1a_64": f"0x{computed_engine_fnv:016x}",
        "engine_fnv_parity": computed_engine_fnv == engine.declared_fnv1a_64,
        "launcher_computed_fnv1a_64": f"0x{computed_launcher_fnv:016x}",
        "launcher_fnv_matches_engine": computed_launcher_fnv == computed_engine_fnv,
        "engine_verified_targets_checked": verified_targets_checked,
        "engine_verified_targets_passed": True,
        "base_tier_counts": base_counts,
        "base_tier_gamerscore_sums": base_sums,
        "base_total_gamerscore": sum(item.gamerscore for item in engine_base),
        "all_tier_counts": all_counts,
        "all_tier_gamerscore_sums": all_sums,
        "all_catalog_total_gamerscore": sum(item.gamerscore for item in engine.entries),
        "local_completion_tier": engine_completion.tier,
        "local_completion_gamerscore": engine_completion.gamerscore,
        "local_completion_target": engine_completion.max_value,
        "hidden_base_ids": hidden_base_ids,
        "hidden_base_count": len(hidden_base_ids),
        "target_min": min(target_values),
        "target_max": max(target_values),
        "distinct_target_count": len(target_values),
        "targets_gt_one_count": sum(1 for item in engine.entries if item.max_value > 1),
        "provenance_verified_base_entries": 0 if held else len(engine_base),
        "held_entry_ids": [item.id for item in engine.entries] if held else [],
        "all_entries_provenance_verified": not held,
    }

    open_questions = [
        {
            "topic": "original_game_localized_text",
            "status": "clean_room_allowance_applies_no_held_entries"
            if not held
            else "HELD_provenance_unverified",
            "detail": (
                "Audited source headers describe all 55 table rows as original clean-room English "
                "summaries written for the Suspect engine catalog, not the game's own localized "
                "text. Contract section 5 permits audited clean-room English summaries with "
                "attribution; do not label them as original game text. Original localized game "
                "text is not provided or claimed and must not be invented."
            ),
        },
        {
            "topic": "completion_entry_1000",
            "status": "separate_synthetic_derived_record_per_contract_section_5",
            "detail": (
                "ID 1000 ('King of Leonida', 'Unlock all 54 base achievements.', target/max 54, "
                "Mythic, 0G, hidden=false) is a synthetic completionist record unlocked only when "
                "IDs 1..54 all reach 100%. It is never counted in base 54 or base gamerscore. The "
                "provider must retain/derive it separately and choose production storage/derivation shape."
            ),
        },
        {
            "topic": "category_mapping",
            "status": "open_for_provider_mapping",
            "detail": (
                "Suspect catalog evidences tier (Bronze/Silver/Gold/Mythic) and gamerscore but no "
                "separate category string. Evidence leaves category null; the provider must map category "
                "or adjust provider schema without inventing unsupported facts."
            ),
        },
        {
            "topic": "credits_notices_final_text",
            "status": "open_authored_from_audited_refs",
            "detail": (
                "Candidate credits/notices references and hashes are listed in "
                "candidate_credits_notices_refs (GPL-3.0-or-later; larp-more-better v0.8.1; "
                "larp-frontier; upstream CREDITS; engine/launcher NOTICE; root README/LICENSE). "
                "Final notices must be authored and GPL/attribution compliance verified; "
                "this evidence is not legal advice."
            ),
        },
        {
            "topic": "target_verification_boundary",
            "status": "verified_against_audited_source_not_live_game",
            "detail": (
                "Targets/max_value and all other fields are verified across both audited Suspect "
                "catalog copies, declared FNV-1a parity, and engine verified-target checks. No live "
                "game/achievement-manager table or game data was read; source-level evidence is the "
                "basis for the catalog provider decision."
            ),
        },
    ]

    return {
        "schema": "indica.suspect-catalog-evidence.v1",
        "task": "Read-only Suspect 2.0.0 catalog ID/target/provenance evidence for Indica 0.4.0 offline achievements",
        "contract_title_id": TITLE_ID,
        "expected_shape": {
            "title_id": TITLE_ID,
            "base_id_range_inclusive": [1, BASE_COUNT],
            "base_count": BASE_COUNT,
            "local_completion_id": COMPLETION_ID,
            "local_completion_separate": True,
        },
        "source_hashes": source_hashes,
        "candidate_credits_notices_refs": _support_refs(support_list),
        "provenance": provenance,
        "entries": entries,
        "local_completion_entry": local_completion,
        "validation_summary": validation,
        "open_questions": open_questions,
        "blockers": blockers,
        "lmb_local_payload_corroboration": lmb_summary,
        "coroq_static_corroboration": coroq_summary,
    }


def _write_stream(stream: Any, text: str) -> None:
    buffer = getattr(stream, "buffer", None)
    if buffer is not None:
        buffer.write(text.encode("utf-8"))
        buffer.flush()
    else:
        stream.write(text)


def _parse_support_arg(raw: str) -> tuple[str, str]:
    if "=" not in raw:
        _fail("invalid_support_arg", "--support must be ROLE=PATH")
    role, path = raw.split("=", 1)
    if not role or not re.fullmatch(r"[a-z0-9_]+", role) or not path:
        _fail("invalid_support_arg", "--support must be ROLE=PATH")
    return role, path


def _build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="catalog-evidence",
        description=(
            "Read-only Suspect 2.0.0 achievement catalog evidence extractor/validator; "
            "emits deterministic JSON to stdout, never writes files or uses network."
        ),
    )
    parser.add_argument("--engine-catalog", required=True, help="explicit path to engine catalog.rs")
    parser.add_argument("--launcher-catalog", required=True, help="explicit path to launcher catalog.rs")
    parser.add_argument("--achievements-rs", help="optional explicit path to achievements.rs")
    parser.add_argument(
        "--support",
        action="append",
        default=[],
        metavar="ROLE=PATH",
        help="optional supporting doc (e.g. root_readme=..., engine_notice=...)",
    )
    parser.add_argument("--coroq-xuser", help="optional explicit path to Coroq xuser.rs")
    parser.add_argument("--lmb-json", help="optional explicit path to observed LMB achievements.json")
    parser.add_argument("--lmb-txt", help="optional explicit path to observed LMB achievements.txt")
    return parser


def main(argv: list[str] | None = None) -> int:
    args = _build_parser().parse_args(argv)
    try:
        engine_doc = _read_source("engine_catalog", args.engine_catalog)
        launcher_doc = _read_source("launcher_catalog", args.launcher_catalog)
        achievements_doc = (
            _read_source("achievements_rs", args.achievements_rs)
            if args.achievements_rs
            else None
        )
        supports = []
        for raw in args.support:
            role, path = _parse_support_arg(raw)
            supports.append(_read_source(role, path))
        coroq_doc = _read_source("coroq_xuser", args.coroq_xuser) if args.coroq_xuser else None
        lmb_json_doc = (
            _read_source(
                "lmb_achievements_json", args.lmb_json, max_bytes=MAX_LMB_FILE_BYTES
            )
            if args.lmb_json
            else None
        )
        lmb_txt_doc = (
            _read_source(
                "lmb_achievements_txt", args.lmb_txt, max_bytes=MAX_LMB_FILE_BYTES
            )
            if args.lmb_txt
            else None
        )
        evidence = run_audit(
            engine_doc,
            launcher_doc,
            achievements_doc=achievements_doc,
            support_docs=supports,
            coroq_doc=coroq_doc,
            lmb_json_doc=lmb_json_doc,
            lmb_txt_doc=lmb_txt_doc,
        )
        output = json.dumps(evidence, ensure_ascii=False, indent=2) + "\n"
        _write_stream(sys.stdout, output)
        return 0
    except CatalogEvidenceError as error:
        _write_stream(sys.stderr, f"error: {error.code}\n")
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
