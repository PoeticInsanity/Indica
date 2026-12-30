#!/usr/bin/env python3
# Copyright (C) 2026 the Coroq contributors and Indica contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Standalone, bounded Indica offline achievement-event adapter.

This module is development tooling only. It is outside the engine, does not
hook Coroq, does not read live game data and performs no network or disk
persistence. It converts a bounded, synthetic or caller-supplied XSAPI
``progressUpdate`` JSON body into the frozen normalized event schema (v1) of
``offline-achievements-contract.md`` section 1.3.

Raw input may contain request URLs, headers, tokens or other fields. This
module deliberately reads only ``action``, optional title binding, and each
achievement's ``id`` / ``percentComplete``. It never emits, logs, stores or
includes raw payload fields in errors or output. Error messages contain only a
stable, generic error code.
"""
from __future__ import annotations

import argparse
import json
import math
import re
import sys
from datetime import datetime
from pathlib import Path
from typing import Any

TITLE_ID = "7952987A"
TITLE_ID_NUMERIC = int(TITLE_ID, 16)
SOURCE = "engine_local"
SCHEMA = 1

# Hard input/output limits. MAX_PAYLOAD_BYTES mirrors the 64 KiB payload bound
# in the LMB v0.9.1 reference, while MAX_ACHIEVEMENT_ID follows the frozen
# contract's positive 32-bit definition (IDs are catalog-validated downstream).
MAX_PAYLOAD_BYTES = 64 * 1024
MAX_ENTRIES_PER_PAYLOAD = 256
MAX_ACHIEVEMENT_ID = 2_147_483_647
MAX_JSON_DEPTH = 16
MAX_NORMALIZED_INPUT_BYTES = 1_048_576
MAX_NORMALIZED_EVENTS = 4096

_REQUIRED_EVENT_KEYS = frozenset(
    {"schema", "title_id", "achievement_id", "percent", "observed_at_utc", "source"}
)
_ALLOWED_EVENT_KEYS = _REQUIRED_EVENT_KEYS | {"sequence"}
_UTC_RE = re.compile(
    r"\A[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z\Z",
    re.ASCII,
)
_TITLE_STRINGS = frozenset({TITLE_ID, "0X" + TITLE_ID})
_TITLE_DECIMAL = str(TITLE_ID_NUMERIC)


class AchievementError(ValueError):
    """A rejected input. ``code`` is safe to log; ``str`` adds no raw data."""

    def __init__(self, code: str, message: str) -> None:
        super().__init__(message)
        self.code = code


def _fail(code: str, message: str) -> None:
    raise AchievementError(code, message)


def _reject_constant(_value: str) -> Any:
    raise ValueError("non-finite JSON number")


def _unique_object(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    obj: dict[str, Any] = {}
    for key, value in pairs:
        if key in obj:
            raise ValueError("duplicate JSON key")
        obj[key] = value
    return obj


def _check_depth(text: str, max_depth: int) -> None:
    """Iterative pre-scan: reject excessive nesting before recursive json.loads."""
    depth = 0
    in_string = False
    escaped = False
    for ch in text:
        if in_string:
            if escaped:
                escaped = False
            elif ch == "\\":
                escaped = True
            elif ch == '"':
                in_string = False
        elif ch == '"':
            in_string = True
        elif ch in "[{":
            depth += 1
            if depth > max_depth:
                _fail("nesting_limit", "JSON nesting exceeds the configured limit")
        elif ch in "]}":
            if depth == 0:
                _fail("invalid_json", "malformed JSON")
            depth -= 1
    if depth != 0 or in_string:
        _fail("invalid_json", "malformed JSON")


def _parse_json(text: str) -> Any:
    _check_depth(text, MAX_JSON_DEPTH)
    try:
        return json.loads(
            text,
            parse_constant=_reject_constant,
            object_pairs_hook=_unique_object,
        )
    except (ValueError, RecursionError):
        _fail("invalid_json", "malformed JSON")


def _decode_utf8(
    data: bytes,
    max_bytes: int,
    too_large_code: str,
    *,
    allow_empty: bool = False,
) -> str:
    if not isinstance(data, (bytes, bytearray, memoryview)):
        _fail("invalid_input", "input must be bytes")
    raw = bytes(data)
    if len(raw) > max_bytes:
        _fail(too_large_code, "input exceeds the configured byte limit")
    if not raw:
        if allow_empty:
            return ""
        _fail("empty_input", "input is empty")
    try:
        text = raw.decode("utf-8")
    except UnicodeDecodeError:
        _fail("invalid_utf8", "input is not UTF-8")
    if text.startswith("\ufeff"):
        _fail("invalid_json", "UTF-8 BOM is not accepted")
    return text


def normalize_observed_at_utc(value: Any) -> str | None:
    """Return a canonical UTC timestamp or None; reject anything else."""
    if value is None:
        return None
    if type(value) is not str or not value.isascii() or not _UTC_RE.fullmatch(value):
        _fail("invalid_observed_at_utc", "invalid UTC timestamp")
    try:
        datetime.strptime(value, "%Y-%m-%dT%H:%M:%SZ")
    except ValueError:
        _fail("invalid_observed_at_utc", "invalid UTC timestamp")
    return value


def _sequence(value: Any) -> int:
    if type(value) is not int or value < 0:
        _fail("invalid_sequence", "sequence must be a non-negative integer")
    return value


def _parse_achievement_id(value: Any) -> int:
    if type(value) is int:
        number = value
    elif type(value) is float:
        if not math.isfinite(value) or not value.is_integer():
            _fail("invalid_achievement_id", "achievement id must be a positive integer")
        number = int(value)
    elif type(value) is str:
        if not value or len(value) > 10 or not value.isascii() or not value.isdigit():
            _fail("invalid_achievement_id", "achievement id must be a positive integer")
        if len(value) > 1 and value[0] == "0":
            _fail("invalid_achievement_id", "achievement id must be a positive integer")
        try:
            number = int(value)
        except ValueError:
            _fail("invalid_achievement_id", "achievement id must be a positive integer")
    else:
        _fail("invalid_achievement_id", "achievement id must be a positive integer")
    if number < 1 or number > MAX_ACHIEVEMENT_ID:
        _fail("invalid_achievement_id", "achievement id out of range")
    return number


def _parse_percent(value: Any) -> int:
    if type(value) is bool:
        _fail("invalid_percent", "percent must be numeric")
    if type(value) is int:
        return max(0, min(100, value))
    if type(value) is float:
        if not math.isfinite(value):
            _fail("invalid_percent", "percent must be finite")
        if value <= 0.0:
            return 0
        if value >= 100.0:
            return 100
        # Floor fractional progress below 100 so 99.9 never reports completed.
        return math.floor(value)
    _fail("invalid_percent", "percent must be numeric")


def _check_title_binding(root: dict[str, Any]) -> None:
    values: list[Any] = []
    if "titleId" in root:
        values.append(root["titleId"])
    if "title_id" in root:
        values.append(root["title_id"])
    if not values:
        return
    for value in values:
        if type(value) is int:
            valid = value == TITLE_ID_NUMERIC
        elif type(value) is str:
            valid = value.upper() in _TITLE_STRINGS or value == _TITLE_DECIMAL
        else:
            _fail("title_mismatch", "payload title does not match this contract")
        if not valid:
            _fail("title_mismatch", "payload title does not match this contract")


def _entries_from_payload(payload: bytes) -> list[tuple[int, int]]:
    text = _decode_utf8(payload, MAX_PAYLOAD_BYTES, "payload_too_large")
    root = _parse_json(text)
    if type(root) is not dict:
        _fail("invalid_payload", "payload root must be an object")
    _check_title_binding(root)
    if root.get("action") != "progressUpdate":
        _fail("wrong_action", "unsupported achievement payload action")
    items = root.get("achievements")
    if type(items) is not list:
        _fail("invalid_achievements", "achievements must be an array")
    if len(items) > MAX_ENTRIES_PER_PAYLOAD:
        _fail("too_many_entries", "too many achievement entries")
    out: list[tuple[int, int]] = []
    seen: set[int] = set()
    for item in items:
        if type(item) is not dict:
            _fail("invalid_entry", "achievement entry must be an object")
        if "id" not in item or "percentComplete" not in item:
            _fail("invalid_entry", "achievement entry is missing required fields")
        achievement_id = _parse_achievement_id(item["id"])
        if achievement_id in seen:
            _fail("duplicate_achievement", "duplicate achievement id in payload")
        seen.add(achievement_id)
        out.append((achievement_id, _parse_percent(item["percentComplete"])))
    return out


def _event(achievement_id: int, percent: int, observed_at_utc: str | None, sequence: int) -> dict[str, Any]:
    # Field order is fixed for deterministic JSONL output; no raw payload fields.
    return {
        "schema": SCHEMA,
        "title_id": TITLE_ID,
        "achievement_id": achievement_id,
        "percent": percent,
        "observed_at_utc": observed_at_utc,
        "sequence": sequence,
        "source": SOURCE,
    }


def parse_progress_payload(
    payload: bytes,
    *,
    observed_at_utc: str | None = None,
    sequence_start: int = 1,
) -> list[dict[str, Any]]:
    """Parse one bounded raw progressUpdate body into normalized events.

    Sequence numbers start at ``sequence_start`` and increase by one per emitted
    entry, in array order. No timestamp is inferred from the raw body: the
    caller supplies the local observation time, or None when unknown.
    """
    observed = normalize_observed_at_utc(observed_at_utc)
    start = _sequence(sequence_start)
    entries = _entries_from_payload(payload)
    return [
        _event(achievement_id, percent, observed, start + index)
        for index, (achievement_id, percent) in enumerate(entries)
    ]


class AchievementEventAdapter:
    """Stateful, in-memory monotonic adapter for multiple progress payloads.

    Per achievement, only a strict increase over the previously emitted percent
    is emitted; equal/lower values are ignored idempotently. Sequence numbers
    are assigned only to emitted events, so they are strictly increasing in
    output order. A rejected payload leaves adapter state unchanged.
    """

    def __init__(self, *, sequence_start: int = 1) -> None:
        self._next_sequence = _sequence(sequence_start)
        self._last_percent: dict[int, int] = {}

    def feed(self, payload: bytes, *, observed_at_utc: str | None = None) -> list[dict[str, Any]]:
        observed = normalize_observed_at_utc(observed_at_utc)
        entries = _entries_from_payload(payload)
        emitted: list[dict[str, Any]] = []
        for achievement_id, percent in entries:
            previous = self._last_percent.get(achievement_id)
            if previous is not None and percent <= previous:
                continue
            self._last_percent[achievement_id] = percent
            emitted.append(_event(achievement_id, percent, observed, self._next_sequence))
            self._next_sequence += 1
        return emitted


def validate_normalized_events(events: Any) -> int:
    """Validate normalized events; return their count.

    Required keys are schema, title_id, achievement_id, percent,
    observed_at_utc and source; sequence is optional. Unknown keys are rejected
    (no raw payload may ride along). Percent may repeat (idempotent duplicate)
    but must never decrease. Sequence, when present, must be a non-negative
    integer and strictly increase across the stream.
    """
    if isinstance(events, (str, bytes, bytearray, dict)) or events is None:
        _fail("invalid_event", "events must be an ordered iterable of objects")
    try:
        iterator = iter(events)
    except TypeError:
        _fail("invalid_event", "events must be an ordered iterable of objects")
    count = 0
    last_sequence: int | None = None
    last_percent: dict[int, int] = {}
    for event in iterator:
        count += 1
        if count > MAX_NORMALIZED_EVENTS:
            _fail("too_many_events", "too many normalized events")
        if type(event) is not dict:
            _fail("invalid_event", "normalized event must be an object")
        keys = frozenset(event.keys())
        if not _REQUIRED_EVENT_KEYS.issubset(keys) or not keys.issubset(_ALLOWED_EVENT_KEYS):
            _fail("invalid_event", "normalized event keys violate the schema")
        if type(event["schema"]) is not int or event["schema"] != SCHEMA:
            _fail("invalid_event", "normalized event schema must be 1")
        if type(event["title_id"]) is not str or event["title_id"] != TITLE_ID:
            _fail("invalid_event", "normalized event title_id mismatch")
        achievement_id = event["achievement_id"]
        if type(achievement_id) is not int or not 1 <= achievement_id <= MAX_ACHIEVEMENT_ID:
            _fail("invalid_event", "normalized event achievement_id is invalid")
        percent = event["percent"]
        if type(percent) is not int or not 0 <= percent <= 100:
            _fail("invalid_event", "normalized event percent is invalid")
        if event["observed_at_utc"] is not None:
            normalize_observed_at_utc(event["observed_at_utc"])
        if type(event["source"]) is not str or event["source"] != SOURCE:
            _fail("invalid_event", "normalized event source must be engine_local")
        if "sequence" in event:
            sequence = _sequence(event["sequence"])
            if last_sequence is not None and sequence <= last_sequence:
                _fail("sequence_order", "normalized event sequence is not strictly increasing")
            last_sequence = sequence
        previous = last_percent.get(achievement_id)
        if previous is not None and percent < previous:
            _fail("percent_regression", "normalized event percent regressed")
        last_percent[achievement_id] = percent
    return count


def load_normalized_events(data: bytes) -> list[dict[str, Any]]:
    """Load bounded normalized input: a JSON array, single object, or JSONL.

    An empty/whitespace-only byte stream is a valid zero-event JSONL stream;
    this lets a zero-event ``parse-progress`` output validate round-trip.
    """
    text = _decode_utf8(
        data, MAX_NORMALIZED_INPUT_BYTES, "input_too_large", allow_empty=True
    )
    if not text.strip():
        return []
    stripped = text.lstrip()
    parsed: Any
    if stripped.startswith("["):
        parsed = _parse_json(text)
        if type(parsed) is not list:
            _fail("invalid_event", "normalized event input must be objects")
        events = parsed
    else:
        try:
            parsed = _parse_json(text)
        except AchievementError as error:
            if error.code != "invalid_json":
                raise
            # JSONL: one object per non-empty line. Any malformed line fails all.
            events = []
            for line in text.splitlines():
                if not line.strip():
                    continue
                item = _parse_json(line)
                if type(item) is not dict:
                    _fail("invalid_event", "normalized event line must be an object")
                events.append(item)
                if len(events) > MAX_NORMALIZED_EVENTS:
                    _fail("too_many_events", "too many normalized events")
        else:
            if type(parsed) is dict:
                events = [parsed]
            elif type(parsed) is list:
                events = parsed
            else:
                _fail("invalid_event", "normalized event input must be objects")
    validate_normalized_events(events)
    return events


def events_to_jsonl(events: Any) -> str:
    """Serialize normalized events deterministically as JSONL (empty -> '')."""
    if isinstance(events, (str, bytes, bytearray, dict)) or events is None:
        _fail("invalid_event", "events must be an ordered iterable of objects")
    try:
        items = list(events)
    except TypeError:
        _fail("invalid_event", "events must be an ordered iterable of objects")
    validate_normalized_events(items)
    return "".join(
        json.dumps(event, ensure_ascii=False, separators=(",", ":"), allow_nan=False) + "\n"
        for event in items
    )


def _write_stream(stream: Any, text: str) -> None:
    """Write UTF-8 with LF line endings regardless of platform text mode."""
    buffer = getattr(stream, "buffer", None)
    if buffer is not None:
        buffer.write(text.encode("utf-8"))
        buffer.flush()
    else:
        stream.write(text)


def _read_bounded(path: str, limit: int) -> bytes:
    try:
        if path == "-":
            return sys.stdin.buffer.read(limit)
        with Path(path).open("rb") as stream:
            return stream.read(limit)
    except OSError:
        _fail("input_unavailable", "input could not be read")


def _build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="indica-achievements",
        description=(
            "Standalone offline tooling: parse bounded progressUpdate payloads "
            "to normalized events, or validate normalized events. No network, "
            "no game/engine access and no persistence."
        ),
    )
    sub = parser.add_subparsers(dest="command", required=True)

    raw = sub.add_parser("parse-progress", help="parse one bounded progressUpdate body from stdin/file")
    raw.add_argument("--input", default="-", help="input file path, or - for stdin (default: -)")
    raw.add_argument("--observed-at-utc", default=None, help="canonical UTC time YYYY-MM-DDTHH:MM:SSZ")
    raw.add_argument("--sequence-start", type=int, default=1, help="first sequence number (default: 1)")

    validate = sub.add_parser("validate-events", help="validate normalized event JSON/JSONL from stdin/file")
    validate.add_argument("--input", default="-", help="input file path, or - for stdin (default: -)")
    return parser


def main(argv: list[str] | None = None) -> int:
    args = _build_parser().parse_args(argv)
    try:
        if args.command == "parse-progress":
            # Read one byte past the bound so the parser rejects rather than
            # silently accepting a truncated payload.
            data = _read_bounded(args.input, MAX_PAYLOAD_BYTES + 1)
            events = parse_progress_payload(
                data,
                observed_at_utc=args.observed_at_utc,
                sequence_start=args.sequence_start,
            )
            output = events_to_jsonl(events)
            if output:
                _write_stream(sys.stdout, output)
            return 0
        data = _read_bounded(args.input, MAX_NORMALIZED_INPUT_BYTES + 1)
        events = load_normalized_events(data)
        _write_stream(
            sys.stdout,
            json.dumps({"schema": 1, "valid": True, "events": len(events)}, separators=(",", ":"))
            + "\n",
        )
        return 0
    except AchievementError as error:
        # Stable code only: never echo payload bytes, URLs, headers or values.
        _write_stream(sys.stderr, f"error: {error.code}\n")
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
