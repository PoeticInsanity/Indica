#!/usr/bin/env python3
# Copyright (C) 2026 the Coroq contributors and Indica contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Static contract checks for Indica Purple Haze (0.4.0).

Read-only: validates the contract, pinned theme sources, credits, manifest,
source-pin integration, documentation coverage and bundled Kerosene key
documentation. No payload execution, cache writes or game/launcher runs.
"""
from __future__ import annotations

import hashlib
import importlib.util
import json
import struct
import unittest
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
CONTRACT = HERE / "indica-purple-haze.contract.json"
DRAFT = HERE / "indica-purple-haze"
MANIFEST = HERE / "qol-manifest.json"
DOC = HERE / "INDICA_PURPLE_HAZE_CONTRACT.md"
README = HERE / "README.md"
NOTICES = HERE / "THIRD_PARTY_NOTICES.md"
LAUNCHER_NOTICES = REPO / "launcher" / "THIRD_PARTY.md"
UPDATE_README = REPO / "tools" / "indica-update" / "README.md"
QOL_PAYLOAD = HERE / "qol_payload.py"

EXPECTED_MANIFEST_SHA = "4833565b93f8138542e62e7ea50ce98bef6038a7af5ab0d11337dfdb0dc0faa9"
PRIOR_MANIFEST_SHA = "943d1e732d6b0e1dec05a354a1c8189e0c3281dc2a4053681de28c0833147c7a"
PRIOR_INI_SHA = "fcf3cecb9a65f63b12844d32b4714a475b1fe8e62d49232165e11c0f35de0762"
PRIOR_LOGO_SHA = "e846a0eecc0078c395d2835f101261d319647d150cca4d8e55437a6abec12ba7"
THEME_FILES = (
    "live/Kerosene/themes/indica-purple-haze.ini",
    "live/Kerosene/themes/indica-logo.png",
    "live/Kerosene/themes/indica-purple-haze-credits.txt",
    "licenses/Indica-Purple-Haze/CREDITS.txt",
)


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def load_module(name: str, path: Path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def parse_ini(text: str) -> dict[str, str]:
    values: dict[str, str] = {}
    for number, line in enumerate(text.splitlines(), 1):
        stripped = line.strip()
        if not stripped or stripped.startswith("#") or stripped.startswith(";"):
            continue
        if "=" not in stripped:
            raise AssertionError(f"theme line {number} has no '=': {line!r}")
        key, value = stripped.split("=", 1)
        key, value = key.strip(), value.strip()
        if not key or not value:
            raise AssertionError(f"empty key/value at line {number}: {line!r}")
        if key in values:
            raise AssertionError(f"duplicate key {key!r} at line {number}")
        values[key] = value
    return values


class IndicaPurpleHazeContractTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.contract = json.loads(CONTRACT.read_text(encoding="utf-8"))
        cls.manifest_raw = MANIFEST.read_bytes()
        cls.manifest = json.loads(cls.manifest_raw.decode("utf-8"))
        cls.ini_text = (DRAFT / "indica-purple-haze.ini").read_text(encoding="utf-8")
        cls.ini = parse_ini(cls.ini_text)

    def test_contract_status_phase2_boundaries_and_metadata(self) -> None:
        c = self.contract
        self.assertEqual(c["schema"], 1)
        self.assertEqual(c["kind"], "indica-purple-haze-theme-contract")
        self.assertEqual(c["status"], "implemented")
        self.assertEqual(c["target_release"], "0.4.0")
        self.assertEqual(c["not_shipped_in"], "0.3.3")
        gate = c["phase_gate"].lower()
        for term in ("implemented", "0.4.0", "0.3.3", "untouched"):
            self.assertIn(term, gate)
        payload = c["payload_coverage"]
        for term in ("implemented", "0.3.3", "untouched"):
            self.assertIn(term, payload["status"].lower())
        self.assertEqual(payload["actual_counts"], {
            "file_count": 262,
            "total_bytes": 27759037,
            "live_files": 249,
            "license_files": 13,
            "release_tree_files_including_manifest": 263,
        })
        self.assertEqual(c["representative_preview"]["label"], "representative preview only; not live in-game validation")
        self.assertIn("offscreen", c["representative_preview"]["kind"].lower())
        self.assertIn("build preview", c["representative_preview"]["location"].lower())
        self.assertEqual(c["representative_preview"]["artifact"], "indica-purple-haze-preview.png")
        self.assertEqual(c["representative_preview"]["bytes"], 96062)
        self.assertEqual(c["representative_preview"]["sha256"], "2dc97b5345d03345fd339cd25b34e115a689036cd183d15375f9a4163576e6d3")
        self.assertTrue(c["representative_preview"]["not_shipped"])
        self.assertTrue(c["representative_preview"]["not_live_validation"])
        self.assertTrue(c["shipped_baseline"]["cache_verified_in_isolated_temp"])
        self.assertFalse(c["shipped_baseline"]["prior_stable_baseline"]["stable_cache_modified"])

    def test_prior_provenance_hashes_and_archive_rules(self) -> None:
        p = self.contract["provenance"]
        a = p["archive"]
        self.assertEqual(a["bytes"], 452146908)
        self.assertEqual(a["entry_count"], 495)
        self.assertTrue(a["allowed_entries_only_read"])
        self.assertFalse(a["other_entries_read"])
        self.assertTrue(a["no_user_settings_or_state_copied"])
        ini = p["prior_entries"]["mods/Kerosene/themes/indica.ini"]
        png = p["prior_entries"]["mods/Kerosene/themes/indica-logo.png"]
        self.assertEqual((ini["bytes"], ini["sha256"]), (1970, PRIOR_INI_SHA))
        self.assertTrue(ini["sha256"].startswith("fcf3cecb9a65") and ini["prefix_ok"])
        self.assertEqual((png["bytes"], png["sha256"]), (56998, PRIOR_LOGO_SHA))
        self.assertTrue(png["sha256"].startswith("e846a0eecc00") and png["prefix_ok"])
        self.assertEqual(png["png"], {"signature": "89504e470d0a1a0a", "width": 256, "height": 256, "bit_depth": 8, "color_type": 6})
        observed = p["prior_theme_behavior_observed"]
        self.assertEqual(observed["logo_image"], "indica-logo.png")
        self.assertEqual((observed["show_site"], observed["show_version"]), ("0", "0"))
        self.assertTrue(observed["palette_reused"])

    def test_source_files_match_contract_hashes_and_reused_artwork(self) -> None:
        for rel, info in self.contract["draft_files"].items():
            path = REPO / rel
            data = path.read_bytes()
            self.assertEqual(len(data), info["bytes"], rel)
            self.assertEqual(sha(data), info["sha256"], rel)
        logo = (DRAFT / "indica-logo.png").read_bytes()
        self.assertEqual(sha(logo), PRIOR_LOGO_SHA)
        self.assertEqual(logo[:8].hex(), "89504e470d0a1a0a")
        w, h, depth, color = struct.unpack(">IIBB", logo[16:26])
        self.assertEqual((w, h, depth, color), (256, 256, 8, 6))
        credits = (DRAFT / "indica-purple-haze-credits.txt").read_bytes()
        self.assertEqual(len(credits), 2032)

    def test_theme_uses_only_contract_keys_and_required_values(self) -> None:
        theme = self.contract["theme"]
        allowed = set(theme["allowed_keys"])
        self.assertEqual(set(self.ini), allowed, "theme keys differ from the contract whitelist")
        for key, value in theme["required_keys"].items():
            self.assertEqual(self.ini.get(key), value, key)
        self.assertEqual(len(theme["allowed_keys"]), len(allowed), "duplicate allowed key")
        self.assertFalse(allowed & set(theme["forbidden_keys"]))
        self.assertEqual(theme["base"], "Vice Violet")
        self.assertEqual(theme["requires_kerosene"], "0.13.5")
        self.assertEqual(theme["target_packaged_kerosene"], "0.14.1-alpha")
        self.assertEqual((theme["accent"], theme["accent2"]), ("#B45CFF", "#7CF27A"))

    def test_kerosene_branding_and_credit_rules(self) -> None:
        b = self.contract["theme"]["branding"]
        self.assertTrue(b["stock_kerosene_logo_required"])
        self.assertFalse(b["logo_image_allowed"])
        self.assertEqual((b["show_site"], b["show_version"]), (1, 1))
        self.assertTrue(b["kerosene_brand_must_remain_visible"])
        for key in ("logo_image", "logo_visible", "logo_alpha", "logo_scale", "import"):
            self.assertNotIn(key, self.ini)
            self.assertIn(key, self.contract["theme"]["forbidden_keys"])
        self.assertEqual(self.ini["show_site"], "1")
        self.assertEqual(self.ini["show_version"], "1")
        self.assertEqual(self.ini["particles"], "image")
        self.assertEqual(self.ini["particle_image"], "indica-logo.png")
        self.assertEqual(self.ini["particle_area"], "banner")
        self.assertNotIn("logo_image", self.ini_text)

    def test_credits_contain_required_attribution_and_license_terms(self) -> None:
        credits = (DRAFT / "indica-purple-haze-credits.txt").read_text(encoding="utf-8")
        low = credits.lower()
        for term in self.contract["licensing_and_credits"]["required_credit_terms"]:
            self.assertIn(term.lower(), low, term)
        self.assertIn("mit license", low)
        self.assertIn("gpl-3.0-or-later", low)
        self.assertIn("indica purple haze", low)
        self.assertIn("settings > appearance > theme", " ".join(credits.split()).lower())
        self.assertIn("never overwrites", " ".join(credits.split()).lower())
        base = self.contract["shipped_baseline"]
        for rel in self.contract["licensing_and_credits"]["kerosene_license_files_preserved_unchanged"]:
            self.assertIn(rel, base["assets"])
        self.assertEqual(
            self.contract["licensing_and_credits"]["shipped_credits_paths"],
            ["live/Kerosene/themes/indica-purple-haze-credits.txt", "licenses/Indica-Purple-Haze/CREDITS.txt"],
        )

    def test_settings_f4_and_preservation_rules(self) -> None:
        settings = self.contract["settings_and_hotkey_contract"]
        self.assertEqual(settings["menu_key"], "F4")
        self.assertEqual(settings["seed_policy"], "seed_if_absent_never_overwrite")
        self.assertEqual(settings["theme_seed_policy"], "copy_if_absent_never_overwrite_user_files")
        self.assertFalse(settings["theme_autoselection"])
        self.assertFalse(settings["writes_user_settings"])
        seed = next(s for s in self.manifest["seed_files"] if s["path"] == "live/Kerosene/settings.ini")
        encoded = seed["content"].encode("utf-8")
        self.assertEqual(len(encoded), settings["seed_bytes"])
        self.assertEqual(sha(encoded), settings["seed_sha256"])
        values = {}
        for line in seed["content"].splitlines():
            if line and not line.startswith("#"):
                k, v = line.split("=", 1)
                values[k] = v
        self.assertEqual(values["menu_key"], "F4")
        for key in ("update_check", "workshop_consent", "workshop_enabled", "workshop_check_start", "workshop_auto_themes"):
            self.assertEqual(values[key], "0")
        for key, value in values.items():
            if key not in ("menu_key", "update_check", "workshop_consent", "workshop_enabled", "workshop_check_start", "workshop_auto_themes"):
                self.assertEqual(value, "none", key)
        preserve = " ".join(self.contract["preservation_rules"]).lower()
        for term in ("never overwrite", "only when absent", "auto-select", "park", "normaliz"):
            self.assertIn(term, preserve)
        norm = " ".join(self.contract["normalization_rules"]).lower()
        self.assertIn("copy-only", norm)
        self.assertIn(PRIOR_INI_SHA, norm)

    def test_manifest_pins_theme_rows_and_preserves_upstream_files(self) -> None:
        base = self.contract["shipped_baseline"]
        self.assertEqual(len(self.manifest_raw), base["manifest_bytes"])
        self.assertEqual(sha(self.manifest_raw), EXPECTED_MANIFEST_SHA)
        self.assertEqual(base["manifest_sha256"], EXPECTED_MANIFEST_SHA)
        self.assertEqual((base["manifest_bytes"], base["file_count"], base["total_bytes"]), (77804, 262, 27759037))
        self.assertEqual((base["live_files"], base["license_files"], base["release_tree_files_including_manifest"]), (249, 13, 263))
        self.assertEqual(self.manifest["file_count"], base["file_count"])
        self.assertEqual(self.manifest["total_bytes"], base["total_bytes"])
        self.assertEqual(sum(1 for r in self.manifest["files"] if r["path"].startswith("live/")), base["live_files"])
        self.assertEqual(sum(1 for r in self.manifest["files"] if r["path"].startswith("licenses/")), base["license_files"])
        self.assertTrue(base["indica_theme_present_in_manifest"])
        rows = {r["path"]: r for r in self.manifest["files"]}
        for rel, info in base["assets"].items():
            self.assertIn(rel, rows, rel)
            self.assertEqual(rows[rel]["size"], info["bytes"], rel)
            self.assertEqual(rows[rel]["sha256"], info["sha256"], rel)
        found_theme = {path for path in rows if "indica-purple-haze" in path.lower() or "indica-logo" in path.lower()}
        self.assertEqual(found_theme, set(THEME_FILES))
        theme = self.manifest["indica_theme"]
        self.assertEqual(theme["id"], "indica-purple-haze")
        self.assertEqual(theme["name"], "Indica Purple Haze")
        self.assertEqual(theme["author"], "Indica contributors")
        self.assertEqual(theme["license"], "GPL-3.0-or-later")
        self.assertEqual(theme["kerosene_theme_base"], "Vice Violet")
        self.assertEqual(theme["kerosene_compatibility"], "0.14.1-alpha")
        self.assertEqual(theme["selection"], "manual: Kerosene menu > Settings > Appearance > Theme > Indica Purple Haze")
        self.assertIs(theme["auto_selected"], False)
        self.assertIs(theme["overwrites_user_files"], False)
        self.assertEqual(theme["seed_policy"], "copy_if_absent")
        self.assertEqual(tuple(theme["files"]), THEME_FILES)
        self.assertIn("Indica Purple Haze", theme["notice"])
        self.assertIn("Kerosene", theme["notice"])
        self.assertIn("No affiliation", theme["notice"])
        prior = base["prior_stable_baseline"]
        self.assertEqual((prior["manifest_bytes"], prior["manifest_sha256"]), (76051, PRIOR_MANIFEST_SHA))
        self.assertEqual((prior["file_count"], prior["total_bytes"], prior["release_tree_files_including_manifest"]), (258, 27695222, 259))
        self.assertFalse(prior["stable_cache_modified"])
        kerosene = next(c for c in self.manifest["components"] if c["id"] == "kerosene")
        self.assertEqual((kerosene["version"], kerosene["license"]), ("0.14.1-alpha", "MIT"))
        self.assertEqual(kerosene["license_files"], self.contract["licensing_and_credits"]["kerosene_license_files_preserved_unchanged"])
        self.assertEqual(kerosene["seed_files"], ["live/Kerosene/settings.ini"])

    def test_qol_payload_theme_constants_match_contract_and_manifest(self) -> None:
        qol = load_module("indica_qol_payload_contract_check", QOL_PAYLOAD)
        entries = self.contract["payload_coverage"]["entries"]
        expected_mapping = {e["qol_path"]: e["source"].rsplit("/", 1)[-1] for e in entries}
        self.assertEqual(dict(qol.INDICA_THEME_FILES), expected_mapping)
        self.assertEqual(qol.REQUIRED_THEME, tuple(e["qol_path"] for e in entries))
        self.assertEqual(qol.INDICA_THEME_PINS, {e["qol_path"]: (e["bytes"], e["sha256"]) for e in entries})
        self.assertIn("licenses/Indica-Purple-Haze/CREDITS.txt", qol.REQUIRED_LICENSES)
        loaded = qol.load_manifest()
        self.assertEqual(loaded["file_count"], 262)
        self.assertEqual(loaded["total_bytes"], 27759037)
        self.assertEqual(loaded["indica_theme"], self.manifest["indica_theme"])

    def test_payload_coverage_entries_sources_and_totals(self) -> None:
        plan = self.contract["payload_coverage"]
        entries = plan["entries"]
        self.assertEqual(len(entries), 4)
        self.assertEqual(len({e["qol_path"] for e in entries}), 4)
        self.assertEqual(set(plan["source_files"]), {e["source"] for e in entries})
        self.assertEqual(len(plan["source_files"]), 3)
        rows = {r["path"]: r for r in self.manifest["files"]}
        for e in entries:
            src = REPO / e["source"]
            data = src.read_bytes()
            self.assertEqual(len(data), e["bytes"], e["source"])
            self.assertEqual(sha(data), e["sha256"], e["source"])
            self.assertTrue(e["qol_path"].startswith(("live/Kerosene/themes/", "licenses/Indica-Purple-Haze/")))
            self.assertIn(e["qol_path"], rows)
            self.assertEqual((rows[e["qol_path"]]["size"], rows[e["qol_path"]]["sha256"]), (e["bytes"], e["sha256"]))
        credits = (DRAFT / "indica-purple-haze-credits.txt").read_bytes()
        for qol_path in ("live/Kerosene/themes/indica-purple-haze-credits.txt", "licenses/Indica-Purple-Haze/CREDITS.txt"):
            self.assertEqual(rows[qol_path]["size"], len(credits))
            self.assertEqual(rows[qol_path]["sha256"], sha(credits))
        base = self.contract["shipped_baseline"]
        prior = base["prior_stable_baseline"]
        self.assertEqual(plan["actual_counts"]["file_count"], prior["file_count"] + len(entries))
        self.assertEqual(plan["actual_counts"]["total_bytes"], prior["total_bytes"] + sum(e["bytes"] for e in entries))
        self.assertEqual(plan["actual_counts"]["release_tree_files_including_manifest"], prior["release_tree_files_including_manifest"] + len(entries))
        self.assertEqual(plan["actual_counts"]["license_files"], prior["license_files"] + 1)
        self.assertEqual(len(self.manifest["files"]), 262)
        self.assertEqual(sum(r["size"] for r in self.manifest["files"]), 27759037)

    def test_docs_and_contract_coverage_are_live_and_bounded(self) -> None:
        doc = DOC.read_text(encoding="utf-8")
        readme = README.read_text(encoding="utf-8")
        notices = NOTICES.read_text(encoding="utf-8")
        launcher_notices = LAUNCHER_NOTICES.read_text(encoding="utf-8")
        update_readme = UPDATE_README.read_text(encoding="utf-8")
        flat = lambda text: " ".join(text.lower().split())
        doc_flat, readme_flat, notices_flat = flat(doc), flat(readme), flat(notices)
        launcher_flat, update_flat = flat(launcher_notices), flat(update_readme)
        for text, name in ((doc, "contract doc"), (readme, "README"), (notices, "THIRD_PARTY_NOTICES"),
                           (launcher_notices, "launcher/THIRD_PARTY.md"), (update_readme, "tools/indica-update/README.md")):
            self.assertIn("Indica Purple Haze", text, name)
        self.assertIn(EXPECTED_MANIFEST_SHA, doc)
        self.assertIn(PRIOR_INI_SHA, doc)
        self.assertIn(PRIOR_LOGO_SHA, doc)
        self.assertIn("262 files / 27,759,037", doc_flat)
        self.assertIn("no live game/launcher validation is claimed", doc_flat)
        self.assertIn("copy-if-absent", doc_flat)
        self.assertIn("indica-purple-haze.contract.json", doc)
        self.assertIn("262 files / 27,759,037", readme_flat)
        self.assertIn("not in the 0.3.3 payload", readme_flat)
        self.assertIn("indica-purple-haze.contract.json", readme)
        self.assertNotIn("phase 1 contract only", readme_flat)
        self.assertNotIn("phase 1 contract only", notices_flat)
        self.assertIn("not shipped in 0.3.3", notices_flat)
        self.assertIn("0.3.3 payload", notices_flat)
        self.assertIn("262", notices)
        self.assertIn("indica-purple-haze-credits.txt", notices)
        for term in ("0.4.0 source payload", "gpl-3.0-or-later", "copy-if-absent", "never selected automatically", "0.3.3"):
            self.assertIn(term, launcher_flat, term)
        self.assertIn("262 pinned qol payload files", update_flat)
        self.assertIn("0.3.3", update_flat)
        for term in ("kerosene", "acdevkit", "mit", "gpl-3.0-or-later", "no affiliation"):
            self.assertIn(term, doc_flat, term)
        for entry in self.contract["docs_coverage"]["implemented"]:
            self.assertTrue((REPO / entry).is_file(), entry)
        future = " ".join(self.contract["docs_coverage"]["future_release"]).lower()
        self.assertIn("0.4.0", future)
        self.assertIn("release notes", future)
        self.assertTrue(self.contract["test_coverage"]["static"])
        self.assertTrue(self.contract["test_coverage"]["runtime_and_packaging"])
        runtime = " ".join(self.contract["test_coverage"]["runtime_and_packaging"]).lower()
        for term in ("isolated", "preservation", "preview", "not live validation"):
            self.assertIn(term, runtime)

    def test_explicit_non_changes_and_preservation_boundaries(self) -> None:
        joined = " ".join(self.contract["explicit_non_changes"]).lower()
        for term in ("0.3.3", "payload cache", "installer", "release", "binaries", "kerosene.asi",
                     "settings.ini", "dll", "engine", "launcher", "feed", "site", "no downloads",
                     "game/launcher/installer runs", "no dll modification"):
            self.assertIn(term, joined, term)
        self.assertIn("no affiliation", json.dumps(self.contract["licensing_and_credits"]).lower())
        self.assertTrue(self.contract["licensing_and_credits"]["do_not_claim_kerosene_endorsement"])
        self.assertTrue(self.contract["licensing_and_credits"]["do_not_remove_kerosene_credits_or_logo"])
        self.assertTrue(self.contract["licensing_and_credits"]["prior_artwork_reuse_authorized_by_user"])

    def test_pinned_kerosene_theme_keys_are_documented(self) -> None:
        qol = load_module("indica_qol_payload_keys_check", QOL_PAYLOAD)
        cache = qol.default_cache_root()
        source = next(s for s in self.manifest["sources"] if s["id"] == "kerosene_archive")
        archive_path = cache / "raw" / source["filename"]
        if not archive_path.is_file():
            self.skipTest(f"pinned Kerosene raw archive not present: {archive_path}")
        archive_bytes = archive_path.read_bytes()
        if (len(archive_bytes), sha(archive_bytes)) != (source["size"], source["sha256"]):
            self.skipTest("Kerosene raw archive does not match the current pinned archive")
        rows = {r["path"]: r for r in self.manifest["files"]}
        with zipfile.ZipFile(archive_path) as archive:
            keys_bytes = archive.read("mods/Kerosene/themes/keys.json")
            readme_bytes = archive.read("mods/Kerosene/themes/README.txt")
        self.assertEqual(sha(keys_bytes), rows["live/Kerosene/themes/keys.json"]["sha256"])
        self.assertEqual(sha(readme_bytes), rows["live/Kerosene/themes/README.txt"]["sha256"])
        keys_doc = json.loads(keys_bytes.decode("utf-8"))
        readme = readme_bytes.decode("utf-8")
        parts = set(keys_doc["parts"]) | set(keys_doc.get("aliases", {}))
        properties = set(keys_doc["properties"])
        documented = set(keys_doc["keys"]) | set(keys_doc["global"])
        for key in self.ini:
            ok = key in documented
            if not ok:
                for index, char in enumerate(key):
                    if char == "_" and key[:index] in parts and key[index + 1:] in properties:
                        ok = True
                        break
            self.assertTrue(ok, f"theme key is not documented by pinned Kerosene: {key}")
        for phrase in ("Settings > Appearance > Theme", "logo_image", "show_site", "kerosene.gg", "particle_image"):
            self.assertIn(phrase, readme)


if __name__ == "__main__":
    unittest.main(verbosity=2)
