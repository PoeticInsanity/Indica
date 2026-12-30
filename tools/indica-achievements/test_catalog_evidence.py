#!/usr/bin/env python3
# Copyright (C) 2026 the Coroq contributors and Indica contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Offline synthetic tests for tools/indica-achievements/catalog_evidence.py.

The tests use only invented synthetic catalog entries/docs and disposable temp
files. They never read the real Suspect/LMB/Coroq sources, live data, network
or external processes.
"""
from __future__ import annotations

import ast
import contextlib
import hashlib
import importlib.util
import io
import json
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCRIPT = HERE / "catalog_evidence.py"

_spec = importlib.util.spec_from_file_location("catalog_evidence_under_test", SCRIPT)
assert _spec is not None and _spec.loader is not None
mod = importlib.util.module_from_spec(_spec)
sys.modules[_spec.name] = mod
_spec.loader.exec_module(mod)

TIER_TAG = {"Bronze": 0, "Silver": 1, "Gold": 2, "Mythic": 3}
TARGETS = {
    13: 100,
    14: 250,
    15: 9,
    16: 42,
    17: 14,
    18: 20,
    24: 8,
    27: 18,
    29: 3,
    30: 100,
    31: 50,
    34: 100,
    39: 5,
    41: 52,
    42: 9,
    47: 500,
    51: 250_000,
    52: 100_000,
    53: 8,
    54: 10,
}


def synthetic_entries() -> list[dict[str, object]]:
    entries: list[dict[str, object]] = []
    for entry_id in range(1, 55):
        if entry_id <= 46:
            tier = "Bronze"
            gamerscore = 20 if entry_id <= 10 else 10
        elif entry_id <= 52:
            tier = "Silver"
            gamerscore = 40
        else:
            tier = "Gold"
            gamerscore = 100
        entries.append(
            {
                "id": entry_id,
                "title": f"Synthetic Entry {entry_id}",
                "description": f"Synthetic clean-room summary {entry_id}.",
                "gamerscore": gamerscore,
                "tier": tier,
                "max_value": TARGETS.get(entry_id, 1),
                "hidden": entry_id <= 12 or entry_id in (45, 46),
            }
        )
    entries.append(
        {
            "id": 1000,
            "title": "Synthetic Completion",
            "description": "Unlock all 54 synthetic base entries.",
            "gamerscore": 0,
            "tier": "Mythic",
            "max_value": 54,
            "hidden": False,
        }
    )
    return entries


def fnv_reference(entries: list[dict[str, object]]) -> int:
    h = 0xCBF29CE484222325
    for entry in entries:
        title = str(entry["title"]).encode("utf-8")
        description = str(entry["description"]).encode("utf-8")
        chunks = [
            int(entry["id"]).to_bytes(4, "little"),
            int(entry["gamerscore"]).to_bytes(4, "little"),
            bytes((TIER_TAG[str(entry["tier"])], 1 if entry["hidden"] else 0)),
            int(entry["max_value"]).to_bytes(4, "little"),
            len(title).to_bytes(4, "little"),
            title,
            len(description).to_bytes(4, "little"),
            description,
        ]
        for chunk in chunks:
            for byte in chunk:
                h = ((h ^ byte) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return h


def engine_catalog_source(
    entries: list[dict[str, object]] | None = None,
    *,
    fnv: int | None = None,
    include_fnv: bool = True,
    provenance: bool = True,
    title_present: bool = True,
    verified_target_override: tuple[int, int] | None = None,
) -> str:
    rows = entries if entries is not None else synthetic_entries()
    lines: list[str] = []
    if provenance:
        lines.extend(
            [
                "//! Clean-room achievement metadata catalog and user TSV override support.",
                "//! Built-in titles and descriptions are original clean-room English summaries.",
                "//! Numeric denominators match IDs 1..=54 plus synthetic completion award 1000.",
            ]
        )
    else:
        lines.append("//! Synthetic fixture without provenance statements.")
    if title_present:
        lines.append("pub const PRIMARY_TITLE_IDS: &[u32] = &[0x7952_987A, 0x2053_159A];")
    lines.extend(
        [
            "pub const PLATINUM_ID: u32 = 1000;",
            "pub const BASE_COUNT: u32 = 54;",
            "const BUILTIN_CATALOG: [StaticEntry; 55] = [",
        ]
    )
    for entry in rows:
        entry_id = int(entry["id"])
        id_token = "PLATINUM_ID" if entry_id == 1000 else str(entry_id)
        max_token = (
            "BASE_COUNT"
            if entry_id == 1000 and int(entry["max_value"]) == 54
            else str(int(entry["max_value"]))
        )
        hidden = "true" if entry["hidden"] else "false"
        lines.append(
            "    entry({}, {}, {}, {}, AchievementTier::{}, {}, {}),".format(
                id_token,
                json.dumps(entry["title"]),
                json.dumps(entry["description"]),
                int(entry["gamerscore"]),
                entry["tier"],
                max_token,
                hidden,
            )
        )
    lines.append("];")
    lines.append("// Clean-room 55-entry catalog with synthetic completion edge.")
    if include_fnv:
        value = fnv_reference(rows) if fnv is None else fnv
        lines.append(f"pub const CANONICAL_CATALOG_FNV1A_64: u64 = 0x{value:016x};")
    pairs = [(entry_id, TARGETS[entry_id]) for entry_id in sorted(TARGETS)]
    if verified_target_override is not None:
        pairs[0] = verified_target_override
    pair_text = ", ".join(f"({entry_id}, {target})" for entry_id, target in pairs)
    lines.append(f"let verified_targets: &[(u32, u32)] = &[{pair_text}];")
    return "\n".join(lines) + "\n"


def launcher_catalog_source(
    entries: list[dict[str, object]] | None = None,
    *,
    provenance: bool = True,
    fnv: int | None = None,
) -> str:
    rows = entries if entries is not None else synthetic_entries()
    lines: list[str] = []
    if provenance:
        lines.extend(
            [
                "// SPDX-License-Identifier: GPL-3.0-or-later",
                "//! The game's achievements: titles and descriptions written for the engine (its",
                "//! catalog.rs, GPL-3.0-or-later), not the game's own. This list is that one.",
            ]
        )
    else:
        lines.append("//! Synthetic launcher fixture without provenance statement.")
    lines.extend(
        [
            "pub const BASE: u32 = 54;",
            "pub const ALL_DONE: u32 = 1000;",
            "pub const LIST: [Fixed; 55] = [",
        ]
    )
    for entry in rows:
        entry_id = int(entry["id"])
        id_token = "ALL_DONE" if entry_id == 1000 else str(entry_id)
        max_token = (
            "BASE"
            if entry_id == 1000 and int(entry["max_value"]) == 54
            else str(int(entry["max_value"]))
        )
        hidden = "true" if entry["hidden"] else "false"
        lines.append(
            "    entry({}, {}, {}, {}, {}, {}, {}),".format(
                id_token,
                json.dumps(entry["title"]),
                json.dumps(entry["description"]),
                int(entry["gamerscore"]),
                entry["tier"],
                max_token,
                hidden,
            )
        )
    lines.append("];")
    value = fnv_reference(rows) if fnv is None else fnv
    if fnv is not None:
        lines.append(f"pub const UNUSED_FNV: u64 = 0x{value:016x};")
    return "\n".join(lines) + "\n"


def support_docs() -> list[object]:
    return [
        mod.make_source(
            "root_readme",
            "synthetic/root/README.md",
            b"GPL-3.0-or-later\n\n### License and notices\nNo affiliation.\n",
        ),
        mod.make_source(
            "root_license",
            "synthetic/root/LICENSE",
            b"GNU GENERAL PUBLIC LICENSE\nVersion 3, 29 June 2007\n",
        ),
        mod.make_source(
            "engine_notice",
            "synthetic/engine/NOTICE.md",
            b"GPL-3.0-or-later\nModified larp-more-better v0.8.1\nSee CREDITS.md.\n",
        ),
        mod.make_source(
            "launcher_notice",
            "synthetic/launcher/NOTICE.md",
            b"GPL-3.0-or-later\n## Ported code\nachievements/catalog.rs\n",
        ),
        mod.make_source(
            "engine_upstream_credits",
            "synthetic/engine/docs/upstream/CREDITS.md",
            b"# Credits and Build Lineage\nlarp-frontier\nlarp-more-better\n",
        ),
    ]


def base_docs() -> tuple[object, object]:
    entries = synthetic_entries()
    engine = mod.make_source(
        "engine_catalog",
        "synthetic/engine/catalog.rs",
        engine_catalog_source(entries).encode("utf-8"),
    )
    launcher = mod.make_source(
        "launcher_catalog",
        "synthetic/launcher/catalog.rs",
        launcher_catalog_source(entries).encode("utf-8"),
    )
    return engine, launcher


class BaseCase(unittest.TestCase):
    def assert_code(self, code: str, func: object, *args: object, **kwargs: object) -> None:
        with self.assertRaises(mod.CatalogEvidenceError) as caught:  # type: ignore[attr-defined]
            func(*args, **kwargs)  # type: ignore[operator]
        self.assertEqual(caught.exception.code, code)
        self.assertNotIn("SYNTHETIC_", str(caught.exception))


class CatalogParserTests(BaseCase):
    def test_parse_engine_and_launcher_tables_and_constants(self) -> None:
        engine = mod.parse_catalog_text(engine_catalog_source())
        launcher = mod.parse_catalog_text(launcher_catalog_source())
        self.assertEqual(len(engine.entries), 55)
        self.assertEqual(len(launcher.entries), 55)
        self.assertEqual(engine.constants["PLATINUM_ID"], 1000)
        self.assertEqual(engine.constants["BASE_COUNT"], 54)
        self.assertEqual(launcher.constants["BASE"], 54)
        self.assertEqual(launcher.constants["ALL_DONE"], 1000)
        self.assertEqual(engine.declared_fnv1a_64, fnv_reference(synthetic_entries()))
        self.assertIsNone(launcher.declared_fnv1a_64)
        self.assertEqual(len(engine.verified_targets), 20)
        self.assertTrue(engine.has_title_presence)
        for parsed in (engine, launcher):
            self.assertEqual([item.id for item in parsed.entries[:54]], list(range(1, 55)))
            self.assertEqual(parsed.entries[54].id, 1000)
            self.assertEqual(parsed.entries[54].max_value, 54)
            self.assertEqual(parsed.entries[54].tier, "Mythic")
            self.assertEqual(parsed.entries[54].gamerscore, 0)
            self.assertFalse(parsed.entries[54].hidden)

    def test_rust_string_unescape(self) -> None:
        source = (
            'const ONLY: u32 = 1;\n'
            'entry(1, "A \\"quoted\\" title", "Line\\nTwo\\tEnd", 10, '
            'AchievementTier::Bronze, ONLY, true),\n'
        )
        parsed = mod.parse_catalog_text(source)
        self.assertEqual(len(parsed.entries), 1)
        self.assertEqual(parsed.entries[0].title, 'A "quoted" title')
        self.assertEqual(parsed.entries[0].description, "Line\nTwo\tEnd")
        self.assertEqual(parsed.entries[0].max_value, 1)

    def test_parse_rejections_are_bounded_and_safe(self) -> None:
        self.assert_code("empty_catalog", mod.parse_catalog_text, "// no entries\n")
        self.assert_code(
            "invalid_entry_syntax",
            mod.parse_catalog_text,
            'entry(1, "missing fields", 10, Bronze, 1, true),\n',
        )
        self.assert_code(
            "invalid_entry_syntax",
            mod.parse_catalog_text,
            'entry(1, "bad escape \\q", "desc", 10, Bronze, 1, true),\n',
        )
        self.assert_code(
            "unknown_constant",
            mod.parse_catalog_text,
            'entry(UNKNOWN, "title", "desc", 10, Bronze, 1, true),\n',
        )
        self.assert_code(
            "invalid_entry_id",
            mod.parse_catalog_text,
            'entry(0, "title", "desc", 10, Bronze, 1, true),\n',
        )
        self.assert_code(
            "invalid_entry_id",
            mod.parse_catalog_text,
            'entry(2147483648, "title", "desc", 10, Bronze, 1, true),\n',
        )
        self.assert_code(
            "invalid_fingerprint",
            mod.parse_catalog_text,
            'const C: u32 = 1;\nentry(1, "t", "d", 10, Bronze, C, true),\n'
            "pub const CANONICAL_CATALOG_FNV1A_64: u64 = 0x10000000000000000;\n",
        )

    def test_source_boundaries(self) -> None:
        self.assert_code("empty_input", mod.make_source, "x", "p", b"")
        self.assert_code(
            "source_too_large", mod.make_source, "x", "p", b" " * (mod.MAX_SOURCE_BYTES + 1)
        )
        self.assert_code("invalid_utf8", mod.make_source, "x", "p", b"\xff")
        self.assert_code("invalid_source", mod.make_source, "x", "p", b"\xef\xbb\xbftext")
        self.assert_code("invalid_input", mod.make_source, "x", "p", "not bytes")
        too_many = "".join(
            f'entry({index}, "T", "D", 10, Bronze, 1, true),\n' for index in range(1, 130)
        )
        self.assert_code("too_many_entries", mod.parse_catalog_text, too_many)


class AuditTests(BaseCase):
    def test_full_synthetic_audit_evidence(self) -> None:
        engine, launcher = base_docs()
        entries = synthetic_entries()
        fnv = fnv_reference(entries)
        achievements = mod.make_source(
            "achievements_rs",
            "synthetic/engine/achievements.rs",
            b"pub fn apply() { /* synthetic */ }\n// serialization excludes PLATINUM_ID\n",
        )
        coroq = mod.make_source(
            "coroq_xuser",
            "synthetic/coroq/xuser.rs",
            b"pub const E_GAMEUSER_FAILED_TO_GET_TOKEN: HRESULT = 0x8924_5111_u32 as i32;\n"
            b"extern \"system\" fn get_token_and_signature_async() {\n"
            b"    tracing::debug!(url = text(url).unwrap_or_default(), \"offline\");\n"
            b"    xasync::finished(block, (&raw const TOKEN_CALL).cast(), E_GAMEUSER_FAILED_TO_GET_TOKEN)\n"
            b"}\n",
        )
        lmb_json = mod.make_source(
            "lmb_achievements_json",
            "synthetic/lmb/achievements.json",
            b'{"schema":1,"title_id":"7952987A","entries":{"1":{"percent":10},"2":{"percent":20}}}',
        )
        lmb_txt = mod.make_source(
            "lmb_achievements_txt",
            "synthetic/lmb/achievements.txt",
            b"1\t10\n2\t20\n",
        )
        evidence = mod.run_audit(
            engine,
            launcher,
            achievements_doc=achievements,
            support_docs=support_docs(),
            coroq_doc=coroq,
            lmb_json_doc=lmb_json,
            lmb_txt_doc=lmb_txt,
        )
        self.assertEqual(evidence["schema"], "indica.suspect-catalog-evidence.v1")
        self.assertEqual(evidence["contract_title_id"], "7952987A")
        self.assertEqual(evidence["expected_shape"]["base_count"], 54)
        self.assertEqual(evidence["expected_shape"]["local_completion_id"], 1000)

        entries_out = evidence["entries"]
        self.assertEqual(len(entries_out), 54)
        self.assertEqual([entry["id"] for entry in entries_out], list(range(1, 55)))
        self.assertEqual(entries_out[0]["id"], 1)
        self.assertEqual(entries_out[0]["name"], "Synthetic Entry 1")
        self.assertEqual(entries_out[0]["title"], "Synthetic Entry 1")
        self.assertEqual(entries_out[0]["description"], "Synthetic clean-room summary 1.")
        self.assertEqual(entries_out[0]["target"], 1)
        self.assertEqual(entries_out[0]["max_value"], 1)
        self.assertTrue(entries_out[0]["hidden"])
        self.assertEqual(entries_out[0]["tier"], "Bronze")
        self.assertEqual(entries_out[0]["gamerscore"], 20)
        self.assertIsNone(entries_out[0]["category"])
        self.assertIn("synthetic/engine/catalog.rs#L", entries_out[0]["source_ref"])
        self.assertEqual(
            entries_out[0]["provenance_status"], "verified_clean_room_english_summary"
        )
        self.assertFalse(entries_out[0]["original_game_localized_text"])
        self.assertFalse(entries_out[0]["held"])
        self.assertEqual(entries_out[12]["target"], 100)
        self.assertEqual(entries_out[53]["target"], 10)

        completion = evidence["local_completion_entry"]
        self.assertEqual(completion["id"], 1000)
        self.assertEqual(completion["name"], "Synthetic Completion")
        self.assertEqual(completion["description"], "Unlock all 54 synthetic base entries.")
        self.assertEqual(completion["target"], 54)
        self.assertEqual(completion["max_value"], 54)
        self.assertEqual(completion["tier"], "Mythic")
        self.assertEqual(completion["gamerscore"], 0)
        self.assertFalse(completion["hidden"])
        self.assertEqual(completion["role"], "local_completion_derived_record")
        self.assertFalse(completion["base_catalog"])
        self.assertFalse(completion["counts_toward_base_54"])
        self.assertFalse(completion["counts_toward_base_gamerscore"])
        self.assertIn("All 54 base achievements", completion["unlock_condition"])
        self.assertTrue(completion["source_semantics_refs"])
        self.assertEqual(completion["provenance_status"], "verified_clean_room_english_summary")
        self.assertFalse(completion["held"])
        self.assertNotIn("category", completion)
        self.assertNotIn("attribution_ref", completion)

        validation = evidence["validation_summary"]
        self.assertEqual(validation["engine_entry_count_total"], 55)
        self.assertEqual(validation["engine_base_entry_count"], 54)
        self.assertEqual(validation["engine_local_completion_entry_count"], 1)
        self.assertEqual(validation["launcher_entry_count_total"], 55)
        self.assertTrue(validation["base_ids_contiguous_1_to_54"])
        self.assertTrue(validation["all_ids_unique"])
        self.assertTrue(validation["completion_separate_from_base_54"])
        self.assertTrue(validation["all_names_non_empty"])
        self.assertTrue(validation["all_descriptions_non_empty"])
        self.assertTrue(validation["all_targets_positive"])
        self.assertTrue(validation["engine_launcher_field_parity"])
        self.assertEqual(validation["engine_declared_fnv1a_64"], f"0x{fnv:016x}")
        self.assertEqual(validation["engine_computed_fnv1a_64"], f"0x{fnv:016x}")
        self.assertTrue(validation["engine_fnv_parity"])
        self.assertEqual(validation["launcher_computed_fnv1a_64"], f"0x{fnv:016x}")
        self.assertTrue(validation["launcher_fnv_matches_engine"])
        self.assertEqual(validation["engine_verified_targets_checked"], 20)
        self.assertTrue(validation["engine_verified_targets_passed"])
        self.assertEqual(
            validation["base_tier_counts"], {"Bronze": 46, "Silver": 6, "Gold": 2, "Mythic": 0}
        )
        self.assertEqual(
            validation["base_tier_gamerscore_sums"],
            {"Bronze": 560, "Silver": 240, "Gold": 200, "Mythic": 0},
        )
        self.assertEqual(validation["base_total_gamerscore"], 1000)
        self.assertEqual(validation["all_tier_counts"]["Mythic"], 1)
        self.assertEqual(validation["all_catalog_total_gamerscore"], 1000)
        self.assertEqual(validation["local_completion_tier"], "Mythic")
        self.assertEqual(validation["local_completion_gamerscore"], 0)
        self.assertEqual(validation["local_completion_target"], 54)
        self.assertEqual(validation["hidden_base_ids"], list(range(1, 13)) + [45, 46])
        self.assertEqual(validation["hidden_base_count"], 14)
        self.assertEqual(validation["target_min"], 1)
        self.assertEqual(validation["target_max"], 250_000)
        self.assertTrue(validation["all_entries_provenance_verified"])
        self.assertEqual(validation["held_entry_ids"], [])
        self.assertEqual(validation["provenance_verified_base_entries"], 54)

        self.assertTrue(evidence["provenance"]["verified"])
        self.assertFalse(evidence["provenance"]["original_game_localized_text"])
        self.assertEqual(
            evidence["provenance"]["status"], "verified_clean_room_english_summary"
        )
        self.assertEqual(evidence["blockers"], [])

        source_roles = [item["role"] for item in evidence["source_hashes"]]
        self.assertEqual(
            source_roles,
            [
                "engine_catalog",
                "launcher_catalog",
                "achievements_rs",
                "engine_notice",
                "engine_upstream_credits",
                "launcher_notice",
                "root_license",
                "root_readme",
                "coroq_xuser",
                "lmb_achievements_json",
                "lmb_achievements_txt",
            ],
        )
        for item in evidence["source_hashes"]:
            self.assertIn("sha256", item)
            self.assertEqual(len(item["sha256"]), 64)
            self.assertGreater(item["bytes"], 0)

        refs = {item["role"]: item for item in evidence["candidate_credits_notices_refs"]}
        self.assertEqual(
            set(refs),
            {
                "engine_notice",
                "engine_upstream_credits",
                "launcher_notice",
                "root_license",
                "root_readme",
            },
        )
        self.assertIn(3, [match["line"] for match in refs["root_readme"]["matches"]])
        self.assertIn(3, [match["line"] for match in refs["launcher_notice"]["matches"]])
        self.assertTrue(refs["root_readme"]["matches"])

        lmb = evidence["lmb_local_payload_corroboration"]
        self.assertTrue(lmb["json"]["ids_subset_of_base_1_to_54"])
        self.assertFalse(lmb["json"]["completion_id_1000_present"])
        self.assertEqual(lmb["json"]["ids"], [1, 2])
        self.assertEqual(lmb["json"]["percents"], {"1": 10, "2": 20})
        self.assertTrue(lmb["json_txt_progress_match"])
        self.assertTrue(lmb["json_txt_ids_match"])

        coroq_out = evidence["coroq_static_corroboration"]
        self.assertEqual(
            [match["line"] for match in coroq_out["matches"]], [1, 2, 3, 4]
        )
        self.assertIn("offline token failure", coroq_out["assessment"])

        questions = {item["topic"]: item for item in evidence["open_questions"]}
        self.assertIn("original_game_localized_text", questions)
        self.assertIn("completion_entry_1000", questions)
        self.assertIn("category_mapping", questions)
        self.assertIn("credits_notices_final_text", questions)
        self.assertIn("target_verification_boundary", questions)

        # Deterministic output for identical inputs.
        again = mod.run_audit(
            engine,
            launcher,
            achievements_doc=achievements,
            support_docs=support_docs(),
            coroq_doc=coroq,
            lmb_json_doc=lmb_json,
            lmb_txt_doc=lmb_txt,
        )
        self.assertEqual(evidence, again)
        json.dumps(evidence, allow_nan=False)

    def test_optional_corroboration_absent(self) -> None:
        engine, launcher = base_docs()
        evidence = mod.run_audit(engine, launcher)
        self.assertIsNone(evidence["lmb_local_payload_corroboration"])
        self.assertIsNone(evidence["coroq_static_corroboration"])
        self.assertEqual(evidence["candidate_credits_notices_refs"], [])
        self.assertEqual(len(evidence["entries"]), 54)

    def test_missing_provenance_marks_entries_held_and_blocker(self) -> None:
        engine = mod.make_source(
            "engine_catalog",
            "synthetic/engine/catalog.rs",
            engine_catalog_source(provenance=False).encode(),
        )
        launcher = mod.make_source(
            "launcher_catalog",
            "synthetic/launcher/catalog.rs",
            launcher_catalog_source(provenance=False).encode(),
        )
        evidence = mod.run_audit(engine, launcher)
        self.assertFalse(evidence["provenance"]["verified"])
        self.assertEqual(evidence["provenance"]["status"], "HELD_unverified_provenance")
        self.assertEqual([item["code"] for item in evidence["blockers"]], ["provenance_held"])
        self.assertTrue(all(entry["held"] for entry in evidence["entries"]))
        self.assertTrue(all(entry["provenance_status"] == "HELD_unverified_provenance" for entry in evidence["entries"]))
        self.assertTrue(evidence["local_completion_entry"]["held"])
        self.assertEqual(evidence["local_completion_entry"]["provenance_status"], "HELD_unverified_provenance")
        self.assertFalse(evidence["validation_summary"]["all_entries_provenance_verified"])
        self.assertEqual(
            evidence["validation_summary"]["held_entry_ids"],
            list(range(1, 55)) + [1000],
        )

    def test_catalog_validation_failures(self) -> None:
        engine, launcher = base_docs()
        entries = synthetic_entries()

        def docs_with(
            engine_entries: list[dict[str, object]] | None = None,
            launcher_entries: list[dict[str, object]] | None = None,
            engine_kwargs: dict[str, object] | None = None,
            launcher_kwargs: dict[str, object] | None = None,
        ) -> tuple[object, object]:
            return (
                mod.make_source(
                    "engine_catalog",
                    "synthetic/engine/catalog.rs",
                    engine_catalog_source(
                        engine_entries if engine_entries is not None else entries,
                        **(engine_kwargs or {}),
                    ).encode(),
                ),
                mod.make_source(
                    "launcher_catalog",
                    "synthetic/launcher/catalog.rs",
                    launcher_catalog_source(
                        launcher_entries if launcher_entries is not None else entries,
                        **(launcher_kwargs or {}),
                    ).encode(),
                ),
            )

        # Dropped entry -> count mismatch.
        dropped = entries[:-1]
        self.assert_code("catalog_count_mismatch", mod.run_audit, *docs_with(engine_entries=dropped))
        # Duplicate IDs.
        dup = [dict(entry) for entry in entries]
        dup[1]["id"] = 1
        self.assert_code("duplicate_entry_id", mod.run_audit, *docs_with(engine_entries=dup))
        # Non-contiguous base IDs.
        gap = [dict(entry) for entry in entries]
        gap[1]["id"] = 99
        self.assert_code("catalog_shape_mismatch", mod.run_audit, *docs_with(engine_entries=gap))
        # Completion entry semantics.
        for key, value in (("max_value", 53), ("gamerscore", 1), ("tier", "Gold"), ("hidden", True)):
            bad = [dict(entry) for entry in entries]
            bad[-1][key] = value
            with self.subTest(completion_field=key):
                self.assert_code("completion_entry_mismatch", mod.run_audit, *docs_with(engine_entries=bad))
        # Empty title/description.
        for field in ("title", "description"):
            bad = [dict(entry) for entry in entries]
            bad[0][field] = "   "
            with self.subTest(empty_field=field):
                self.assert_code("empty_text", mod.run_audit, *docs_with(engine_entries=bad))
        # Zero target.
        bad = [dict(entry) for entry in entries]
        bad[0]["max_value"] = 0
        self.assert_code("invalid_target", mod.run_audit, *docs_with(engine_entries=bad))
        # Base gamerscore sum mismatch.
        bad = [dict(entry) for entry in entries]
        bad[0]["gamerscore"] = 25
        self.assert_code("gamerscore_sum_mismatch", mod.run_audit, *docs_with(engine_entries=bad))
        # Tier counts/sums mismatch while total still 1000 (move 10G bronze to silver changes counts/sums).
        bad = [dict(entry) for entry in entries]
        bad[45]["tier"] = "Silver"  # id 46 Bronze 10G -> Silver; counts/sums differ but total same
        self.assert_code("tier_breakdown_mismatch", mod.run_audit, *docs_with(engine_entries=bad))
        # Missing declared FNV in engine fixture.
        self.assert_code(
            "missing_fingerprint",
            mod.run_audit,
            *docs_with(engine_kwargs={"include_fnv": False}),
        )
        # Deferred: include_fnv=False makes _validate_catalog skip FNV; run_audit catches missing.

        # FNV mismatch.
        wrong_fnv = fnv_reference(entries) ^ 1
        self.assert_code(
            "fingerprint_mismatch",
            mod.run_audit,
            *docs_with(engine_kwargs={"fnv": wrong_fnv}),
        )
        # Verified target mismatch in engine test list.
        self.assert_code(
            "verified_target_mismatch",
            mod.run_audit,
            *docs_with(engine_kwargs={"verified_target_override": (13, 999)}),
        )
        # Engine/launcher field mismatch.
        changed = [dict(entry) for entry in entries]
        changed[0]["description"] = "Changed synthetic description."
        self.assert_code(
            "engine_launcher_mismatch",
            mod.run_audit,
            *docs_with(launcher_entries=changed),
        )
        # Missing title id.
        self.assert_code(
            "title_id_missing",
            mod.run_audit,
            *docs_with(engine_kwargs={"title_present": False}),
        )
        self.assertTrue(engine is not None and launcher is not None)

    def test_fingerprint_algorithm_matches_reference_and_changes(self) -> None:
        entries = synthetic_entries()
        parsed = mod.parse_catalog_text(engine_catalog_source(entries))
        self.assertEqual(mod.compute_fingerprint(parsed.entries), fnv_reference(entries))
        changed = [dict(entry) for entry in entries]
        changed[0]["hidden"] = not bool(changed[0]["hidden"])
        parsed_changed = mod.parse_catalog_text(
            engine_catalog_source(changed, fnv=fnv_reference(changed))
        )
        self.assertNotEqual(
            mod.compute_fingerprint(parsed_changed.entries),
            mod.compute_fingerprint(parsed.entries),
        )

    def test_lmb_and_coroq_parser_bounds(self) -> None:
        good_json = mod.make_source(
            "lmb_json", "p", b'{"schema":1,"title_id":"7952987A","entries":{"1":{"percent":0},"54":{"percent":100}}}'
        )
        good_txt = mod.make_source("lmb_txt", "p", b"1\t0\n54\t100\n")
        engine, launcher = base_docs()
        ev = mod.run_audit(
            engine, launcher, lmb_json_doc=good_json, lmb_txt_doc=good_txt
        )
        self.assertTrue(ev["lmb_local_payload_corroboration"]["json_txt_progress_match"])
        self.assertFalse(ev["lmb_local_payload_corroboration"]["json"]["completion_id_1000_present"])

        for raw in (
            b"",
            b"\xff",
            b"not json",
            b'{"schema":1,"title_id":"7952987B","entries":{}}',
            b'{"schema":1,"title_id":"7952987A","entries":{"01":{"percent":1}}}',
            b'{"schema":1,"title_id":"7952987A","entries":{"1":{"percent":101}}}',
            b'{"schema":1,"title_id":"7952987A","entries":{"1":{"percent":true}}}',
        ):
            with self.subTest(lmb_json=raw[:40]):
                with self.assertRaises(mod.CatalogEvidenceError):
                    mod._parse_lmb_json(raw)  # type: ignore[attr-defined]

        for raw in (
            b"",
            b"\xff",
            b"1\n",
            b"1\t10\textra\n",
            b"01\t10\n",
            b"1\t101\n",
            b"\xd9\xa1\t10\n",
            b"1\t10\n1\t20\n",
        ):
            with self.subTest(lmb_txt=raw[:40]):
                with self.assertRaises(mod.CatalogEvidenceError):
                    mod._parse_lmb_txt(raw)  # type: ignore[attr-defined]
        many_entries = b"".join(f"{index}\t0\n".encode() for index in range(1, 300))
        self.assert_code("lmb_payload_too_large", mod._parse_lmb_txt, many_entries)  # type: ignore[attr-defined]

        evidence = mod.run_audit(
            engine,
            launcher,
            lmb_json_doc=mod.make_source(
                "lmb_json", "p", b'{"schema":1,"title_id":"7952987A","entries":{"1":{"percent":1}}}'
            ),
            lmb_txt_doc=mod.make_source("lmb_txt", "p", b"2\t2\n"),
        )
        self.assertFalse(evidence["lmb_local_payload_corroboration"]["json_txt_progress_match"])
        self.assertFalse(evidence["lmb_local_payload_corroboration"]["json_txt_ids_match"])


class CliAndHygieneTests(BaseCase):
    def run_main(self, argv: list[str]) -> tuple[int, str, str]:
        stdout = io.StringIO()
        stderr = io.StringIO()
        with contextlib.redirect_stdout(stdout), contextlib.redirect_stderr(stderr):
            code = mod.main(argv)
        return code, stdout.getvalue(), stderr.getvalue()

    def test_cli_reads_explicit_paths_without_writes(self) -> None:
        entries = synthetic_entries()
        with tempfile.TemporaryDirectory() as temp_dir:
            root = Path(temp_dir)
            engine_path = root / "catalog.rs"
            launcher_path = root / "launcher-catalog.rs"
            engine_path.write_text(engine_catalog_source(entries), encoding="utf-8")
            launcher_path.write_text(launcher_catalog_source(entries), encoding="utf-8")
            before = {
                path.name: (path.stat().st_size, hashlib.sha256(path.read_bytes()).hexdigest())
                for path in root.iterdir()
            }
            argv = [
                "--engine-catalog",
                str(engine_path),
                "--launcher-catalog",
                str(launcher_path),
            ]
            code, stdout, stderr = self.run_main(argv)
            self.assertEqual(code, 0)
            self.assertEqual(stderr, "")
            self.assertTrue(stdout.endswith("\n"))
            parsed = json.loads(stdout)
            self.assertEqual(len(parsed["entries"]), 54)
            self.assertEqual(parsed["local_completion_entry"]["id"], 1000)
            after = {
                path.name: (path.stat().st_size, hashlib.sha256(path.read_bytes()).hexdigest())
                for path in root.iterdir()
            }
            self.assertEqual(before, after)
            code2, stdout2, stderr2 = self.run_main(argv)
            self.assertEqual((code2, stderr2), (0, ""))
            self.assertEqual(stdout2, stdout)

    def test_cli_errors_are_stable_and_do_not_echo_input(self) -> None:
        entries = synthetic_entries()
        with tempfile.TemporaryDirectory() as temp_dir:
            root = Path(temp_dir)
            engine_path = root / "catalog.rs"
            launcher_path = root / "launcher.rs"
            engine_path.write_text(engine_catalog_source(entries), encoding="utf-8")
            launcher_path.write_text(launcher_catalog_source(entries), encoding="utf-8")

            code, stdout, stderr = self.run_main(
                [
                    "--engine-catalog",
                    str(engine_path),
                    "--launcher-catalog",
                    str(launcher_path),
                    "--support",
                    "bad-support-arg",
                ]
            )
            self.assertEqual((code, stdout), (2, ""))
            self.assertEqual(stderr, "error: invalid_support_arg\n")

            missing = root / "missing.rs"
            code, stdout, stderr = self.run_main(
                [
                    "--engine-catalog",
                    str(missing),
                    "--launcher-catalog",
                    str(launcher_path),
                ]
            )
            self.assertEqual((code, stdout, stderr), (2, "", "error: input_unavailable\n"))

            bad_engine = root / "bad.rs"
            bad_engine.write_text(
                'const C: u32 = 1;\nentry(1, "SYNTHETIC_SECRET", 10, Bronze, C, true)',
                encoding="utf-8",
            )
            code, stdout, stderr = self.run_main(
                [
                    "--engine-catalog",
                    str(bad_engine),
                    "--launcher-catalog",
                    str(launcher_path),
                ]
            )
            self.assertEqual((code, stdout), (2, ""))
            self.assertEqual(stderr, "error: invalid_entry_syntax\n")
            self.assertNotIn("SYNTHETIC_SECRET", stdout + stderr)

            bad_utf8 = root / "bad-utf8.rs"
            bad_utf8.write_bytes(b"\xffSYNTHETIC_SECRET")
            code, stdout, stderr = self.run_main(
                [
                    "--engine-catalog",
                    str(bad_utf8),
                    "--launcher-catalog",
                    str(launcher_path),
                ]
            )
            self.assertEqual((code, stdout, stderr), (2, "", "error: invalid_utf8\n"))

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
                "dataclasses",
                "hashlib",
                "json",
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
            "write_text",
            "write_bytes",
            'open("w',
            'open("a',
        ):
            self.assertNotIn(forbidden, lowered)
        self.assertEqual(source.count('.open("rb")'), 1)
        self.assertIn("OSError", source)
        self.assertEqual(mod.TITLE_ID, "7952987A")
        self.assertEqual(mod.BASE_COUNT, 54)
        self.assertEqual(mod.COMPLETION_ID, 1000)

    def test_tests_do_not_reference_live_local_sources(self) -> None:
        source = Path(__file__).read_text(encoding="utf-8")
        for forbidden in (
            "Indica-" + "Research",
            "Suspect-" + "2.0.0",
            "Larp" + "MoreBetter",
            "live " + "game data",
        ):
            self.assertNotIn(forbidden, source)


if __name__ == "__main__":
    unittest.main()
