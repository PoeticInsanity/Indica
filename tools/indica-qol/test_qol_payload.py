#!/usr/bin/env python3
# Copyright (C) 2026 the Coroq contributors and Indica contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Tests for the pinned Indica 0.3.1 QoL payload cache and packaging integration.

No payload is executed, launched or installed. Synthetic caches exercise the
refusal paths; when the pinned cache exists, the real cache and packaging helpers
are verified without network access.
"""
from __future__ import annotations

import contextlib
import hashlib
import importlib.util
import io
import json
import shutil
import subprocess
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
QOL_PAYLOAD = HERE / "qol_payload.py"
QOL_MANIFEST = HERE / "qol-manifest.json"
BUILD_PAYLOAD = REPO / "tools" / "indica-update" / "build-payload.py"
PACKAGE_WINDOWS = REPO / "launcher" / "scripts" / "package_windows.py"
RELEASE_TREE = REPO / "launcher" / "scripts" / "release_tree.py"
BUILD_INSTALLER = REPO / "launcher" / "installer" / "build_installer.py"
BUILD_BUNDLE = REPO / "launcher" / "installer" / "build_bundle.py"


def load(name: str, path: Path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


qol = load("indica_qol_payload_tests", QOL_PAYLOAD)


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def write_zip(path: Path, entries: dict[str, bytes]) -> None:
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, data in sorted(entries.items()):
            archive.writestr(name, data)


def synthetic_cache(root: Path) -> tuple[Path, Path]:
    """Small self-consistent cache + manifest for refusal tests (no real payloads)."""
    cache = root / "cache"
    raw = cache / "raw"
    raw.mkdir(parents=True)
    archives = {
        "vicehook_archive": ("ViceHook-test.zip", {
            "bin/ViceHook.dll": b"fake vicehook core\n",
            "LICENSE": b"MIT fake vicehook license\n",
            "NOTICE.md": b"fake vicehook notice\n",
            "bin/ViceMenu.asi": b"excluded trainer\n",
        }),
        "vicehook_loader_archive": ("ViceHook-loader-test.zip", {
            "kelvaroq/ViceHookKelvaroq.dll": b"fake adapter\n",
            "LOADER.md": b"fake loader notes\n",
            "xinput1_4.dll": b"excluded proxy loader\n",
        }),
        "fairraces_archive": ("FairRaces-test.zip", {
            "FairRaces.asi": b"fake fairraces\n",
            "FairRaces.ini": b"enabled=1\n",
            "LICENSE": b"MIT fake fairraces license\n",
            "README.md": b"fake fairraces readme\n",
            "CHANGELOG.md": b"excluded changelog\n",
        }),
        "kerosene_archive": ("Kerosene-test.zip", {
            "mods/Kerosene.asi": b"fake kerosene\n",
            "mods/Kerosene/data.txt": b"data\n",
            "mods/Kerosene/update.bat": b"excluded updater\n",
            "mods/Kerosene/updater/install.bat": b"excluded installer\n",
            "mods/ViceHook.dll": b"excluded old vicehook 0.27\n",
            "bin/xinput1_4.dll": b"excluded old loader\n",
            "sdl3/SDL3.dll": b"excluded sdl3\n",
            "licenses/Kerosene-LICENSE.txt": b"MIT fake kerosene license\n",
            "licenses/SDL3-LICENSE.txt": b"zlib fake sdl3 license\n",
            "licenses/THIRD-PARTY.txt": b"fake third party\n",
            "licenses/ViceHook-LICENSE.txt": b"MIT fake vicehook license 2\n",
            "licenses/ViceHook-NOTICE.md": b"fake vicehook notice 2\n",
            "install.bat": b"excluded installer\n",
        }),
        "spotify_archive": ("vi_radio.zip", {"vi_radio.asi": b"fake spotify radio\n"}),
    }
    archive_sources = {}
    for sid, (filename, entries) in archives.items():
        data_path = raw / filename
        write_zip(data_path, entries)
        blob = data_path.read_bytes()
        archive_sources[sid] = {"filename": filename, "size": len(blob), "sha256": sha(blob), "url": f"https://example.invalid/{filename}"}

    spotify_asi = hashlib.sha256(b"fake spotify radio\n").hexdigest()
    aux = {
        "vicehook_sha256": ("ViceHook-test.zip.sha256", f"{archive_sources['vicehook_archive']['sha256']} *ViceHook-test.zip\n".encode(), "https://example.invalid/vicehook.sha256"),
        "vicehook_loader_sha256": ("ViceHook-loader-test.zip.sha256", f"{archive_sources['vicehook_loader_archive']['sha256']} *ViceHook-loader-test.zip\n".encode(), "https://example.invalid/loader.sha256"),
        "kerosene_sha256sums": ("Kerosene-SHA256SUMS.txt", f"{archive_sources['kerosene_archive']['sha256']}  Kerosene-test.zip\n".encode(), "https://example.invalid/kerosene.sums"),
        "spotify_sha256sums": ("Spotify-SHA256SUMS.txt", (f"{archive_sources['spotify_archive']['sha256']}  vi_radio.zip\n{spotify_asi}  vi_radio.asi\n").encode(), "https://example.invalid/spotify.sums"),
        "spotify_license": ("Spotify-LICENSE", b"MIT fake spotify license\n", "https://example.invalid/spotify.LICENSE"),
        "spotify_readme": ("Spotify-README.md", b"fake spotify readme\n", "https://example.invalid/spotify.README.md"),
    }
    fair_blob = (raw / archive_sources["fairraces_archive"]["filename"]).read_bytes()
    archive_sources["fairraces_archive"].update({"url": None, "origin": "synthetic local zip"})
    sources = []
    for sid in qol.CORE_SOURCE_IDS:
        if sid in archive_sources:
            source = {"id": sid, "component": "test", "version": "0", "role": "release_zip", **archive_sources[sid]}
        else:
            filename, data, url = aux[sid]
            (raw / filename).write_bytes(data)
            source = {"id": sid, "component": "test", "version": "0", "role": "aux", "filename": filename,
                      "size": len(data), "sha256": sha(data), "url": url}
        sources.append(source)
    assert archive_sources["fairraces_archive"]["sha256"] == sha(fair_blob)

    seeds = [
        {"path": "live/ViceHook.ini", "component": "vicehook", "policy": "seed_if_absent", "content": "[keys]\nconsole_key=none\nreload_key=none\n\n[updates]\ncheck=0\n"},
        {"path": "live/Kerosene/settings.ini", "component": "kerosene", "policy": "seed_if_absent", "content": "menu_key=F4\nupdate_check=0\nworkshop_consent=0\n"},
        {"path": "live/vi_radio.toml", "component": "spotify_radio", "policy": "seed_if_absent", "content": "auto_update = false\nauto_update_rc = false\ncontroller_skip = false\nalbum_art = true\n"},
    ]
    real = json.loads(QOL_MANIFEST.read_text(encoding="utf-8"))
    manifest = {
        "schema": 1, "kind": qol.MANIFEST_KIND, "product": "indica", "payload_set": "synthetic-test",
        "min_release": "0.3.1", "generated_utc": "2026-12-25T00:00:00Z",
        "tree_root": "qol", "install_root": "qol", "install_path": "{app}\\qol", "live_root": "qol/live",
        "licenses_root": "qol/licenses", "manifest_path": "{app}\\qol\\manifest.json",
        "bundled_components": real["bundled_components"],
        "native_store": real["native_store"],
        "download_only": real["download_only"],
        "parked_addons": real["parked_addons"],
        "launcher_seed": {"source": "{app}\\qol\\live", "target": "%LOCALAPPDATA%\\Indica\\qol\\live",
                          "policy": "seed_if_absent_never_overwrite_user_files"},
        "defaults": {"fair_races": True, "kerosene": True, "spotify_radio": False, "discord_presence": True},
        "components": real["components"], "sources": sources, "seed_files": seeds,
        "excluded": [{"entry": "mods/ViceHook.dll", "reason": "old vicehook 0.27.0", "sha256": "a08738a5029bc2d905a6c17699de9107b968a758dda68482fbde7ac5be86ce73"}],
        "files": [{"path": "live/vi_radio.asi", "size": len(b"fake spotify radio\n"), "sha256": spotify_asi}],
        "file_count": 0, "total_bytes": 0,
    }
    files = qol.selected_files(cache, manifest)
    manifest["files"] = [{"path": name, "size": len(data), "sha256": sha(data)} for name, data in sorted(files.items())]
    manifest["file_count"] = len(manifest["files"])
    manifest["total_bytes"] = sum(row["size"] for row in manifest["files"])
    qol.validate_manifest(manifest)
    manifest_path = root / "qol-manifest.json"
    manifest_path.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    qol.build_cache(cache, manifest_path)
    return cache, manifest_path


class DownloadCatalogTests(unittest.TestCase):
    """Download-on-toggle catalog is metadata only; never bundled or cached."""

    def setUp(self) -> None:
        self.manifest = json.loads(QOL_MANIFEST.read_text(encoding="utf-8"))
        self.catalog = self.manifest["download_only"]
        self.by_id = {entry["id"]: entry for entry in self.catalog["entries"]}

    def test_catalog_entries_and_pins(self) -> None:
        self.assertEqual(self.manifest["bundled_components"], ["vicehook", "vicehook_loader", "fairraces", "kerosene", "spotify_radio"])
        self.assertEqual([c["id"] for c in self.manifest["components"]], self.manifest["bundled_components"])
        self.assertEqual(list(self.by_id), ["leonida_motels", "homestead"])
        motels = self.by_id["leonida_motels"]
        self.assertEqual(motels["version"], "0.8.0")
        self.assertEqual(motels["author"], "sjackp")
        self.assertEqual(motels["official"]["asset_url"], "https://github.com/sjackp/leonida-motels/releases/download/v0.8.0/Leonida-Motels-v0.8.0.zip")
        self.assertEqual(motels["official"]["releases_url"], "https://github.com/sjackp/leonida-motels/releases")
        self.assertEqual(motels["official"]["asset_size"], 184562)
        self.assertEqual(motels["official"]["asset_sha256"], "981a59f82daa270d7e3c24122f5b961b7ec1e59f2d59ddb1c07078afe57a8990")
        self.assertEqual(motels["download"]["runtime_files"][0]["path"], "Motels.dll")
        self.assertEqual(motels["download"]["runtime_files"][0]["size"], 369664)
        self.assertEqual(motels["download"]["runtime_files"][0]["sha256"], "44c54683eeb0594d08f971ec6a44d2458cb07ef1e2aa6badd1f46171e75e66a0")
        self.assertIn("Motels.ini", motels["download"]["generated_files"][0]["path"])
        self.assertIn("All rights reserved", motels["license"]["name"] + " " + motels["license"]["copyright"])
        self.assertIn("NEVER bundle", motels["license"]["terms"])
        self.assertIn("sjackp", motels["license"]["credit"])
        self.assertIn("https://github.com/sjackp/leonida-motels", motels["license"]["credit_url"])
        self.assertIn("8 files total, 405,167 bytes", motels["download"]["verification"])
        self.assertIn("Motels.ini is created", motels["download"]["verification"])
        self.assertNotIn("local_verification", motels["download"])
        self.assertEqual(motels["install"]["store_root"], "%LOCALAPPDATA%\\Indica\\qol\\native")
        self.assertEqual([row["path"] for row in motels["install"]["store_layout"]], ["Motels.dll", "Motels.ini"])
        self.assertIn("qol\\native", motels["install"]["target_layout"])
        self.assertIn("Indica-managed", motels["install"]["native_load"])
        self.assertIn("Mods tab", motels["install"]["native_load"])
        self.assertNotIn("Option (a)", motels["install"]["native_load"])

        home = self.by_id["homestead"]
        self.assertEqual(home["version"], "0.4.1")
        self.assertEqual(home["author"], "svnvs")
        self.assertEqual(home["official"]["asset_url"], "https://git.gtahub.st/seven/homestead/releases/download/v0.4.1/Homestead-0.4.1.zip")
        self.assertEqual(home["official"]["releases_url"], "https://git.gtahub.st/seven/homestead/releases")
        self.assertEqual(home["official"]["release_url"], "https://git.gtahub.st/seven/homestead/releases/tag/v0.4.1")
        self.assertEqual(home["official"]["release_tag"], "v0.4.1")
        self.assertEqual(home["official"]["release_id"], 19364)
        self.assertEqual(home["official"]["published_utc"], "2026-12-25T14:16:06Z")
        self.assertEqual(home["official"]["asset_size"], 95700570)
        self.assertEqual(home["official"]["asset_sha256"], "42a37d1b0aec6cae58681b01769cc501409c94f744cea33852c53e9142cac23d")
        self.assertEqual(home["official"]["checksum_url"], "https://git.gtahub.st/seven/homestead/releases/download/v0.4.1/SHA256SUMS.txt")
        self.assertEqual(home["official"]["checksum_size"], 180)
        self.assertEqual(home["official"]["checksum_sha256"], "e08a3262379ea56fbbf12ed0740a41823a63462e982fff63ea88b725cb481cff")
        self.assertIn("Homestead-0.4.1.zip", home["official"]["warning"])
        self.assertIn("Christmas-1.hsp", home["official"]["warning"])
        self.assertEqual(home["download"]["runtime_files"][0]["path"], "homestead.dll")
        self.assertEqual(home["download"]["runtime_files"][0]["size"], 39335424)
        self.assertEqual(home["download"]["runtime_files"][0]["sha256"], "b5181b7a6acae0cbd8afed1ababd906c3ca4740442bf0e24900da1f988a0d1be")
        folder = home["download"]["runtime_files"][1]
        self.assertEqual((folder["path"], folder["file_count"], folder["total_bytes"]), ("Homestead/", 3429, 55833948))
        self.assertIn("personal play and share links only", home["license"]["name"])
        self.assertIn("NEVER bundle, mirror, rehost", home["license"]["terms"])
        self.assertEqual(home["license"]["license_url"], "https://git.gtahub.st/seven/homestead/raw/tag/v0.4.1/LICENSE.md")
        self.assertEqual(home["license"]["license_url_size"], 1925)
        self.assertEqual(home["license"]["license_url_sha256"], "ffeb610186ee016b9ba82b255e193d295c5584ee3433f9e00f562b22c3fc4fdd")
        self.assertIs(home["license"]["license_in_archive"], False)
        self.assertIn("not inside the ZIP", home["license"]["notice_source"])
        self.assertIn("95,169,372", home["download"]["verification"])
        self.assertIn("90.8 MiB", home["download"]["verification"])
        self.assertIn("55,833,948", home["download"]["verification"])
        self.assertIn("3,429", home["download"]["archive_layout"])
        self.assertIn("3,430", home["download"]["archive_layout"])
        self.assertIn("95,169,372", home["download"]["archive_layout"])
        self.assertIn("90.8 MiB", home["download"]["archive_layout"])
        self.assertNotIn("local_verification", home["download"])
        self.assertEqual(home["install"]["store_root"], "%LOCALAPPDATA%\\Indica\\qol\\native")
        self.assertEqual([row["path"] for row in home["install"]["store_layout"]], ["homestead.dll", "Homestead/"])
        self.assertEqual(home["install"]["store_layout"][1]["file_count"], 3429)
        self.assertEqual(home["install"]["store_layout"][1]["total_bytes"], 55833948)
        self.assertIn("qol\\native", home["install"]["target_layout"])
        self.assertIn("Indica-managed", home["install"]["native_load"])
        self.assertIn("Mods tab", home["install"]["native_load"])
        self.assertNotIn("Option (a)", home["install"]["native_load"])
        self.assertIn("Christmas-1.hsp", home["install"]["requires"])
        self.assertIn("not bundled", home["install"]["requires"].lower())
        self.assertIn("Controller shortcut", home["install"]["features"])
        self.assertIn("Off", home["install"]["features"])
        self.assertIn("~91 MB", home["ui"]["size_label"])
        self.assertIn("90.8 MiB", home["ui"]["size_label"])
        self.assertIn("tag/v0.4.1/LICENSE.md", home["ui"]["credit_link"])
        self.assertIn("LICENSE.md is not inside the ZIP", home["ui"]["credit_link"])
        self.assertIn("Christmas-1.hsp", home["ui"]["toggle_flow"])
        self.assertIn("Christmas-1.hsp", home["ui"]["offline_or_error"])
        self.assertIn("never claim Homestead is MIT", home["ui"]["notices"])
        self.assertIn("Christmas-1.hsp", home["ui"]["notices"])
        self.assertIn("do not use the Homestead.exe installer/updater path", home["ui"]["notices"])
        self.assertFalse(any("christmas" in str(row.get("path", "")).lower() or str(row.get("path", "")).lower().endswith(".hsp") for row in home["download"]["runtime_files"]), "optional Christmas pack must not be a runtime pin")
        self.assertFalse(any("christmas" in str(row.get("path", "")).lower() or str(row.get("path", "")).lower().endswith(".hsp") for row in self.manifest["files"]), "optional Christmas pack must not be bundled")
        self.assertTrue(any("Christmas-1.hsp" in str(row.get("entry", "")) for row in self.manifest["excluded"]), "optional Christmas pack must be recorded as excluded")
        native = self.manifest["native_store"]
        self.assertEqual(native["path"], "%LOCALAPPDATA%\\Indica\\qol\\native")
        self.assertEqual(native["qol_relative"], "native")
        self.assertIs(native["shipped_in_release_tree"], False)
        self.assertEqual(native["bundled_live_path"], "qol/live")
        self.assertIn("Indica-managed", native["note"])
        self.assertIn("qol\\live", native["note"])

        for entry in (motels, home):
            for key in ("bundled", "installer_included", "cache_included", "default_enabled"):
                self.assertIs(entry[key], False)
            self.assertEqual(entry["delivery"], "download_on_toggle")
            for ui_key in ("default", "size_label", "credit_link", "toggle_flow", "offline_or_error"):
                self.assertTrue(entry["ui"][ui_key], f"{entry['id']} UI {ui_key}")

    def test_parked_garage_addon_not_offered(self) -> None:
        parked = self.manifest["parked_addons"]
        self.assertEqual([p["id"] for p in parked], ["garage_homestead_addon"])
        entry = parked[0]
        self.assertEqual(entry["status"], "parked_not_offered")
        self.assertEqual(entry["name"], "Garage Homestead Add-on")
        self.assertEqual(entry["version"], "0.6")
        for key in ("bundled", "catalog_approved", "download_offered", "installer_included", "cache_included"):
            self.assertIs(entry[key], False)
        self.assertNotIn("garage_homestead_addon", self.by_id)
        self.assertIn("live-verified", entry["revisit_condition"])
        self.assertIn("VISE", entry["reason"])

    def test_shipped_manifest_has_product_facing_wording(self) -> None:
        markers = ("reviewer", "option (a)", "a1/lead", "phase 0", "manual-test", "plan's", "user manual", "not copied", "end-of-cycle pgo", "local_verification")
        found = []

        def walk(value, path=""):
            if isinstance(value, dict):
                for key, item in value.items():
                    if key == "local_verification":
                        found.append(f"{path}/{key} (field)")
                    walk(item, f"{path}/{key}")
            elif isinstance(value, list):
                for index, item in enumerate(value):
                    walk(item, f"{path}[{index}]")
            elif isinstance(value, str):
                lower = value.lower()
                for marker in markers:
                    if marker in lower:
                        found.append(f"{path}: {marker}")

        walk(self.manifest)
        self.assertEqual(found, [], f"internal process wording in shipped QoL manifest: {found}")
        self.assertIn("Native QoL mods are loaded separately from the Indica-managed store", self.by_id["leonida_motels"]["install"]["native_load"])
        self.assertIn("Native QoL mods are loaded separately from the Indica-managed store", self.by_id["homestead"]["install"]["native_load"])
        self.assertIn("Fair Races 0.4.1 Windows zip", self.manifest["sources"][4]["provenance"])
        self.assertIn("Not available:", self.manifest["parked_addons"][0]["reason"])

    def test_no_download_only_or_parked_files_in_bundled_manifest(self) -> None:
        paths = [row["path"].lower() for row in self.manifest["files"]]
        hashes = {row["sha256"] for row in self.manifest["files"]}
        names = ("motels.dll", "motels.ini", "homestead.dll", "garagehomesteadaddon.asi", "garage-homestead-addon-map.luau")
        for path in paths:
            for bad in names:
                self.assertNotIn(bad, path)
        self.assertFalse(hashes & {
            "98" + "1a59f82daa270d7e3c24122f5b961b7ec1e59f2d59ddb1c07078afe57a8990",
            "44c54683eeb0594d08f971ec6a44d2458cb07ef1e2aa6badd1f46171e75e66a0",
            "42a37d1b0aec6cae58681b01769cc501409c94f744cea33852c53e9142cac23d",
            "b5181b7a6acae0cbd8afed1ababd906c3ca4740442bf0e24900da1f988a0d1be",
        })

    def test_catalog_tampering_is_refused(self) -> None:
        data = json.loads(QOL_MANIFEST.read_text(encoding="utf-8"))
        mutations = [
            lambda m: m["download_only"]["entries"][0].update({"bundled": True}),
            lambda m: m["download_only"]["entries"][0].update({"default_enabled": True}),
            lambda m: m["download_only"]["entries"][0]["official"].update({"asset_url": "https://example.invalid/motels.zip"}),
            lambda m: m["download_only"]["entries"][1]["official"].update({"asset_sha256": "0" * 64}),
            lambda m: m["download_only"]["entries"][1]["download"]["runtime_files"][0].update({"sha256": "0" * 64}),
            lambda m: m["download_only"]["entries"][1]["license"].update({"license_url": "https://example.invalid/LICENSE.md"}),
            lambda m: m["download_only"]["entries"][1]["license"].update({"license_in_archive": True}),
            lambda m: m["download_only"]["entries"][1]["download"]["runtime_files"].append({"path": "Christmas-1.hsp", "size": 1, "sha256": "0" * 64}),
            lambda m: m["native_store"].update({"path": "%LOCALAPPDATA%\\Indica\\qol\\live"}),
            lambda m: m["native_store"].update({"note": "Reviewer-approved Option (a) in principle"}),
            lambda m: m["download_only"]["entries"][0]["install"].update({"store_root": "%LOCALAPPDATA%\\Indica\\qol\\live"}),
            lambda m: m["download_only"]["entries"][0]["install"].update({"native_load": "Option (a) approved in principle"}),
            lambda m: m["download_only"]["entries"][0]["download"].pop("verification"),
            lambda m: m["download_only"]["entries"][1]["install"].update({"store_layout": [{"path": "home.dll"}]}),
            lambda m: m["parked_addons"][0].update({"reason": "User manual-test copy exists"}),
            lambda m: m["download_only"]["entries"].append({"id": "garage_homestead_addon"}),
            lambda m: m["parked_addons"][0].update({"download_offered": True}),
            lambda m: m.update({"bundled_components": m["bundled_components"] + ["homestead"]}),
            lambda m: m["files"].append({"path": "live/Motels.dll", "size": 1, "sha256": "1" * 64}),
            lambda m: m["download_only"]["entries"][0]["download"].update({"expected_sha256": "0" * 64}),
        ]
        for mutate in mutations:
            broken = json.loads(json.dumps(data))
            mutate(broken)
            with self.assertRaises(qol.QolError):
                qol.validate_manifest(broken)


class SyntheticQolTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = Path(tempfile.mkdtemp(prefix="indica-qol-test-"))
        self.cache, self.manifest = synthetic_cache(self.tmp)

    def tearDown(self) -> None:
        shutil.rmtree(self.tmp, ignore_errors=True)

    def test_build_verify_stage_and_archive(self) -> None:
        manifest = qol.verify_cache(self.cache, self.manifest)
        self.assertNotIn("live/Kerosene/update.bat", [r["path"] for r in manifest["files"]])
        self.assertNotIn("mods/ViceHook.dll", [r["path"] for r in manifest["files"]])
        self.assertIn("live/Kerosene/data.txt", [r["path"] for r in manifest["files"]])
        entries = qol.portable_entries(self.cache, self.manifest)
        self.assertEqual(len(entries), manifest["file_count"] + 1)
        self.assertTrue(all(name.startswith("qol/") for name in entries))
        tree = self.tmp / "tree"
        tree.mkdir()
        self.assertEqual(qol.stage_tree(self.cache, tree, manifest_path=self.manifest), manifest["file_count"] + 1)
        qol.verify_tree(tree, self.manifest)
        with self.assertRaises(qol.QolError):
            qol.stage_tree(self.cache, tree, manifest_path=self.manifest)  # no --replace
        self.assertEqual(qol.stage_tree(self.cache, tree, replace=True, manifest_path=self.manifest), manifest["file_count"] + 1)
        archive = self.tmp / "portable.zip"
        with zipfile.ZipFile(archive, "w") as zf:
            for name, data in entries.items():
                zf.writestr(name, data)
        self.assertEqual(qol.verify_archive(archive, self.manifest), manifest["file_count"] + 1)

    def test_tamper_missing_wrong_hash_and_forbidden_refusals(self) -> None:
        tree = self.tmp / "tree"
        tree.mkdir()
        qol.stage_tree(self.cache, tree, manifest_path=self.manifest)
        (tree / "qol" / "live" / "vi_radio.asi").write_bytes(b"tampered\n")
        with self.assertRaises(qol.QolError):
            qol.verify_tree(tree, self.manifest)
        shutil.rmtree(tree / "qol")
        qol.stage_tree(self.cache, tree, manifest_path=self.manifest)
        (tree / "qol" / "live" / "extra.dll").write_bytes(b"extra")
        with self.assertRaises(qol.QolError):
            qol.verify_tree(tree, self.manifest)
        (tree / "qol" / "live" / "extra.dll").unlink()
        (tree / "qol" / "manifest.json").write_text("{}\n", encoding="utf-8")
        with self.assertRaises(qol.QolError):
            qol.verify_tree(tree, self.manifest)

        # Raw archive/hash/checksum failures fail closed.
        raw_zip = self.cache / "raw" / "Kerosene-test.zip"
        saved = raw_zip.read_bytes()
        raw_zip.write_bytes(saved + b"x")
        with self.assertRaises(qol.QolError):
            qol.verify_cache(self.cache, self.manifest)
        raw_zip.write_bytes(saved)
        sums = self.cache / "raw" / "Spotify-SHA256SUMS.txt"
        sums_saved = sums.read_bytes()
        sums.write_bytes(b"0" * 64 + b"  vi_radio.zip\n")
        with self.assertRaises(qol.QolError):
            qol.verify_cache(self.cache, self.manifest)
        sums.write_bytes(sums_saved)
        (self.cache / "raw" / "Spotify-LICENSE").unlink()
        with self.assertRaises(qol.QolError):
            qol.verify_cache(self.cache, self.manifest)

    def test_manifest_schema_and_path_refusals(self) -> None:
        data = json.loads(self.manifest.read_text(encoding="utf-8"))
        for mutate in (
            lambda m: m.pop("sources"),
            lambda m: m["sources"][0].update({"sha256": "not-a-hash"}),
            lambda m: m["files"].append({"path": "../evil.dll", "size": 1, "sha256": "0" * 64}),
            lambda m: m["files"].append({"path": "live/Kerosene/update.bat", "size": 1, "sha256": "0" * 64}),
            lambda m: m["seed_files"][1].update({"content": "menu_key=F4\nupdate_check=1\n"}),
            lambda m: m.update({"install_path": "{app}\\other"}),
        ):
            broken = json.loads(json.dumps(data))
            mutate(broken)
            with self.assertRaises(qol.QolError):
                qol.validate_manifest(broken)


class RealCacheQolTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.cache = qol.default_cache_root()
        if not (cls.cache / "qol").is_dir():
            raise unittest.SkipTest(f"pinned QoL cache not present: {cls.cache}")

    def test_kerosene_seed_disables_all_other_hotkeys_and_network(self) -> None:
        manifest = qol.load_manifest()
        seed = next(s for s in manifest["seed_files"] if s["path"] == "live/Kerosene/settings.ini")
        content = seed["content"]
        values = {}
        for line in content.splitlines():
            if not line or line.startswith("#"):
                continue
            key, sep, value = line.partition("=")
            self.assertEqual(sep, "=", line)
            self.assertNotIn(key, values, key)
            values[key] = value
        self.assertEqual(values["menu_key"], "F4")
        hotkeys = (
            "clean_key", "ghost_key", "noclip_key", "first_person_key", "waypoint_key",
            "undo_teleport_key", "auto_drive_key", "vehicle_jump_key", "restore_character_key",
            "spooner_key", "search_key", "favorites_key", "favorite_row_key",
            "menu_pad", "clean_pad", "ghost_pad", "noclip_pad", "first_person_pad",
            "waypoint_pad", "undo_teleport_pad", "auto_drive_pad", "vehicle_jump_pad",
            "restore_character_pad", "spooner_pad", "search_pad", "favorites_pad",
            "favorite_row_pad", "reload_plugins_pad",
        )
        for key in hotkeys:
            self.assertEqual(values.get(key), "none", key)
        for key in ("update_check", "workshop_consent", "workshop_enabled", "workshop_check_start", "workshop_auto_themes"):
            self.assertEqual(values.get(key), "0", key)
        self.assertNotIn("=auto", content)
        self.assertNotIn("F12", content)
        self.assertNotIn("=F7", content)
        self.assertNotIn("=Insert", content)
        expected_keys = {"menu_key", *hotkeys, "update_check", "workshop_consent", "workshop_enabled",
                         "workshop_check_start", "workshop_auto_themes"}
        self.assertEqual(set(values), expected_keys)
        encoded = content.encode("utf-8")
        row = next(r for r in manifest["files"] if r["path"] == "live/Kerosene/settings.ini")
        self.assertEqual(row["size"], len(encoded))
        self.assertEqual(row["sha256"], qol.sha256_bytes(encoded))
        cached = (self.cache / "qol" / "live" / "Kerosene" / "settings.ini").read_text(encoding="utf-8")
        self.assertEqual(cached, content)

    def test_real_cache_pins_and_keys(self) -> None:
        info = qol.summary(self.cache)
        self.assertEqual(info["manifest_sha256"], "943d1e732d6b0e1dec05a354a1c8189e0c3281dc2a4053681de28c0833147c7a")
        self.assertEqual(info["file_count"], 258)
        self.assertEqual(info["total_bytes"], 27695222)
        self.assertEqual(info["live_files"], 246)
        self.assertEqual(info["license_files"], 12)
        self.assertEqual(info["release_tree_files_including_manifest"], 259)
        manifest = qol.load_manifest()
        hashes = {row["path"]: row["sha256"] for row in manifest["files"]}
        expected = {
            "live/ViceHook.dll": "5e119d75f41d8a36635056b25cb0cbff9c8e3d8ea0dbd563ce858852ae57df7d",
            "live/ViceHookKelvaroq.dll": "16735793264cebc42cb0cc0a0a1611d7b914796e2c71686b060bd5c7ca5f0a3f",
            "live/Kerosene.asi": "9c786545d6342fbc806b66e545f13c6aee26d98b61270a4c347f7d7d977e6e1c",
            "live/FairRaces.asi": "5a85dac618570b7874f0584fb72648e85b7c5bc6af7f3de5dca3a95caea96f35",
            "live/vi_radio.asi": "4c50211473a668181ea306d74473db579556193f0b48757c3fa7138b2694030c",
            "licenses/ViceHook/LICENSE": "fe15bbb2017be99571f485bf0c811f8aab5ea858ab18d776c45d077245838cfb",
            "licenses/Kerosene/Kerosene-LICENSE.txt": "b02fe5bfe7a3d44c52223b68621d5455e01a3e0e5694893b59c42a4f1e9ecd18",
            "licenses/Spotify/LICENSE": "7ec50e34bdb7fc2f6ef1a547e63c5d475bc0bf02a34ff96e49fee1fc813cb9dc",
        }
        for path, digest in expected.items():
            self.assertEqual(hashes[path], digest, path)
        # Old Kerosene 0.27.0 ViceHook/loader/scripts never ship.
        for bad in qol.KNOWN_BAD_SHA256:
            self.assertNotIn(bad, hashes.values())
        self.assertNotIn("live/Kerosene/update.bat", hashes)
        self.assertNotIn("live/Kerosene/update.sh", hashes)
        self.assertNotIn("live/ViceHook.ini.old", hashes)
        # Seeds carry the locked defaults.
        tree = Path(tempfile.mkdtemp(prefix="indica-qol-real-tree-"))
        try:
            qol.stage_tree(self.cache, tree)
            settings = (tree / "qol" / "live" / "Kerosene" / "settings.ini").read_text(encoding="utf-8")
            self.assertIn("menu_key=F4", settings)
            self.assertIn("update_check=0", settings)
            self.assertIn("workshop_consent=0", settings)
            hook = (tree / "qol" / "live" / "ViceHook.ini").read_text(encoding="utf-8")
            self.assertIn("console_key=none", hook)
            self.assertIn("reload_key=none", hook)
            self.assertIn("[updates]\ncheck=0", hook)
            radio = (tree / "qol" / "live" / "vi_radio.toml").read_text(encoding="utf-8")
            self.assertIn("auto_update = false", radio)
            self.assertIn("auto_update_rc = false", radio)
            self.assertEqual(len(qol.portable_entries(self.cache)), 259)
            # Packaging scripts refuse missing/tampered qol trees.
            release_tree = load("indica_release_tree_test", RELEASE_TREE)
            release_tree.check_qol(tree)
            (tree / "qol" / "live" / "vi_radio.asi").write_bytes(b"tampered")
            with contextlib.redirect_stderr(io.StringIO()):
                with self.assertRaises(SystemExit):
                    release_tree.check_qol(tree)
            with self.assertRaises(Exception):
                qol.verify_tree(tree)
        finally:
            shutil.rmtree(tree, ignore_errors=True)

    def test_cache_has_no_download_only_or_parked_files(self) -> None:
        forbidden_names = ("motels", "homestead", "garagehomestead", "christmas", ".hsp")
        forbidden_hashes = set()
        for entry in qol.load_manifest()["download_only"]["entries"]:
            forbidden_hashes.add(entry["official"]["asset_sha256"])
            for row in entry["download"]["runtime_files"]:
                if "sha256" in row:
                    forbidden_hashes.add(row["sha256"])
        for path in sorted(self.cache.rglob("*")):
            if not path.is_file():
                continue
            rel = path.relative_to(self.cache).as_posix()
            self.assertFalse(any(word in rel.lower() for word in forbidden_names), f"download-only or optional pack name in cache: {rel}")
            if rel not in ("manifest.json", "retrieval.json", "qol/manifest.json"):
                self.assertNotIn(qol.sha256_file(path), forbidden_hashes, f"download-only binary in cache: {rel}")


class PackagingIntegrationTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.cache = qol.default_cache_root()
        if not (cls.cache / "qol").is_dir():
            raise unittest.SkipTest(f"pinned QoL cache not present: {cls.cache}")

    def test_package_windows_and_installer_helpers(self) -> None:
        package_windows = load("indica_package_windows_test", PACKAGE_WINDOWS)
        entries = package_windows.qol_package_files(self.cache)
        self.assertEqual(len(entries), 259)
        self.assertIn("qol/manifest.json", entries)
        self.assertIn("qol/live/ViceHook.dll", entries)
        self.assertEqual(entries["qol/live/ViceHookKelvaroq.dll"], (self.cache / "qol/live/ViceHookKelvaroq.dll").read_bytes())
        for name in entries:
            for word in ("motels", "homestead", "garagehomestead"):
                self.assertNotIn(word, name.lower(), f"download-only/parked item in package payload: {name}")
        with tempfile.TemporaryDirectory(prefix="indica-qol-missing-") as tmp:
            with self.assertRaises(ValueError):
                package_windows.qol_package_files(Path(tmp) / "absent")

        installer = load("indica_build_installer_test", BUILD_INSTALLER)
        bundle = load("indica_build_bundle_test", BUILD_BUNDLE)
        iss = (REPO / "launcher" / "installer" / "indica.iss").read_text(encoding="utf-8")
        for word in ("motels", "homestead", "garagehomestead", "leonida"):
            self.assertNotIn(word, iss.lower(), f"download-only add-on in installer script: {word}")
        with tempfile.TemporaryDirectory(prefix="indica-qol-installer-") as tmp:
            tree = Path(tmp) / "tree"
            tree.mkdir()
            with self.assertRaises(ValueError):
                installer.check_qol_tree(tree)
            with self.assertRaises(ValueError):
                bundle.check_qol_tree(tree)
            qol.stage_tree(self.cache, tree)
            installer.check_qol_tree(tree)
            bundle.check_qol_tree(tree)
            for path in tree.rglob("*"):
                rel = path.relative_to(tree).as_posix().lower()
                self.assertFalse(any(word in rel for word in ("motels", "homestead", "garagehomestead")), rel)
            (tree / "qol" / "manifest.json").write_text("{}\n", encoding="utf-8")
            with self.assertRaises(Exception):
                installer.check_qol_tree(tree)
            with self.assertRaises(Exception):
                bundle.check_qol_tree(tree)

    def test_release_tree_qol_plugin_uses_native_vc_runtime(self) -> None:
        release_tree = load("indica_release_tree_qol_test", RELEASE_TREE)
        with tempfile.TemporaryDirectory(prefix="indica-qol-release-tree-") as tmp:
            tree = Path(tmp)
            (tree / "qol" / "live").mkdir(parents=True)
            shutil.copyfile(self.cache / "qol" / "live" / "vi_radio.asi", tree / "qol" / "live" / "vi_radio.asi")
            names = ["qol/live/vi_radio.asi"]
            self.assertEqual(release_tree.missing_runtime(tree, names), ["native/vcruntime140.dll"])
            (tree / "native").mkdir()
            shutil.copyfile(REPO / "bin" / "native" / "vcruntime140.dll", tree / "native" / "vcruntime140.dll")
            self.assertEqual(release_tree.missing_runtime(tree, names + ["native/vcruntime140.dll"]), [])

    def test_build_payload_includes_qol_and_rejects_tamper(self) -> None:
        build_tools = load("indica_test_build_tools", REPO / "tools" / "indica-update" / "test_build_tools.py")
        with tempfile.TemporaryDirectory(prefix="indica-qol-payload-") as tmp:
            tree = Path(tmp) / "tree"
            tree.mkdir()
            build_tools.write_tree(tree)
            out = Path(tmp) / "indica-payload.zip"
            parity = Path(tmp) / "parity.json"
            result = subprocess.run([sys.executable, str(BUILD_PAYLOAD), "--tree", str(tree), "--version", "0.3.1",
                                     "--out", str(out), "--parity-out", str(parity)], capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(qol.verify_archive(out), 259)
            with zipfile.ZipFile(out) as archive:
                for name in archive.namelist():
                    for word in ("motels", "homestead", "garagehomestead"):
                        self.assertNotIn(word, name.lower(), f"download-only/parked item in payload: {name}")
            report = json.loads(parity.read_text(encoding="utf-8"))
            self.assertEqual(report["groups"]["qol"], 259)
            self.assertEqual(report["qol"]["file_count"], 259)
            self.assertEqual(report["qol"]["manifest_sha256"], qol.sha256_file(QOL_MANIFEST))

            # Tampering a qol file must fail closed before any payload is written.
            (tree / "qol" / "live" / "vi_radio.asi").write_bytes(b"tampered")
            out2 = Path(tmp) / "bad.zip"
            bad = subprocess.run([sys.executable, str(BUILD_PAYLOAD), "--tree", str(tree), "--version", "0.3.1",
                                  "--out", str(out2)], capture_output=True, text=True)
            self.assertNotEqual(bad.returncode, 0)
            self.assertIn("qol", bad.stderr.lower())
            self.assertFalse(out2.exists())
            # Missing qol/ must fail closed via the installer validation path too.
            shutil.rmtree(tree / "qol")
            bad_installer = subprocess.run([sys.executable, str(BUILD_INSTALLER), "--tree", str(tree), "--version", "0.3.1",
                                            "--out", str(Path(tmp) / "out")], capture_output=True, text=True)
            self.assertNotEqual(bad_installer.returncode, 0)
            self.assertIn("qol/manifest.json", bad_installer.stderr + bad_installer.stdout)


if __name__ == "__main__":
    unittest.main(verbosity=2)
