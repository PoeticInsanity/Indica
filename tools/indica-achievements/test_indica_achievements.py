#!/usr/bin/env python3
# Copyright (C) 2026 the Coroq contributors and Indica contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Offline synthetic tests for tools/indica-achievements.

All inputs are invented in-memory or in the disposable temp directory. No
live game/profile data, network, engine or launcher code is touched.
"""
from __future__ import annotations

import ast
import importlib.util
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCRIPT = HERE / "indica_achievements.py"
FIXTURE = HERE / "fixtures" / "valid-progress-update.json"
FIXTURES_DIR = HERE / "fixtures"

_spec = importlib.util.spec_from_file_location("indica_achievements_under_test", SCRIPT)
assert _spec is not None and _spec.loader is not None
mod = importlib.util.module_from_spec(_spec)
sys.modules[_spec.name] = mod
_spec.loader.exec_module(mod)

UTC = "2026-12-26T20:00:00Z"
UTC_LATER = "2026-12-26T20:00:01Z"
NON_ASCII_UTC_TIMESTAMPS = (
    "\u0662\u0660\u0662\u0666-12-26T20:00:00Z",  # Arabic-Indic year digits
    "2026-12-26T\u0662\u0660:00:00Z",  # Arabic-Indic hour digits
    "2026-12-26T20:00:0\u0660Z",  # Arabic-Indic second digit
    "\uff12\uff10\uff12\uff16-12-26T20:00:00Z",  # fullwidth year digits
    "2026-\uff11\uff12-26T20:00:00Z",  # fullwidth month digits
    "2026-12-26T20:\uff10\uff10:00Z",  # fullwidth minute digits
)


def payload(entries: list[object], **extra: object) -> bytes:
    root: dict[str, object] = {
        "action": "progressUpdate",
        "titleId": 2035456122,
        "achievements": entries,
    }
    root.update(extra)
    return json.dumps(root, separators=(",", ":"), ensure_ascii=True).encode("utf-8")


def valid_event(**overrides: object) -> dict[str, object]:
    event: dict[str, object] = {
        "schema": 1,
        "title_id": "7952987A",
        "achievement_id": 1,
        "percent": 25,
        "observed_at_utc": UTC,
        "sequence": 1,
        "source": "engine_local",
    }
    event.update(overrides)
    return event


class BaseCase(unittest.TestCase):
    def assert_code(self, code: str, func: object, *args: object, **kwargs: object) -> None:
        with self.assertRaises(mod.AchievementError) as caught:  # type: ignore[attr-defined]
            func(*args, **kwargs)  # type: ignore[operator]
        self.assertEqual(caught.exception.code, code)
        self.assertNotIn("SYNTHETIC_", str(caught.exception))


class FixtureAndParserTests(BaseCase):
    def test_fixture_is_synthetic_and_parses_deterministically(self) -> None:
        raw = FIXTURE.read_bytes()
        self.assertLessEqual(len(raw), mod.MAX_PAYLOAD_BYTES)
        self.assertIn(b"SYNTHETIC_", raw)
        self.assertNotIn(b"unlocked_at", raw)
        self.assertNotIn(b"seeded_quiet_import", raw)

        events = mod.parse_progress_payload(raw, observed_at_utc=UTC, sequence_start=1)
        expected = [
            (101, 25),
            (202, 42),
            (303, 100),
            (404, 0),
            (505, 100),
        ]
        self.assertEqual(len(events), len(expected))
        key_order = [
            "schema",
            "title_id",
            "achievement_id",
            "percent",
            "observed_at_utc",
            "sequence",
            "source",
        ]
        for index, (event, (achievement_id, percent)) in enumerate(zip(events, expected)):
            self.assertEqual(list(event.keys()), key_order)
            self.assertEqual(
                event,
                {
                    "schema": 1,
                    "title_id": "7952987A",
                    "achievement_id": achievement_id,
                    "percent": percent,
                    "observed_at_utc": UTC,
                    "sequence": index + 1,
                    "source": "engine_local",
                },
            )

        output = mod.events_to_jsonl(events)
        lines = output.splitlines()
        self.assertEqual(len(lines), len(expected))
        self.assertEqual([json.loads(line) for line in lines], events)
        self.assertTrue(output.endswith("\n"))
        for sentinel in (
            "SYNTHETIC_HEADER_SENTINEL",
            "SYNTHETIC_HEADER_LIST_SENTINEL",
            "SYNTHETIC_PAYLOAD_SENTINEL",
            "SYNTHETIC_ENTRY_SENTINEL",
            "RAW_URL_SENTINEL",
            "synthetic.invalid",
            "1999-01-01T00:00:00Z",
            "9999",
        ):
            self.assertNotIn(sentinel, output)
        self.assertEqual(mod.validate_normalized_events(events), 5)

    def test_null_timestamp_and_sequence_start(self) -> None:
        raw = payload([{"id": "1", "percentComplete": 0}])
        events = mod.parse_progress_payload(raw, observed_at_utc=None, sequence_start=0)
        self.assertEqual(len(events), 1)
        self.assertIsNone(events[0]["observed_at_utc"])
        self.assertEqual(events[0]["sequence"], 0)
        self.assertEqual(events[0]["percent"], 0)
        later = mod.parse_progress_payload(raw, observed_at_utc=UTC, sequence_start=7)
        self.assertEqual(later[0]["sequence"], 7)
        self.assertIn('"observed_at_utc":null', mod.events_to_jsonl(events))

        for bad_start in (-1, True, False, 1.0, "1", None):
            with self.subTest(bad_start=bad_start):
                self.assert_code(
                    "invalid_sequence",
                    mod.parse_progress_payload,
                    raw,
                    sequence_start=bad_start,
                )

    def test_title_binding_variants(self) -> None:
        entry = [{"id": "1", "percentComplete": 10}]
        cases = [
            payload(entry),
            payload(entry, titleId=2035456122),
            payload(entry, titleId="7952987A"),
            payload(entry, titleId="2035456122"),
            payload(entry, titleId="0x7952987a"),
            payload(entry, title_id="0x7952987A"),
            payload(entry, titleId=2035456122, title_id="7952987A"),
        ]
        for raw in cases:
            with self.subTest(raw=raw[:80]):
                self.assertEqual(len(mod.parse_progress_payload(raw)), 1)

        bad_titles: list[object] = [
            "7952987B",
            "0x0",
            "",
            "02035456122",
            "2035456122 ",
            "0",
            -1,
            True,
            2035456122.0,
            None,
            ["7952987A"],
            {"title": "7952987A"},
        ]
        for title in bad_titles:
            with self.subTest(title=title):
                self.assert_code("title_mismatch", mod.parse_progress_payload, payload(entry, titleId=title))
        self.assert_code(
            "title_mismatch",
            mod.parse_progress_payload,
            payload(entry, titleId=2035456122, title_id="7952987B"),
        )

    def test_action_root_and_entry_shape(self) -> None:
        entry = [{"id": "1", "percentComplete": 10}]
        for raw in (
            payload(entry, action="AchievementsUpdate"),
            payload(entry, action="progressupdate"),
            b'{"achievements":[]}',
            b'{"action":null,"achievements":[]}',
            b'{"action":1,"achievements":[]}',
        ):
            with self.subTest(raw=raw):
                self.assert_code("wrong_action", mod.parse_progress_payload, raw)

        for raw in (b"[]", b'"text"', b"1", b"null", b"true"):
            with self.subTest(raw=raw):
                self.assert_code("invalid_payload", mod.parse_progress_payload, raw)

        for root in (
            {"action": "progressUpdate"},
            {"action": "progressUpdate", "achievements": {}},
            {"action": "progressUpdate", "achievements": "x"},
            {"action": "progressUpdate", "achievements": None},
        ):
            with self.subTest(root=root):
                raw = json.dumps(root, separators=(",", ":")).encode()
                self.assert_code("invalid_achievements", mod.parse_progress_payload, raw)

        for items in (
            ["not-an-object"],
            [None],
            [[1, 2]],
            [{"id": "1"}],
            [{"percentComplete": 10}],
            [{}],
        ):
            with self.subTest(items=items):
                self.assert_code("invalid_entry", mod.parse_progress_payload, payload(items))

    def test_empty_achievements_is_valid_zero_events(self) -> None:
        raw = payload([])
        events = mod.parse_progress_payload(raw, observed_at_utc=UTC)
        self.assertEqual(events, [])
        self.assertEqual(mod.events_to_jsonl(events), "")
        self.assertEqual(mod.validate_normalized_events(events), 0)
        self.assertEqual(mod.load_normalized_events(b""), [])
        self.assertEqual(mod.load_normalized_events(b" \n\t\r\n"), [])

    def test_entry_and_payload_size_bounds(self) -> None:
        entries = [{"id": str(i), "percentComplete": i % 101} for i in range(1, 257)]
        events = mod.parse_progress_payload(payload(entries), observed_at_utc=UTC)
        self.assertEqual(len(events), 256)
        self.assertEqual([event["sequence"] for event in events], list(range(1, 257)))

        too_many = entries + [{"id": "257", "percentComplete": 1}]
        self.assert_code("too_many_entries", mod.parse_progress_payload, payload(too_many))

        base = payload([{"id": "1", "percentComplete": 50}])
        exact = base + b" " * (mod.MAX_PAYLOAD_BYTES - len(base))
        self.assertEqual(len(exact), mod.MAX_PAYLOAD_BYTES)
        self.assertEqual(len(mod.parse_progress_payload(exact)), 1)
        oversized = exact + b" "
        self.assertEqual(len(oversized), mod.MAX_PAYLOAD_BYTES + 1)
        self.assert_code("payload_too_large", mod.parse_progress_payload, oversized)

        self.assertEqual(
            len(mod.parse_progress_payload(bytearray(base), observed_at_utc=UTC)), 1
        )
        self.assertEqual(
            len(mod.parse_progress_payload(memoryview(base), observed_at_utc=UTC)), 1
        )
        for bad in ("not bytes", None, 123, [1, 2]):
            with self.subTest(bad=bad):
                self.assert_code("invalid_input", mod.parse_progress_payload, bad)

    def test_malformed_json_strictness_and_nesting(self) -> None:
        self.assert_code("empty_input", mod.parse_progress_payload, b"")
        self.assert_code("invalid_json", mod.parse_progress_payload, b"   \n")
        self.assert_code("invalid_json", mod.parse_progress_payload, b"\xef\xbb\xbf{}")
        self.assert_code("invalid_utf8", mod.parse_progress_payload, b"\xff\xfe")
        for raw in (
            b"not json",
            b"{'action':'progressUpdate','achievements':[]}",
            b'{"action":"progressUpdate","achievements":[]} trailing',
            b'{"action":"progressUpdate","achievements":[],}',
            b'{"action":"progressUpdate","achievements":[],"x":NaN}',
            b'{"action":"progressUpdate","achievements":[],"x":Infinity}',
            b'{"action":"progressUpdate","achievements":[],"x":-Infinity}',
            b'{"action":"wrong","action":"progressUpdate","achievements":[]}',
            b'{"action":"progressUpdate","achievements":[],"achievements":[]}',
            b"}" * 32 + b"[" * 32 + b"]" * 32 + b"{" * 32,
        ):
            with self.subTest(raw=raw[:70]):
                self.assert_code("invalid_json", mod.parse_progress_payload, raw)

        at_limit = (
            b'{"action":"progressUpdate","achievements":[],"x":'
            + b"[" * 15
            + b"]" * 15
            + b"}"
        )
        self.assertEqual(mod.parse_progress_payload(at_limit), [])
        over_limit = (
            b'{"action":"progressUpdate","achievements":[],"x":'
            + b"[" * 16
            + b"]" * 16
            + b"}"
        )
        self.assert_code("nesting_limit", mod.parse_progress_payload, over_limit)
        self.assert_code("nesting_limit", mod.parse_progress_payload, b"[" * 30_000 + b"]" * 30_000)

    def test_achievement_id_rules(self) -> None:
        accepted = [
            (1, 1),
            ("1", 1),
            (2147483647, 2147483647),
            ("2147483647", 2147483647),
            (1.0, 1),
            (4096.0, 4096),
        ]
        for raw_id, expected_id in accepted:
            with self.subTest(raw_id=raw_id):
                events = mod.parse_progress_payload(
                    payload([{"id": raw_id, "percentComplete": 1}]),
                    observed_at_utc=UTC,
                )
                self.assertEqual(events[0]["achievement_id"], expected_id)

        rejected: list[object] = [
            0,
            -1,
            2147483648,
            1.5,
            1e20,
            True,
            False,
            None,
            "",
            "0",
            "0001",
            "+1",
            "-1",
            " 1",
            "1 ",
            "1.0",
            "abc",
            "2147483648",
            "00000000001",
            "\u0661",
            [],
            {},
        ]
        for raw_id in rejected:
            with self.subTest(raw_id=raw_id):
                self.assert_code(
                    "invalid_achievement_id",
                    mod.parse_progress_payload,
                    payload([{"id": raw_id, "percentComplete": 1}]),
                )
        self.assert_code(
            "invalid_achievement_id",
            mod.parse_progress_payload,
            b'{"action":"progressUpdate","achievements":[{"id":1e999,"percentComplete":1}]}',
        )

    def test_percent_rules(self) -> None:
        cases = [
            (0, 0),
            (100, 100),
            (-5, 0),
            (101, 100),
            (1_000_000, 100),
            (0.0, 0),
            (-0.5, 0),
            (42.9, 42),
            (99.9, 99),
            (99.999, 99),
            (100.0, 100),
            (150.5, 100),
            (1e-9, 0),
        ]
        for value, expected in cases:
            with self.subTest(value=value):
                events = mod.parse_progress_payload(
                    payload([{"id": "1", "percentComplete": value}]),
                    observed_at_utc=UTC,
                )
                self.assertEqual(events[0]["percent"], expected)
                self.assertIs(type(events[0]["percent"]), int)

        for bad in (True, False, None, "50", "100", [], {}, ""):
            with self.subTest(bad=bad):
                self.assert_code(
                    "invalid_percent",
                    mod.parse_progress_payload,
                    payload([{"id": "1", "percentComplete": bad}]),
                )
        self.assert_code(
            "invalid_percent",
            mod.parse_progress_payload,
            b'{"action":"progressUpdate","achievements":[{"id":1,"percentComplete":1e999}]}',
        )

    def test_duplicate_ids_rejected(self) -> None:
        self.assert_code(
            "duplicate_achievement",
            mod.parse_progress_payload,
            payload(
                [
                    {"id": "1", "percentComplete": 10},
                    {"id": 1, "percentComplete": 20},
                ]
            ),
        )
        self.assert_code(
            "invalid_achievement_id",
            mod.parse_progress_payload,
            payload(
                [
                    {"id": "2", "percentComplete": 10},
                    {"id": "02", "percentComplete": 20},
                ]
            ),
        )

    def test_observed_at_utc_validation(self) -> None:
        for good in (None, UTC, "2024-02-29T23:59:59Z", "2026-01-01T00:00:00Z"):
            with self.subTest(good=good):
                self.assertEqual(mod.normalize_observed_at_utc(good), good)

        bad_values: list[object] = [
            "",
            "2026-12-26T20:00:00+00:00",
            "2026-12-26T20:00:00z",
            "2026-12-26t20:00:00Z",
            "2026-12-26 20:00:00Z",
            "2026-12-26T20:00:00.000Z",
            "2026-12-26T20:00Z",
            "2026-02-29T00:00:00Z",
            "2026-13-01T00:00:00Z",
            "2026-00-01T00:00:00Z",
            "2026-12-32T00:00:00Z",
            "2026-12-26T24:00:00Z",
            "2026-12-26T20:60:00Z",
            "2026-12-26T20:00:00Z\n",
            " 2026-12-26T20:00:00Z",
            0,
            True,
            ["2026-12-26T20:00:00Z"],
        ]
        for bad in bad_values:
            with self.subTest(bad=bad):
                self.assert_code(
                    "invalid_observed_at_utc", mod.normalize_observed_at_utc, bad
                )

        raw = payload([{"id": "1", "percentComplete": 10}])
        self.assert_code(
            "invalid_observed_at_utc",
            mod.parse_progress_payload,
            raw,
            observed_at_utc="2026-12-26T20:00:00+00:00",
        )
        self.assert_code(
            "invalid_observed_at_utc",
            mod.parse_progress_payload,
            b"malformed",
            observed_at_utc="bad",
        )

    def test_non_ascii_digit_timestamps_rejected_by_parser(self) -> None:
        raw = payload([{"id": "1", "percentComplete": 10}])
        for timestamp in NON_ASCII_UTC_TIMESTAMPS:
            with self.subTest(timestamp=timestamp):
                self.assert_code(
                    "invalid_observed_at_utc",
                    mod.normalize_observed_at_utc,
                    timestamp,
                )
                self.assert_code(
                    "invalid_observed_at_utc",
                    mod.parse_progress_payload,
                    raw,
                    observed_at_utc=timestamp,
                )
                adapter = mod.AchievementEventAdapter()
                self.assert_code(
                    "invalid_observed_at_utc",
                    adapter.feed,
                    raw,
                    observed_at_utc=timestamp,
                )
                self.assertEqual(adapter.feed(raw, observed_at_utc=UTC)[0]["sequence"], 1)

    def test_errors_never_echo_raw_payload_fields(self) -> None:
        secret = "SYNTHETIC_SECRET_SENTINEL"
        cases: list[tuple[str, bytes]] = [
            (
                "invalid_json",
                b'{"action":"progressUpdate","url":"' + secret.encode() + b'",}',
            ),
            (
                "title_mismatch",
                payload(
                    [{"id": "1", "percentComplete": 10, "note": secret}],
                    titleId="WRONG",
                    authorization=secret,
                ),
            ),
            (
                "invalid_percent",
                payload(
                    [{"id": "1", "percentComplete": "bad", "note": secret}],
                    request_url=secret,
                ),
            ),
            (
                "invalid_achievement_id",
                payload([{"id": "bad", "percentComplete": 10, "note": secret}]),
            ),
        ]
        for expected_code, raw in cases:
            with self.subTest(expected_code=expected_code):
                with self.assertRaises(mod.AchievementError) as caught:
                    mod.parse_progress_payload(raw, observed_at_utc=UTC)
                self.assertEqual(caught.exception.code, expected_code)
                self.assertNotIn(secret, str(caught.exception))
                self.assertNotIn("WRONG", str(caught.exception))


class AdapterTests(BaseCase):
    def test_adapter_monotonic_suppression_and_sequences(self) -> None:
        adapter = mod.AchievementEventAdapter()
        first = adapter.feed(
            payload(
                [
                    {"id": "1", "percentComplete": 10},
                    {"id": "2", "percentComplete": 50},
                ]
            ),
            observed_at_utc=UTC,
        )
        self.assertEqual(
            [(e["achievement_id"], e["percent"], e["sequence"]) for e in first],
            [(1, 10, 1), (2, 50, 2)],
        )

        self.assertEqual(
            adapter.feed(
                payload(
                    [
                        {"id": "2", "percentComplete": 50},
                        {"id": "1", "percentComplete": 5},
                    ]
                ),
                observed_at_utc=UTC_LATER,
            ),
            [],
        )

        second = adapter.feed(
            payload(
                [
                    {"id": "1", "percentComplete": 11},
                    {"id": "2", "percentComplete": 49},
                    {"id": "3", "percentComplete": 0},
                ]
            ),
            observed_at_utc=UTC_LATER,
        )
        self.assertEqual(
            [(e["achievement_id"], e["percent"], e["sequence"]) for e in second],
            [(1, 11, 3), (3, 0, 4)],
        )
        self.assertTrue(all(e["observed_at_utc"] == UTC_LATER for e in second))

        third = adapter.feed(
            payload(
                [
                    {"id": "1", "percentComplete": 100},
                    {"id": "2", "percentComplete": 100},
                    {"id": "3", "percentComplete": 1},
                ]
            ),
            observed_at_utc=UTC_LATER,
        )
        self.assertEqual([e["sequence"] for e in third], [5, 6, 7])
        self.assertEqual(
            adapter.feed(payload([]), observed_at_utc=UTC_LATER),
            [],
        )
        self.assertEqual(
            adapter.feed(
                payload([{"id": "1", "percentComplete": 100}]),
                observed_at_utc=UTC_LATER,
            ),
            [],
        )

    def test_adapter_sequence_start_and_rejections_preserve_state(self) -> None:
        adapter = mod.AchievementEventAdapter(sequence_start=0)
        self.assertEqual(adapter.feed(payload([]), observed_at_utc=UTC), [])
        first = adapter.feed(
            payload([{"id": "1", "percentComplete": 10}]),
            observed_at_utc=UTC,
        )
        self.assertEqual(first[0]["sequence"], 0)

        for bad_feed in (
            b"not json",
            payload([{"id": "1", "percentComplete": 20}], titleId="wrong"),
            payload(
                [
                    {"id": "1", "percentComplete": 20},
                    {"id": "1", "percentComplete": 30},
                ]
            ),
        ):
            with self.subTest(bad_feed=bad_feed[:50]):
                with self.assertRaises(mod.AchievementError):
                    adapter.feed(bad_feed, observed_at_utc=UTC)

        self.assert_code(
            "invalid_observed_at_utc",
            adapter.feed,
            payload([{"id": "1", "percentComplete": 20}]),
            observed_at_utc="bad",
        )

        after = adapter.feed(
            payload([{"id": "1", "percentComplete": 20}]),
            observed_at_utc=UTC_LATER,
        )
        self.assertEqual(
            [(e["achievement_id"], e["percent"], e["sequence"]) for e in after],
            [(1, 20, 1)],
        )
        self.assertEqual(
            adapter.feed(
                payload([{"id": "1", "percentComplete": 19}]),
                observed_at_utc=UTC_LATER,
            ),
            [],
        )

        for bad_start in (-1, True, 1.0, "0", None):
            with self.subTest(bad_start=bad_start):
                self.assert_code(
                    "invalid_sequence",
                    mod.AchievementEventAdapter,
                    sequence_start=bad_start,
                )

    def test_adapter_emits_strict_increases_only(self) -> None:
        adapter = mod.AchievementEventAdapter()
        emitted: list[dict[str, object]] = []
        for percent in (50, 50, 49, 51, 100, 99, 100):
            emitted.extend(
                adapter.feed(
                    payload([{"id": "7", "percentComplete": percent}]),
                    observed_at_utc=UTC,
                )
            )
        self.assertEqual(
            [(e["achievement_id"], e["percent"], e["sequence"]) for e in emitted],
            [(7, 50, 1), (7, 51, 2), (7, 100, 3)],
        )
        mod.validate_normalized_events(emitted)


class NormalizedValidatorTests(BaseCase):
    def test_roundtrip_array_object_jsonl(self) -> None:
        events = [
            valid_event(achievement_id=1, percent=10, sequence=1),
            valid_event(achievement_id=2, percent=100, sequence=2, observed_at_utc=None),
        ]
        jsonl = mod.events_to_jsonl(events)
        self.assertEqual(mod.load_normalized_events(jsonl.encode()), events)
        self.assertEqual(
            mod.load_normalized_events(json.dumps(events, separators=(",", ":")).encode()),
            events,
        )
        single = valid_event(achievement_id=1, percent=10, sequence=1)
        self.assertEqual(
            mod.load_normalized_events(json.dumps(single).encode()),
            [single],
        )
        no_seq = valid_event()
        no_seq.pop("sequence")
        self.assertEqual(
            mod.load_normalized_events(json.dumps([no_seq]).encode()),
            [no_seq],
        )
        self.assertEqual(mod.validate_normalized_events(tuple(events)), 2)
        self.assertEqual(mod.validate_normalized_events(iter(events)), 2)
        self.assertEqual(mod.events_to_jsonl(iter(events)), jsonl)
        self.assertEqual(mod.events_to_jsonl([]), "")

    def test_schema_keys_and_values(self) -> None:
        base = valid_event()
        for key in (
            "schema",
            "title_id",
            "achievement_id",
            "percent",
            "observed_at_utc",
            "source",
        ):
            event = dict(base)
            del event[key]
            with self.subTest(missing=key):
                self.assert_code("invalid_event", mod.validate_normalized_events, [event])

        for extra_key, extra_value in (
            ("url", "SYNTHETIC_URL"),
            ("token", "SYNTHETIC_TOKEN"),
            ("headers", {"authorization": "SYNTHETIC_HEADER"}),
            ("note", "SYNTHETIC_NOTE"),
        ):
            event = dict(base)
            event[extra_key] = extra_value
            with self.subTest(extra=extra_key):
                self.assert_code("invalid_event", mod.validate_normalized_events, [event])

        bad_fields: list[tuple[str, object]] = [
            ("schema", 0),
            ("schema", 2),
            ("schema", "1"),
            ("schema", True),
            ("title_id", "7952987a"),
            ("title_id", "7952987B"),
            ("title_id", 2035456122),
            ("achievement_id", 0),
            ("achievement_id", -1),
            ("achievement_id", 2147483648),
            ("achievement_id", "1"),
            ("achievement_id", 1.0),
            ("achievement_id", True),
            ("percent", -1),
            ("percent", 101),
            ("percent", 1.0),
            ("percent", "1"),
            ("percent", True),
            ("source", "lmb"),
            ("source", "engine_local "),
            ("source", None),
            ("source", 1),
        ]
        for field, value in bad_fields:
            with self.subTest(field=field, value=value):
                self.assert_code(
                    "invalid_event",
                    mod.validate_normalized_events,
                    [valid_event(**{field: value})],
                )

        for bad_time in (
            "",
            "2026-12-26T20:00:00+00:00",
            "2026-12-26T20:00:00.0Z",
            "2026-02-29T00:00:00Z",
            0,
            True,
        ):
            with self.subTest(bad_time=bad_time):
                self.assert_code(
                    "invalid_observed_at_utc",
                    mod.validate_normalized_events,
                    [valid_event(observed_at_utc=bad_time)],
                )

        for bad_iterable in (None, "x", b"x", {"schema": 1}, 123):
            with self.subTest(bad_iterable=bad_iterable):
                self.assert_code("invalid_event", mod.validate_normalized_events, bad_iterable)
        self.assert_code("invalid_event", mod.validate_normalized_events, [None])
        self.assert_code("invalid_event", mod.validate_normalized_events, ["not dict"])

    def test_sequence_monotonicity(self) -> None:
        for sequence in (-1, "1", 1.0, True, False, None):
            with self.subTest(sequence=sequence):
                self.assert_code(
                    "invalid_sequence",
                    mod.validate_normalized_events,
                    [valid_event(sequence=sequence)],
                )

        equal_seq = [
            valid_event(achievement_id=1, percent=10, sequence=1),
            valid_event(achievement_id=2, percent=10, sequence=1),
        ]
        self.assert_code("sequence_order", mod.validate_normalized_events, equal_seq)
        decreasing_seq = [
            valid_event(achievement_id=1, percent=10, sequence=2),
            valid_event(achievement_id=2, percent=10, sequence=1),
        ]
        self.assert_code("sequence_order", mod.validate_normalized_events, decreasing_seq)
        middle = valid_event(achievement_id=2, percent=10)
        middle.pop("sequence")
        mixed = [
            valid_event(achievement_id=1, percent=10, sequence=5),
            middle,
            valid_event(achievement_id=3, percent=10, sequence=5),
        ]
        self.assert_code("sequence_order", mod.validate_normalized_events, mixed)

        no_seq = valid_event()
        no_seq.pop("sequence")
        self.assertEqual(
            mod.validate_normalized_events(
                [
                    dict(no_seq, achievement_id=1, percent=10),
                    dict(no_seq, achievement_id=2, percent=0),
                ]
            ),
            2,
        )

    def test_percent_monotonicity(self) -> None:
        repeat = [
            valid_event(achievement_id=1, percent=10, sequence=1),
            valid_event(achievement_id=1, percent=10, sequence=2),
        ]
        self.assertEqual(mod.validate_normalized_events(repeat), 2)
        other_id = [
            valid_event(achievement_id=1, percent=10, sequence=1),
            valid_event(achievement_id=2, percent=0, sequence=2),
        ]
        self.assertEqual(mod.validate_normalized_events(other_id), 2)
        increase = [
            valid_event(achievement_id=1, percent=10, sequence=1),
            valid_event(achievement_id=1, percent=11, sequence=2),
        ]
        self.assertEqual(mod.validate_normalized_events(increase), 2)
        regression = [
            valid_event(achievement_id=1, percent=10, sequence=1),
            valid_event(achievement_id=1, percent=9, sequence=2),
        ]
        self.assert_code("percent_regression", mod.validate_normalized_events, regression)

    def test_event_count_and_input_size_bounds(self) -> None:
        def event_stream(count: int) -> list[dict[str, object]]:
            return [
                valid_event(achievement_id=1, percent=0, sequence=index)
                for index in range(count)
            ]

        self.assertEqual(mod.validate_normalized_events(event_stream(4096)), 4096)
        self.assert_code("too_many_events", mod.validate_normalized_events, event_stream(4097))

        exact_ws = b" " * mod.MAX_NORMALIZED_INPUT_BYTES
        self.assertEqual(mod.load_normalized_events(exact_ws), [])
        oversized_ws = b" " * (mod.MAX_NORMALIZED_INPUT_BYTES + 1)
        self.assert_code("input_too_large", mod.load_normalized_events, oversized_ws)
        self.assert_code("invalid_input", mod.load_normalized_events, "text")

        jsonl_events = [valid_event(achievement_id=1, percent=0, sequence=i) for i in range(4097)]
        # Keep this in-memory JSONL under the 1 MiB input bound while >4096 events.
        raw_many = mod.events_to_jsonl(jsonl_events[:4096]).encode()
        self.assertLessEqual(len(raw_many), mod.MAX_NORMALIZED_INPUT_BYTES)
        self.assertEqual(len(mod.load_normalized_events(raw_many)), 4096)
        one_more_line = mod.events_to_jsonl(jsonl_events[4096:4097]).encode()
        self.assert_code(
            "too_many_events",
            mod.load_normalized_events,
            raw_many + one_more_line,
        )

    def test_non_ascii_digit_timestamps_rejected_by_validator_and_loader(self) -> None:
        for timestamp in NON_ASCII_UTC_TIMESTAMPS:
            with self.subTest(timestamp=timestamp):
                event = valid_event(observed_at_utc=timestamp)
                self.assert_code(
                    "invalid_observed_at_utc",
                    mod.validate_normalized_events,
                    [event],
                )
                self.assert_code(
                    "invalid_observed_at_utc",
                    mod.events_to_jsonl,
                    [event],
                )
                raw = json.dumps(event, separators=(",", ":")).encode("utf-8")
                self.assert_code(
                    "invalid_observed_at_utc",
                    mod.load_normalized_events,
                    raw,
                )
                self.assert_code(
                    "invalid_observed_at_utc",
                    mod.load_normalized_events,
                    raw + b"\n",
                )

    def test_load_formats_and_malformed_inputs(self) -> None:
        good_line = json.dumps(valid_event(), separators=(",", ":")).encode() + b"\n"
        self.assertEqual(mod.load_normalized_events(b"\n" + good_line + b"\r\n"), [valid_event()])
        self.assertEqual(mod.load_normalized_events(b"[]"), [])
        self.assertEqual(mod.load_normalized_events(b" [ ] "), [])

        for raw, code in (
            (b"[{]", "invalid_json"),
            (b"{", "invalid_json"),
            (b'"hello"', "invalid_event"),
            (b"1", "invalid_event"),
            (b"true", "invalid_event"),
            (b"{}\n", "invalid_event"),
            (good_line + b"not-json\n", "invalid_json"),
            (good_line + b"123\n", "invalid_event"),
            (b"\xef\xbb\xbf[]", "invalid_json"),
            (b"\xff", "invalid_utf8"),
        ):
            with self.subTest(raw=raw[:50]):
                self.assert_code(code, mod.load_normalized_events, raw)

        bad_extra = dict(valid_event())
        bad_extra["url"] = "SYNTHETIC_URL"
        raw_extra = json.dumps(bad_extra, separators=(",", ":")).encode()
        self.assert_code("invalid_event", mod.load_normalized_events, raw_extra)


class CliTests(BaseCase):
    def run_cli(
        self,
        args: list[str],
        *,
        stdin: bytes = b"",
    ) -> subprocess.CompletedProcess[bytes]:
        return subprocess.run(
            [sys.executable, "-B", str(SCRIPT), *args],
            input=stdin,
            capture_output=True,
            timeout=20,
        )

    def test_cli_parse_fixture_and_stdin(self) -> None:
        expected_events = mod.parse_progress_payload(
            FIXTURE.read_bytes(), observed_at_utc=UTC, sequence_start=1
        )
        expected_jsonl = mod.events_to_jsonl(expected_events)

        from_file = self.run_cli(
            [
                "parse-progress",
                "--input",
                str(FIXTURE),
                "--observed-at-utc",
                UTC,
                "--sequence-start",
                "1",
            ]
        )
        self.assertEqual(from_file.returncode, 0)
        self.assertEqual(from_file.stderr, b"")
        self.assertEqual(from_file.stdout, expected_jsonl.encode("utf-8"))
        for sentinel in (
            b"SYNTHETIC_HEADER_SENTINEL",
            b"SYNTHETIC_PAYLOAD_SENTINEL",
            b"SYNTHETIC_ENTRY_SENTINEL",
            b"RAW_URL_SENTINEL",
        ):
            self.assertNotIn(sentinel, from_file.stdout)
            self.assertNotIn(sentinel, from_file.stderr)

        raw = payload([{"id": "1", "percentComplete": 25}])
        from_stdin = self.run_cli(
            ["parse-progress", "--observed-at-utc", UTC, "--sequence-start", "0"],
            stdin=raw,
        )
        self.assertEqual(from_stdin.returncode, 0)
        self.assertEqual(from_stdin.stderr, b"")
        self.assertEqual(
            from_stdin.stdout.decode("utf-8"),
            '{"schema":1,"title_id":"7952987A","achievement_id":1,"percent":25,'
            f'"observed_at_utc":"{UTC}","sequence":0,"source":"engine_local"}}\n',
        )

        null_time = self.run_cli(["parse-progress"], stdin=raw)
        self.assertEqual(null_time.returncode, 0)
        self.assertIn(b'"observed_at_utc":null', null_time.stdout)

    def test_cli_parse_zero_events_roundtrip(self) -> None:
        zero_raw = payload([])
        parsed = self.run_cli(["parse-progress", "--observed-at-utc", UTC], stdin=zero_raw)
        self.assertEqual(parsed.returncode, 0)
        self.assertEqual(parsed.stderr, b"")
        self.assertEqual(parsed.stdout, b"")
        validated = self.run_cli(["validate-events"], stdin=parsed.stdout)
        self.assertEqual(validated.returncode, 0)
        self.assertEqual(validated.stderr, b"")
        self.assertEqual(validated.stdout, b'{"schema":1,"valid":true,"events":0}\n')

    def test_cli_parse_errors_are_bounded_and_do_not_echo(self) -> None:
        secret = "SYNTHETIC_CLI_SECRET"
        invalid = ('{"action":"progressUpdate","url":"' + secret + '",').encode()
        bad = self.run_cli(["parse-progress"], stdin=invalid)
        self.assertEqual(bad.returncode, 2)
        self.assertEqual(bad.stdout, b"")
        self.assertEqual(bad.stderr, b"error: invalid_json\n")
        self.assertNotIn(secret.encode(), bad.stderr)

        bad_time = self.run_cli(
            ["parse-progress", "--observed-at-utc", "not-utc"], stdin=payload([])
        )
        self.assertEqual(bad_time.returncode, 2)
        self.assertEqual(bad_time.stderr, b"error: invalid_observed_at_utc\n")

        bad_seq = self.run_cli(["parse-progress", "--sequence-start", "-1"], stdin=payload([]))
        self.assertEqual(bad_seq.returncode, 2)
        self.assertEqual(bad_seq.stderr, b"error: invalid_sequence\n")

        missing = self.run_cli(["parse-progress", "--input", str(HERE / "does-not-exist.json")])
        self.assertEqual(missing.returncode, 2)
        self.assertEqual(missing.stdout, b"")
        self.assertEqual(missing.stderr, b"error: input_unavailable\n")

        with tempfile.TemporaryDirectory() as temp_dir:
            big = Path(temp_dir) / "oversized.json"
            big.write_bytes(b" " * (mod.MAX_PAYLOAD_BYTES + 5))
            oversized = self.run_cli(["parse-progress", "--input", str(big)])
            self.assertEqual(oversized.returncode, 2)
            self.assertEqual(oversized.stdout, b"")
            self.assertEqual(oversized.stderr, b"error: payload_too_large\n")

    def test_cli_validate_events(self) -> None:
        events = mod.parse_progress_payload(
            FIXTURE.read_bytes(), observed_at_utc=UTC, sequence_start=1
        )
        jsonl = mod.events_to_jsonl(events).encode("utf-8")
        ok = self.run_cli(["validate-events"], stdin=jsonl)
        self.assertEqual(ok.returncode, 0)
        self.assertEqual(ok.stderr, b"")
        self.assertEqual(ok.stdout, b'{"schema":1,"valid":true,"events":5}\n')

        empty = self.run_cli(["validate-events"], stdin=b"")
        self.assertEqual(empty.returncode, 0)
        self.assertEqual(empty.stdout, b'{"schema":1,"valid":true,"events":0}\n')

        bad_event = dict(valid_event(sequence=1))
        bad_event["url"] = "SYNTHETIC_URL"
        raw_bad = json.dumps([bad_event], separators=(",", ":")).encode()
        bad = self.run_cli(["validate-events"], stdin=raw_bad)
        self.assertEqual(bad.returncode, 2)
        self.assertEqual(bad.stdout, b"")
        self.assertEqual(bad.stderr, b"error: invalid_event\n")
        self.assertNotIn(b"SYNTHETIC_URL", bad.stderr)

        out_of_order = [
            valid_event(achievement_id=1, percent=10, sequence=2),
            valid_event(achievement_id=2, percent=10, sequence=1),
        ]
        raw_order = json.dumps(out_of_order, separators=(",", ":")).encode()
        bad_order = self.run_cli(["validate-events"], stdin=raw_order)
        self.assertEqual(bad_order.returncode, 2)
        self.assertEqual(bad_order.stderr, b"error: sequence_order\n")

        bad_json = self.run_cli(["validate-events"], stdin=b"{not-json")
        self.assertEqual(bad_json.returncode, 2)
        self.assertEqual(bad_json.stderr, b"error: invalid_json\n")

        with tempfile.TemporaryDirectory() as temp_dir:
            big = Path(temp_dir) / "oversized-normalized.jsonl"
            big.write_bytes(b" " * (mod.MAX_NORMALIZED_INPUT_BYTES + 1))
            oversized = self.run_cli(["validate-events", "--input", str(big)])
            self.assertEqual(oversized.returncode, 2)
            self.assertEqual(oversized.stdout, b"")
            self.assertEqual(oversized.stderr, b"error: input_too_large\n")


class OfflineAndHygieneTests(BaseCase):
    def test_module_is_offline_standard_library_only(self) -> None:
        source = SCRIPT.read_text(encoding="utf-8")
        tree = ast.parse(source)
        imported: set[str] = set()
        for node in ast.walk(tree):
            if isinstance(node, ast.Import):
                imported.update(alias.name.split(".")[0] for alias in node.names)
            elif isinstance(node, ast.ImportFrom):
                if node.module:
                    imported.add(node.module.split(".")[0])
        self.assertEqual(
            imported,
            {
                "__future__",
                "argparse",
                "datetime",
                "json",
                "math",
                "pathlib",
                "re",
                "sys",
                "typing",
            },
        )
        lowered = source.lower()
        for forbidden in (
            "socket",
            "urllib",
            "requests",
            "http://",
            "https://",
            "subprocess",
            "logging",
            "os.system",
            "eval(",
            "exec(",
            "__import__",
            "urlopen",
            "winhttp",
            "wininet",
        ):
            self.assertNotIn(forbidden, lowered)
        self.assertEqual(source.count('.open("rb")'), 1)
        self.assertNotIn('.open("w', source)
        self.assertNotIn('.open("a', source)
        self.assertEqual(mod.TITLE_ID, "7952987A")
        self.assertEqual(mod.TITLE_ID_NUMERIC, 2035456122)
        self.assertEqual(mod.SOURCE, "engine_local")
        self.assertEqual(mod.SCHEMA, 1)
        self.assertEqual(mod.MAX_ACHIEVEMENT_ID, 2147483647)
        self.assertEqual(mod.MAX_PAYLOAD_BYTES, 64 * 1024)

    def test_fixtures_are_minimal_synthetic_only(self) -> None:
        files = sorted(path.relative_to(FIXTURES_DIR).as_posix() for path in FIXTURES_DIR.rglob("*") if path.is_file())
        self.assertEqual(files, ["README.md", "valid-progress-update.json"])
        raw = FIXTURE.read_bytes()
        self.assertIn(b"SYNTHETIC_", raw)
        for forbidden in (
            b"unlocked_at",
            b"imported",
            b"seeded_quiet_import",
            b"LarpMoreBetter",
            b"E:\\\\Games",
            b"LMB",
            b"7952987A",
        ):
            self.assertNotIn(forbidden, raw)
        self.assertNotIn(b"LarpMoreBetter", (FIXTURES_DIR / "README.md").read_bytes())


if __name__ == "__main__":
    unittest.main()
