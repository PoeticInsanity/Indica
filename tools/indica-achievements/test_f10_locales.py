#!/usr/bin/env python3
# Copyright (C) 2026 the Coroq contributors and Indica contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Offline parity test for the F10 Achievements engine locale keys.

Reads only the nine engine locale JSON files in this worktree. Standard
library only; no network, game, launcher, profile or package access.
"""
from __future__ import annotations

import json
import re
import unittest
from collections import Counter
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
LOCALES_DIR = ROOT / "engine" / "crates" / "coroq-hle" / "src" / "settings" / "locales"
LANGUAGES = ("en", "fr", "es", "de", "it", "pt-BR", "ru", "pl", "zh-CN")

# Frozen F10 Achievements contract wording, in contract order (27 keys).
EXPECTED_EN = {
    "menu.tab.achievements": "Achievements",
    "menu.ach.localNote": "Local progress only. Nothing is uploaded or imported.",
    "menu.ach.summary": "{0} of {1} unlocked",
    "menu.ach.filter.all": "All",
    "menu.ach.filter.inProgress": "In progress",
    "menu.ach.filter.unlocked": "Unlocked",
    "menu.ach.filter.locked": "Locked",
    "menu.ach.filterName": "Filter achievements",
    "menu.ach.status.inProgress": "In progress",
    "menu.ach.status.unlocked": "Unlocked",
    "menu.ach.status.locked": "Locked",
    "menu.ach.percent": "{0}%",
    "menu.ach.unlockedOn": "Unlocked {0}",
    "menu.ach.dateUnknown": "Unlock date unknown",
    "menu.ach.hiddenTitle": "Hidden achievement",
    "menu.ach.hiddenDescription": "Keep playing to reveal this achievement.",
    "menu.ach.dataWarning": "Some local progress could not be shown. Nothing was invented.",
    "menu.ach.noProgress": "No local progress has been recorded for this profile yet.",
    "menu.ach.filterEmpty": "No achievements in this filter.",
    "menu.ach.loading": "Loading achievements…",
    "menu.ach.unavailable": "Achievements are unavailable right now.",
    "menu.ach.invalid": "The achievements view could not be read. Nothing was changed.",
    "menu.ach.trophy": "Completion trophy",
    "menu.ach.trophyProgress": "{0} of {1} base achievements",
    "menu.ach.profile": "Profile: {0}",
    "menu.ach.defaultProfile": "Default",
    "menu.ach.progressName": "{0}: {1}% complete",
}
EXPECTED_KEYS = tuple(EXPECTED_EN)
PLACEHOLDER = re.compile(r"\{(\d+)\}")


def _object_without_duplicate_keys(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON key: {key!r}")
        result[key] = value
    return result


def load_locale(language):
    path = LOCALES_DIR / f"{language}.json"
    raw = path.read_bytes()
    if raw.startswith(b"\xef\xbb\xbf"):
        raise ValueError(f"{path}: UTF-8 BOM is not allowed")
    text = raw.decode("utf-8")
    data = json.loads(text, object_pairs_hook=_object_without_duplicate_keys)
    if not isinstance(data, dict):
        raise ValueError(f"{path}: top-level JSON value is not an object")
    return data


def owned_keys(data):
    return {key for key in data if key == "menu.tab.achievements" or key.startswith("menu.ach.")}


class F10LocaleTests(unittest.TestCase):
    def test_exact_27_owned_keys_in_all_nine_locales(self):
        self.assertEqual(len(EXPECTED_KEYS), 27)
        self.assertEqual(len(set(EXPECTED_KEYS)), 27)
        for language in LANGUAGES:
            with self.subTest(language=language):
                data = load_locale(language)
                self.assertEqual(owned_keys(data), set(EXPECTED_KEYS))
                for key in EXPECTED_KEYS:
                    self.assertIn(key, data)

    def test_values_are_nonempty_strings(self):
        for language in LANGUAGES:
            data = load_locale(language)
            for key in EXPECTED_KEYS:
                with self.subTest(language=language, key=key):
                    value = data[key]
                    self.assertIsInstance(value, str)
                    self.assertTrue(value.strip(), "empty locale value")
                    self.assertNotIn("\ufffd", value, "replacement character in locale value")

    def test_english_matches_frozen_wording(self):
        data = load_locale("en")
        for key, expected in EXPECTED_EN.items():
            with self.subTest(key=key):
                self.assertEqual(data[key], expected)

    def test_placeholder_parity_and_format_validity(self):
        for language in LANGUAGES:
            data = load_locale(language)
            for key in EXPECTED_KEYS:
                with self.subTest(language=language, key=key):
                    expected = Counter(PLACEHOLDER.findall(EXPECTED_EN[key]))
                    actual = Counter(PLACEHOLDER.findall(data[key]))
                    self.assertEqual(actual, expected)
                    sample = [str(i) for i in range(10)]
                    data[key].format(*sample)


if __name__ == "__main__":
    unittest.main(verbosity=2)
