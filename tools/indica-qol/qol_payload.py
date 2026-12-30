#!/usr/bin/env python3
# Copyright (C) 2026 the Coroq contributors and Indica contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Pinned Indica 0.3.1 QoL add-on payload cache, manifest and release-tree helper.

The third-party QoL payloads are NOT committed as binaries. Their official
archives live in an external pinned cache (``$INDICA_QOL_CACHE``, or by default
a sibling ``payload-cache/indica-0.3.1-qol`` folder under the repository's
parent or grandparent directory) together with an extracted ``qol/`` tree and a
copy of ``qol-manifest.json``. Every archive and every extracted file is pinned
by size and SHA-256 in ``tools/indica-qol/qol-manifest.json``. Build scripts fail
closed when the cache is missing, incomplete or does not match the pins.

Layout of the released ``qol/`` folder (installed to ``{app}\\qol`` and seeded
by the launcher to ``%LOCALAPPDATA%\\Indica\\qol\\live``)::

    qol/manifest.json
    qol/live/ViceHook.dll
    qol/live/ViceHookKelvaroq.dll
    qol/live/ViceHook.ini
    qol/live/Kerosene.asi
    qol/live/Kerosene/...
    qol/live/Kerosene/themes/{indica-purple-haze.ini,indica-logo.png,indica-purple-haze-credits.txt}
    qol/live/FairRaces.asi
    qol/live/FairRaces.ini
    qol/live/vi_radio.asi
    qol/live/vi_radio.toml
    qol/licenses/ViceHook/{LICENSE,NOTICE.md,LOADER.md}
    qol/licenses/FairRaces/{LICENSE,README.md}
    qol/licenses/Kerosene/{Kerosene-LICENSE.txt,SDL3-LICENSE.txt,THIRD-PARTY.txt,ViceHook-LICENSE.txt,ViceHook-NOTICE.md}
    qol/licenses/Indica-Purple-Haze/CREDITS.txt
    qol/licenses/Spotify/{LICENSE,README.md}

Nothing here executes any payload or touches user data, saves, settings or
published release artifacts. The cache contains only official archives,
extracted files and the pinned manifest.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import sys
import tempfile
import urllib.request
import zipfile
from datetime import datetime, timezone
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO_ROOT = HERE.parents[1]
MANIFEST_PATH = HERE / "qol-manifest.json"
CACHE_DIRNAME = "indica-0.3.1-qol"
USER_AGENT = "indica-0.3.1-qol-payload-pin/1.0 (offline packaging; no execution)"

MANIFEST_SCHEMA = 1
MANIFEST_KIND = "indica-qol-payload-manifest"
TREE_ROOT = "qol"
INSTALL_PATH = "{app}\\qol"
LIVE_PATH = "{app}\\qol\\live"
LICENSES_PATH = "{app}\\qol\\licenses"
MANIFEST_INSTALL_PATH = "{app}\\qol\\manifest.json"
SEED_SOURCE = "{app}\\qol\\live"
SEED_TARGET = "%LOCALAPPDATA%\\Indica\\qol\\live"
LIVE_ROOT = "qol/live"
LICENSES_ROOT = "qol/licenses"

CORE_SOURCE_IDS = (
    "vicehook_archive",
    "vicehook_sha256",
    "vicehook_loader_archive",
    "vicehook_loader_sha256",
    "fairraces_archive",
    "kerosene_archive",
    "kerosene_sha256sums",
    "spotify_archive",
    "spotify_sha256sums",
    "spotify_license",
    "spotify_readme",
)

LIVE_BINARIES = (
    "live/ViceHook.dll",
    "live/ViceHookKelvaroq.dll",
    "live/Kerosene.asi",
    "live/FairRaces.asi",
    "live/vi_radio.asi",
)
REQUIRED_LIVE = LIVE_BINARIES + (
    "live/ViceHook.ini",
    "live/FairRaces.ini",
    "live/vi_radio.toml",
    "live/Kerosene/settings.ini",
)
REQUIRED_LICENSES = (
    "licenses/ViceHook/LICENSE",
    "licenses/ViceHook/NOTICE.md",
    "licenses/ViceHook/LOADER.md",
    "licenses/FairRaces/LICENSE",
    "licenses/FairRaces/README.md",
    "licenses/Kerosene/Kerosene-LICENSE.txt",
    "licenses/Kerosene/SDL3-LICENSE.txt",
    "licenses/Kerosene/THIRD-PARTY.txt",
    "licenses/Kerosene/ViceHook-LICENSE.txt",
    "licenses/Kerosene/ViceHook-NOTICE.md",
    "licenses/Indica-Purple-Haze/CREDITS.txt",
    "licenses/Spotify/LICENSE",
    "licenses/Spotify/README.md",
)
INDICA_THEME_DIR = HERE / "indica-purple-haze"
INDICA_THEME_FILES = (
    ("live/Kerosene/themes/indica-purple-haze.ini", "indica-purple-haze.ini"),
    ("live/Kerosene/themes/indica-logo.png", "indica-logo.png"),
    ("live/Kerosene/themes/indica-purple-haze-credits.txt", "indica-purple-haze-credits.txt"),
    ("licenses/Indica-Purple-Haze/CREDITS.txt", "indica-purple-haze-credits.txt"),
)
REQUIRED_THEME = tuple(path for path, _ in INDICA_THEME_FILES)
INDICA_THEME_PINS = {
    "live/Kerosene/themes/indica-purple-haze.ini": (2753, "5365cc4379a1a0e798683ff2ee6572dc2a9401521ace6ad2a554ebafce21c609"),
    "live/Kerosene/themes/indica-logo.png": (56998, "e846a0eecc0078c395d2835f101261d319647d150cca4d8e55437a6abec12ba7"),
    "live/Kerosene/themes/indica-purple-haze-credits.txt": (2032, "bd16b4f9eac739167caa44656e182ffa1830439d8b5ec050bc3c4f72a9efe076"),
    "licenses/Indica-Purple-Haze/CREDITS.txt": (2032, "bd16b4f9eac739167caa44656e182ffa1830439d8b5ec050bc3c4f72a9efe076"),
}
SEED_PATHS = (
    "live/ViceHook.ini",
    "live/Kerosene/settings.ini",
    "live/vi_radio.toml",
)
BUNDLED_COMPONENTS = (
    "vicehook",
    "vicehook_loader",
    "fairraces",
    "kerosene",
    "spotify_radio",
)
DOWNLOAD_ONLY_PINS = {
    "leonida_motels": {
        "name": "Leonida Motels",
        "author": "sjackp",
        "version": "0.8.0",
        "asset_name": "Leonida-Motels-v0.8.0.zip",
        "asset_url": "https://github.com/sjackp/leonida-motels/releases/download/v0.8.0/Leonida-Motels-v0.8.0.zip",
        "asset_size": 184562,
        "asset_sha256": "981a59f82daa270d7e3c24122f5b961b7ec1e59f2d59ddb1c07078afe57a8990",
        "releases_url": "https://github.com/sjackp/leonida-motels/releases",
        "runtime_path": "Motels.dll",
        "runtime_size": 369664,
        "runtime_sha256": "44c54683eeb0594d08f971ec6a44d2458cb07ef1e2aa6badd1f46171e75e66a0",
    },
    "homestead": {
        "name": "Homestead",
        "author": "svnvs",
        "version": "0.4.1",
        "asset_name": "Homestead-0.4.1.zip",
        "asset_url": "https://git.gtahub.st/seven/homestead/releases/download/v0.4.1/Homestead-0.4.1.zip",
        "asset_size": 95700570,
        "asset_sha256": "42a37d1b0aec6cae58681b01769cc501409c94f744cea33852c53e9142cac23d",
        "releases_url": "https://git.gtahub.st/seven/homestead/releases",
        "runtime_path": "homestead.dll",
        "runtime_size": 39335424,
        "runtime_sha256": "b5181b7a6acae0cbd8afed1ababd906c3ca4740442bf0e24900da1f988a0d1be",
    },
}
PARKED_ADDON_IDS = ("garage_homestead_addon",)
PUBLIC_WORDING_MARKERS = (
    "placeholder",
    "todo",
    "tbd",
    "internal draft",
)


# Kerosene's official larp archive contains launcher/update scripts and its own
# old ViceHook 0.27.0 files. None of those belong in the managed QoL runtime.
KEROSENE_EXCLUDED_ENTRIES = {
    "mods/Kerosene/update.bat",
    "mods/Kerosene/update.sh",
    "mods/Kerosene/updater/install.bat",
    "mods/Kerosene/updater/install.sh",
}
KEROSENE_EXCLUDED_LIVE_ENTRIES = (
    "live/Kerosene/update.bat",
    "live/Kerosene/update.sh",
    "live/Kerosene/updater/install.bat",
    "live/Kerosene/updater/install.sh",
)

# Security guard: never ship these old or vendor-installer artifacts in qol/.
KNOWN_BAD_SHA256 = {
    "a08738a5029bc2d905a6c17699de9107b968a758dda68482fbde7ac5be86ce73": "Kerosene-bundled ViceHook 0.27.0 (use ViceHook 0.33.0)",
    "f561f66920004256fe78048a17dbe2142da5b6f944128725ed6438f80802c873": "Kerosene-bundled xinput1_4.dll 0.27.0 loader",
    "6cffcf8abea2d0368ac7685e1e9bdf02a4f8d02bc33f623801f5898de70c9aa1": "Kerosene-bundled SDL3.dll (not used by Indica)",
    "62d7bfe75770fb7ccfe02e6d7c6bb1fbc362e6dbd46a39440292e51f64323685": "old ViceHook-loader 0.27.0 ViceHookKelvaroq.dll adapter",
    "0b8acbec820012b37aab08da52aa9999f60d6933c322abd535a03ac76fc13584": "Kerosene update.bat network updater script",
    "ad8b241a1b740dbd9c075e888fcec333d858407f7ae905c23fdce7ccad0534c6": "Kerosene update.sh network updater script",
    "06377905191550327cae1887bd08ef009bbaaae01da832f14e332502ebeec111": "Kerosene updater/install.bat installer script",
    "7c6b99f7d6ec5c419b637facd0df836d2a96f567389ab8fe84b9fc8ccae6edde": "Kerosene updater/install.sh installer script",
}
FORBIDDEN_LIVE_SUFFIXES = (".bat", ".cmd", ".ps1", ".sh", ".exe", ".py", ".js", ".vbs", ".lnk", ".msi")
FORBIDDEN_LIVE_FRAGMENTS = ("/updater/",)


class QolError(ValueError):
    """A pinned QoL payload or cache invariant failed; callers must fail closed."""


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: Path) -> str:
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def utc_now() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def default_cache_root(env=None) -> Path:
    env = os.environ if env is None else env
    configured = env.get("INDICA_QOL_CACHE")
    if configured:
        return Path(configured)
    candidates = [
        REPO_ROOT.parent / "payload-cache" / CACHE_DIRNAME,
        REPO_ROOT.parent.parent / "payload-cache" / CACHE_DIRNAME,
    ]
    for candidate in candidates:
        if candidate.is_dir():
            return candidate
    return candidates[0]


def safe_rel(path: str, *, require_prefix: bool = True) -> bool:
    if not isinstance(path, str) or not path or len(path) > 240:
        return False
    if "\\" in path or ":" in path or path.startswith("/") or "\x00" in path:
        return False
    parts = path.split("/")
    if any(part in ("", ".", "..") for part in parts):
        return False
    if any(part.lower().startswith((".indica-", ".coroq-")) for part in parts):
        return False
    if require_prefix and not path.startswith(("live/", "licenses/")):
        return False
    return True


def _as_int(value) -> bool:
    return isinstance(value, int) and not isinstance(value, bool) and value >= 0


def _is_sha256(value) -> bool:
    return isinstance(value, str) and re.fullmatch(r"[0-9a-f]{64}", value) is not None


def load_manifest(path: Path | None = None) -> dict:
    manifest_path = MANIFEST_PATH if path is None else Path(path)
    try:
        raw = manifest_path.read_bytes()
    except OSError as exc:
        raise QolError(f"cannot read QoL manifest {manifest_path}: {exc}") from exc
    try:
        manifest = json.loads(raw.decode("utf-8"))
    except Exception as exc:
        raise QolError(f"QoL manifest {manifest_path} is not valid UTF-8 JSON: {exc}") from exc
    validate_manifest(manifest)
    return manifest


def _reject_draft_wording(value, path: str = "") -> None:
    if isinstance(value, dict):
        for key, item in value.items():
            _reject_draft_wording(item, f"{path}/{key}")
    elif isinstance(value, list):
        for index, item in enumerate(value):
            _reject_draft_wording(item, f"{path}[{index}]")
    elif isinstance(value, str):
        lower = value.lower()
        for marker in PUBLIC_WORDING_MARKERS:
            if marker in lower:
                raise QolError(f"shipped QoL manifest contains draft wording at {path}: {marker!r}")


def validate_manifest(manifest: dict) -> None:
    if not isinstance(manifest, dict):
        raise QolError("QoL manifest must be a JSON object")
    _reject_draft_wording(manifest)
    if manifest.get("schema") != MANIFEST_SCHEMA or manifest.get("kind") != MANIFEST_KIND:
        raise QolError("QoL manifest has the wrong schema/kind")
    if manifest.get("product") != "indica":
        raise QolError("QoL manifest product must be indica")
    expected = {
        "tree_root": TREE_ROOT,
        "install_root": TREE_ROOT,
        "install_path": INSTALL_PATH,
        "live_root": LIVE_ROOT,
        "licenses_root": LICENSES_ROOT,
        "manifest_path": MANIFEST_INSTALL_PATH,
    }
    for key, value in expected.items():
        if manifest.get(key) != value:
            raise QolError(f"QoL manifest {key} must be {value!r}")
    seed = manifest.get("launcher_seed")
    if not isinstance(seed, dict) or seed.get("source") != SEED_SOURCE or seed.get("target") != SEED_TARGET:
        raise QolError("QoL manifest launcher_seed must target %LOCALAPPDATA%\\Indica\\qol\\live from {app}\\qol\\live")
    if seed.get("policy") != "seed_if_absent_never_overwrite_user_files":
        raise QolError("QoL manifest launcher_seed policy must be seed_if_absent_never_overwrite_user_files")
    defaults = manifest.get("defaults")
    if not isinstance(defaults, dict):
        raise QolError("QoL manifest defaults is missing")
    for key, value in (("fair_races", True), ("kerosene", True), ("spotify_radio", False), ("discord_presence", True)):
        if not isinstance(defaults.get(key), bool) or defaults.get(key) != value:
            raise QolError(f"QoL manifest default {key} must be {str(value).lower()}")

    sources = manifest.get("sources")
    if not isinstance(sources, list) or not sources:
        raise QolError("QoL manifest sources list is missing")
    source_ids = set()
    for source in sources:
        if not isinstance(source, dict) or not isinstance(source.get("id"), str):
            raise QolError("QoL manifest source entry is malformed")
        sid = source["id"]
        if sid in source_ids:
            raise QolError(f"duplicate QoL manifest source id: {sid}")
        source_ids.add(sid)
        filename = source.get("filename")
        if not isinstance(filename, str) or Path(filename).name != filename or not filename or "\\" in filename:
            raise QolError(f"QoL manifest source {sid} has an unsafe filename")
        if not _as_int(source.get("size")) or source["size"] <= 0:
            raise QolError(f"QoL manifest source {sid} size is missing")
        if not _is_sha256(source.get("sha256")):
            raise QolError(f"QoL manifest source {sid} sha256 is missing or malformed")
        if source.get("url") is not None and not isinstance(source.get("url"), str):
            raise QolError(f"QoL manifest source {sid} url is malformed")
    missing_sources = [sid for sid in CORE_SOURCE_IDS if sid not in source_ids]
    if missing_sources:
        raise QolError("QoL manifest is missing pinned source(s): " + ", ".join(missing_sources))

    seed_files = manifest.get("seed_files")
    if not isinstance(seed_files, list):
        raise QolError("QoL manifest seed_files list is missing")
    seen_seeds = {}
    for seed_file in seed_files:
        if not isinstance(seed_file, dict) or not safe_rel(seed_file.get("path", "")):
            raise QolError("QoL manifest seed_files entry is malformed")
        content = seed_file.get("content")
        if not isinstance(content, str) or not content:
            raise QolError(f"QoL manifest seed {seed_file.get('path')} has no content")
        if seed_file.get("policy") != "seed_if_absent":
            raise QolError(f"QoL manifest seed {seed_file['path']} policy must be seed_if_absent")
        path = seed_file["path"]
        if path in seen_seeds:
            raise QolError(f"duplicate QoL manifest seed path: {path}")
        seen_seeds[path] = sha256_bytes(content.encode("utf-8"))
    if tuple(sorted(seen_seeds)) != tuple(sorted(SEED_PATHS)):
        raise QolError("QoL manifest seeds must be exactly " + ", ".join(SEED_PATHS))

    files = manifest.get("files")
    if not isinstance(files, list) or not files:
        raise QolError("QoL manifest files list is missing")
    seen = set()
    total = 0
    hashes = {}
    for row in files:
        if not isinstance(row, dict):
            raise QolError("QoL manifest file entry is malformed")
        path = row.get("path")
        if not safe_rel(path):
            raise QolError(f"QoL manifest file has an unsafe path: {path!r}")
        key = path.lower()
        if key in seen:
            raise QolError(f"QoL manifest lists a path twice: {path}")
        seen.add(key)
        if not _as_int(row.get("size")) or not _is_sha256(row.get("sha256")):
            raise QolError(f"QoL manifest file {path} lacks size/sha256")
        total += row["size"]
        hashes[path] = row["sha256"]
        if row["sha256"] in KNOWN_BAD_SHA256:
            raise QolError(f"QoL manifest includes forbidden artifact {path}: {KNOWN_BAD_SHA256[row['sha256']]}")
        if path.startswith("live/"):
            if path.lower().endswith(FORBIDDEN_LIVE_SUFFIXES) or any(fragment in "/" + path + "/" for fragment in FORBIDDEN_LIVE_FRAGMENTS):
                raise QolError(f"QoL manifest includes forbidden live file: {path}")
            if path.lower().endswith((".dll", ".asi")) and path not in LIVE_BINARIES:
                raise QolError(f"QoL manifest includes an unexpected live binary: {path}")
    if manifest.get("file_count") != len(files):
        raise QolError("QoL manifest file_count does not match its files list")
    if manifest.get("total_bytes") != total:
        raise QolError("QoL manifest total_bytes does not match its files list")
    if sorted(row["path"] for row in files) != [row["path"] for row in files]:
        raise QolError("QoL manifest files must be sorted by path")
    for required in REQUIRED_LIVE + REQUIRED_LICENSES:
        if required not in hashes:
            raise QolError(f"QoL manifest is missing required file: {required}")
    for path, expected_hash in seen_seeds.items():
        if path not in hashes:
            raise QolError(f"QoL manifest seed is not listed in files: {path}")
        if hashes[path] != expected_hash:
            raise QolError(f"QoL manifest seed hash does not match files entry: {path}")

    for required in REQUIRED_THEME:
        if required not in hashes:
            raise QolError(f"QoL manifest is missing required Indica theme file: {required}")
    rows_by_path = {row["path"]: row for row in files}
    for path, (size, digest) in INDICA_THEME_PINS.items():
        row = rows_by_path.get(path)
        if row is None or row["size"] != size or row["sha256"] != digest:
            raise QolError(f"QoL manifest Indica theme pin mismatch: {path}")
    theme = manifest.get("indica_theme")
    if not isinstance(theme, dict):
        raise QolError("QoL manifest indica_theme metadata is missing")
    expected_theme = {
        "id": "indica-purple-haze",
        "name": "Indica Purple Haze",
        "author": "Indica contributors",
        "license": "GPL-3.0-or-later",
        "kerosene_theme_base": "Vice Violet",
        "kerosene_compatibility": "0.14.1-alpha",
        "selection": "manual: Kerosene menu > Settings > Appearance > Theme > Indica Purple Haze",
        "auto_selected": False,
        "overwrites_user_files": False,
        "seed_policy": "copy_if_absent",
        "files": list(REQUIRED_THEME),
    }
    for key, value in expected_theme.items():
        if theme.get(key) != value:
            raise QolError(f"QoL manifest indica_theme {key} must be {value!r}")
    notice = theme.get("notice")
    required_notice = (
        "Indica Purple Haze", "Kerosene", "ACDevkit", "MIT",
        "stock KEROSENE logo", "kerosene.gg", "version", "No affiliation", "endorsement",
    )
    if not isinstance(notice, str) or any(term not in notice for term in required_notice):
        raise QolError(
            "QoL manifest indica_theme notice must credit Indica Purple Haze and Kerosene "
            "(MIT, ACDevkit), retain the stock KEROSENE logo/site/version, and disclaim affiliation/endorsement"
        )

    excluded = manifest.get("excluded")
    if not isinstance(excluded, list) or not excluded:
        raise QolError("QoL manifest excluded list is missing")
    for row in excluded:
        if not isinstance(row, dict) or not isinstance(row.get("entry"), str) or not isinstance(row.get("reason"), str):
            raise QolError("QoL manifest excluded entry is malformed")
        if "sha256" in row and not _is_sha256(row["sha256"]):
            raise QolError("QoL manifest excluded entry has a malformed sha256")
    _validate_download_catalog(manifest)


def _validate_download_catalog(manifest: dict) -> None:
    if manifest.get("bundled_components") != list(BUNDLED_COMPONENTS):
        raise QolError("QoL manifest bundled_components must list only the five bundled QoL components")
    components = manifest.get("components")
    if not isinstance(components, list) or [c.get("id") for c in components if isinstance(c, dict)] != list(BUNDLED_COMPONENTS):
        raise QolError("QoL manifest components must be exactly the bundled QoL set")
    bundled_paths = [row["path"].lower() for row in manifest["files"]]
    bundled_hashes = {row["sha256"] for row in manifest["files"]}
    for path in bundled_paths:
        if any(word in path for word in ("motels", "homestead", "garagehomestead")) \
                or path.endswith(".hsp") or "christmas-1" in path:
            raise QolError(f"download-only/parked add-on leaked into bundled qol files: {path}")

    native_store = manifest.get("native_store")
    if not isinstance(native_store, dict) or native_store.get("path") != "%LOCALAPPDATA%\\Indica\\qol\\native" \
            or native_store.get("qol_relative") != "native" or native_store.get("shipped_in_release_tree") is not False \
            or native_store.get("bundled_live_path") != "qol/live":
        raise QolError("QoL manifest native_store must lock %LOCALAPPDATA%\\Indica\\qol\\native separately from qol/live")

    catalog = manifest.get("download_only")
    if not isinstance(catalog, dict) or not isinstance(catalog.get("policy"), str) or not catalog["policy"]:
        raise QolError("QoL manifest download_only catalog is missing")
    entries = catalog.get("entries")
    if not isinstance(entries, list) or [e.get("id") for e in entries if isinstance(e, dict)] != list(DOWNLOAD_ONLY_PINS):
        raise QolError("QoL manifest download_only entries must be exactly leonida_motels and homestead")
    for entry in entries:
        eid = entry["id"]
        pin = DOWNLOAD_ONLY_PINS[eid]
        for key in ("bundled", "installer_included", "cache_included", "default_enabled"):
            if entry.get(key) is not False:
                raise QolError(f"download-only entry {eid} must keep {key}=false")
        if entry.get("delivery") != "download_on_toggle":
            raise QolError(f"download-only entry {eid} must be download_on_toggle")
        if entry.get("name") != pin["name"] or entry.get("author") != pin["author"] or entry.get("version") != pin["version"]:
            raise QolError(f"download-only entry {eid} name/author/version do not match pins")
        official = entry.get("official")
        if not isinstance(official, dict):
            raise QolError(f"download-only entry {eid} has no official source")
        for key in ("releases_url", "asset_name", "asset_url", "asset_size", "asset_sha256"):
            if official.get(key) != pin[key]:
                raise QolError(f"download-only entry {eid} official {key} does not match pins")
        if not str(official.get("release_url", "")).startswith(pin["releases_url"] + "/tag/") or not str(official.get("project_url", "")).startswith("https://"):
            raise QolError(f"download-only entry {eid} official URLs are missing or malformed")
        download = entry.get("download")
        if not isinstance(download, dict):
            raise QolError(f"download-only entry {eid} has no download block")
        if download.get("expected_size") != pin["asset_size"] or download.get("expected_sha256") != pin["asset_sha256"]:
            raise QolError(f"download-only entry {eid} archive pin mismatch")
        runtime = download.get("runtime_files")
        if not isinstance(runtime, list) or not runtime or not isinstance(runtime[0], dict):
            raise QolError(f"download-only entry {eid} has no runtime file pin")
        if (runtime[0].get("path"), runtime[0].get("size"), runtime[0].get("sha256")) != (
            pin["runtime_path"], pin["runtime_size"], pin["runtime_sha256"]
        ):
            raise QolError(f"download-only entry {eid} runtime file pin mismatch")
        if eid == "homestead":
            folder = next((r for r in runtime if r.get("path") == "Homestead/"), None)
            if not isinstance(folder, dict) or folder.get("file_count") != 3429 or folder.get("total_bytes") != 55833948:
                raise QolError("download-only homestead folder pin mismatch (3429 files, 55833948 bytes)")
            for row in runtime:
                rel = str(row.get("path", "")).lower()
                if rel.endswith(".hsp") or "christmas-1" in rel:
                    raise QolError("download-only homestead optional Christmas-1.hsp pack must not be pinned")
        if eid == "leonida_motels":
            generated = download.get("generated_files")
            if not isinstance(generated, list) or not any("Motels.ini" in str(row.get("path", "")) for row in generated if isinstance(row, dict)):
                raise QolError("download-only leonida_motels must note Motels.ini beside the DLL")
        license_info = entry.get("license")
        if not isinstance(license_info, dict):
            raise QolError(f"download-only entry {eid} has no license/credit block")
        for key in ("name", "terms", "credit", "credit_url"):
            if not isinstance(license_info.get(key), str) or not license_info[key]:
                raise QolError(f"download-only entry {eid} license/credit {key} is missing")
        if eid == "homestead" and (
                license_info.get("license_in_archive") is not False
                or license_info.get("license_url") != "https://git.gtahub.st/seven/homestead/raw/tag/v0.4.1/LICENSE.md"
                or license_info.get("license_url_size") != 1925
                or license_info.get("license_url_sha256") != "ffeb610186ee016b9ba82b255e193d295c5584ee3433f9e00f562b22c3fc4fdd"):
            raise QolError("download-only homestead licence link/locator pin mismatch")
        if not isinstance(entry.get("ui"), dict) or not isinstance(entry.get("install"), dict):
            raise QolError(f"download-only entry {eid} must describe UI and install handling")
        install = entry["install"]
        if install.get("store_root") != "%LOCALAPPDATA%\\Indica\\qol\\native":
            raise QolError(f"download-only entry {eid} must target %LOCALAPPDATA%\\Indica\\qol\\native")
        expected_layout = ["Motels.dll", "Motels.ini"] if eid == "leonida_motels" else ["homestead.dll", "Homestead/"]
        layout = install.get("store_layout")
        if not isinstance(layout, list) or [row.get("path") for row in layout if isinstance(row, dict)] != expected_layout:
            raise QolError(f"download-only entry {eid} native store_layout must be {expected_layout}")
        native_load = str(install.get("native_load", ""))
        if "qol\\native" not in str(install.get("target_layout", "")) or "Indica-managed" not in native_load \
                or "Mods tab" not in native_load:
            raise QolError(f"download-only entry {eid} must record the native store layout and product-facing Indica-managed wording")
        if not isinstance(download.get("verification"), str) or not download["verification"]:
            raise QolError(f"download-only entry {eid} is missing product-facing verification text")
        for key in ("default", "size_label", "credit_link", "toggle_flow", "offline_or_error"):
            if not isinstance(entry["ui"].get(key), str) or not entry["ui"][key]:
                raise QolError(f"download-only entry {eid} UI handling is missing {key}")
        if pin["asset_sha256"] in bundled_hashes or pin["runtime_sha256"] in bundled_hashes:
            raise QolError(f"download-only entry {eid} artifact hash is also in bundled qol files")

    parked = manifest.get("parked_addons")
    if not isinstance(parked, list) or [e.get("id") for e in parked if isinstance(e, dict)] != list(PARKED_ADDON_IDS):
        raise QolError("QoL manifest parked_addons must be exactly garage_homestead_addon")
    for entry in parked:
        if entry.get("status") != "parked_not_offered":
            raise QolError("parked add-on must be parked_not_offered")
        for key in ("bundled", "catalog_approved", "download_offered", "installer_included", "cache_included"):
            if entry.get(key) is not False:
                raise QolError(f"parked add-on {entry.get('id')} must keep {key}=false")
        if entry["id"] in DOWNLOAD_ONLY_PINS:
            raise QolError("parked add-on must not appear in download_only catalog")


def _source_map(manifest: dict) -> dict[str, dict]:
    return {source["id"]: source for source in manifest["sources"]}


def _verify_vendor_checksum(raw: Path, manifest: dict) -> None:
    sources = _source_map(manifest)
    digest_by_name = {}

    def read_lines(source_id: str) -> list[str]:
        return (raw / sources[source_id]["filename"]).read_text(encoding="utf-8-sig", errors="replace").splitlines()

    def parse_line(line: str):
        words = line.strip().split(None, 1)
        if len(words) != 2:
            return None
        digest, name = words[0].lower(), words[1].strip().lstrip("*")
        return digest, name

    for line in read_lines("vicehook_sha256"):
        parsed = parse_line(line)
        if parsed:
            digest_by_name[parsed[1]] = parsed[0]
    for line in read_lines("vicehook_loader_sha256"):
        parsed = parse_line(line)
        if parsed:
            digest_by_name[parsed[1]] = parsed[0]
    for line in read_lines("kerosene_sha256sums"):
        parsed = parse_line(line)
        if parsed and parsed[1] == sources["kerosene_archive"]["filename"]:
            digest_by_name[parsed[1]] = parsed[0]
    for line in read_lines("spotify_sha256sums"):
        parsed = parse_line(line)
        if parsed:
            digest_by_name[parsed[1]] = parsed[0]

    for archive_id, checksum_id in (
        ("vicehook_archive", "vicehook_sha256"),
        ("vicehook_loader_archive", "vicehook_loader_sha256"),
        ("kerosene_archive", "kerosene_sha256sums"),
        ("spotify_archive", "spotify_sha256sums"),
    ):
        archive_source = sources[archive_id]
        expected = digest_by_name.get(archive_source["filename"])
        if expected != archive_source["sha256"]:
            raise QolError(f"vendor checksum list for {archive_id} does not match the pinned archive hash")
    spotify_asi = next((row["sha256"] for row in manifest["files"] if row["path"] == "live/vi_radio.asi"), None)
    if digest_by_name.get("vi_radio.asi") != spotify_asi:
        raise QolError("Spotify SHA256SUMS.txt does not match the pinned vi_radio.asi hash")


def verify_sources(cache: Path, manifest: dict) -> dict[str, Path]:
    raw = Path(cache) / "raw"
    if not raw.is_dir():
        raise QolError(f"QoL payload cache raw folder is missing: {raw}")
    paths = {}
    for source in manifest["sources"]:
        path = raw / source["filename"]
        if not path.is_file() or path.is_symlink():
            raise QolError(f"pinned QoL source is missing from cache: {path}")
        if path.stat().st_size != source["size"]:
            raise QolError(f"pinned QoL source size mismatch: {path} (expected {source['size']})")
        actual = sha256_file(path)
        if actual != source["sha256"]:
            raise QolError(f"pinned QoL source SHA-256 mismatch: {path}")
        paths[source["id"]] = path
    _verify_vendor_checksum(raw, manifest)
    return paths


def selected_files(cache: Path, manifest: dict) -> dict[str, bytes]:
    """Extract the pinned files from the cache raw archives and seeds."""
    paths = verify_sources(cache, manifest)
    files: dict[str, bytes] = {}

    def add(path: str, data: bytes) -> None:
        if not safe_rel(path):
            raise QolError(f"refusing unsafe qol path: {path!r}")
        key = path.lower()
        if any(existing.lower() == key for existing in files):
            raise QolError(f"duplicate qol output path: {path}")
        files[path] = data

    with zipfile.ZipFile(paths["vicehook_archive"]) as archive:
        add("licenses/ViceHook/LICENSE", archive.read("LICENSE"))
        add("licenses/ViceHook/NOTICE.md", archive.read("NOTICE.md"))
        add("live/ViceHook.dll", archive.read("bin/ViceHook.dll"))
    with zipfile.ZipFile(paths["vicehook_loader_archive"]) as archive:
        add("licenses/ViceHook/LOADER.md", archive.read("LOADER.md"))
        add("live/ViceHookKelvaroq.dll", archive.read("kelvaroq/ViceHookKelvaroq.dll"))
    with zipfile.ZipFile(paths["fairraces_archive"]) as archive:
        add("licenses/FairRaces/LICENSE", archive.read("LICENSE"))
        add("licenses/FairRaces/README.md", archive.read("README.md"))
        add("live/FairRaces.asi", archive.read("FairRaces.asi"))
        add("live/FairRaces.ini", archive.read("FairRaces.ini"))
    with zipfile.ZipFile(paths["kerosene_archive"]) as archive:
        add("live/Kerosene.asi", archive.read("mods/Kerosene.asi"))
        for name in sorted(archive.namelist()):
            if name.endswith("/"):
                continue
            if name in KEROSENE_EXCLUDED_ENTRIES:
                continue
            if name.startswith("mods/Kerosene/"):
                rel = name[len("mods/Kerosene/"):]
                add("live/Kerosene/" + rel, archive.read(name))
            elif name.startswith("licenses/"):
                rel = name[len("licenses/"):]
                if not rel or "/" in rel:
                    raise QolError(f"unexpected Kerosene license entry: {name}")
                add("licenses/Kerosene/" + rel, archive.read(name))
    with zipfile.ZipFile(paths["spotify_archive"]) as archive:
        add("live/vi_radio.asi", archive.read("vi_radio.asi"))
    add("licenses/Spotify/LICENSE", paths["spotify_license"].read_bytes())
    add("licenses/Spotify/README.md", paths["spotify_readme"].read_bytes())
    for qol_path, source_name in INDICA_THEME_FILES:
        source = INDICA_THEME_DIR / source_name
        if not source.is_file() or source.is_symlink():
            raise QolError(f"pinned Indica theme source is missing: {source_name}")
        data = source.read_bytes()
        if (len(data), sha256_bytes(data)) != INDICA_THEME_PINS[qol_path]:
            raise QolError(f"pinned Indica theme source does not match its pin: {source_name}")
        add(qol_path, data)
    for seed in manifest["seed_files"]:
        path = seed["path"]
        if any(existing.lower() == path.lower() for existing in files):
            raise QolError(f"seed path collides with a vendor file: {path}")
        add(path, seed["content"].encode("utf-8"))
    for forbidden in KEROSENE_EXCLUDED_LIVE_ENTRIES:
        if forbidden in files:
            raise QolError(f"excluded Kerosene script leaked into qol: {forbidden}")
    return files


def check_inventory(files: dict[str, bytes], manifest: dict) -> None:
    expected = {row["path"]: (row["size"], row["sha256"]) for row in manifest["files"]}
    actual = {path: (len(data), sha256_bytes(data)) for path, data in files.items()}
    missing = sorted(set(expected) - set(actual))
    extra = sorted(set(actual) - set(expected))
    if missing:
        raise QolError("QoL inventory is missing file(s): " + ", ".join(missing[:8]))
    if extra:
        raise QolError("QoL inventory has unexpected file(s): " + ", ".join(extra[:8]))
    mismatched = sorted(path for path in expected if expected[path] != actual[path])
    if mismatched:
        raise QolError("QoL file size/SHA-256 mismatch: " + ", ".join(mismatched[:8]))
    if len(files) != manifest["file_count"] or sum(len(data) for data in files.values()) != manifest["total_bytes"]:
        raise QolError("QoL inventory count/bytes do not match manifest")


def _load_json_bytes(data: bytes, label: str) -> dict:
    try:
        manifest = json.loads(data.decode("utf-8"))
    except Exception as exc:
        raise QolError(f"{label} is not valid UTF-8 JSON: {exc}") from exc
    validate_manifest(manifest)
    return manifest


def verify_qol_dir(qol_dir: Path, manifest: dict, manifest_bytes: bytes | None = None) -> None:
    qol_dir = Path(qol_dir)
    if not qol_dir.is_dir():
        raise QolError(f"QoL tree folder is missing: {qol_dir}")
    manifest_path = qol_dir / "manifest.json"
    if not manifest_path.is_file() or manifest_path.is_symlink():
        raise QolError(f"QoL manifest is missing: {manifest_path}")
    actual_manifest_bytes = manifest_path.read_bytes()
    if manifest_bytes is not None and actual_manifest_bytes != manifest_bytes:
        raise QolError("QoL manifest.json differs from the pinned tools/indica-qol/qol-manifest.json")
    if _load_json_bytes(actual_manifest_bytes, "qol/manifest.json") != manifest:
        raise QolError("QoL manifest.json content differs from the pinned manifest")
    files: dict[str, bytes] = {}
    for path in sorted(qol_dir.rglob("*")):
        if path.is_symlink():
            raise QolError(f"symlink refused in QoL tree: {path}")
        if not path.is_file():
            continue
        rel = path.relative_to(qol_dir).as_posix()
        if rel == "manifest.json":
            continue
        if not safe_rel(rel, require_prefix=False):
            raise QolError(f"unsafe path in QoL tree: {rel}")
        if not rel.startswith(("live/", "licenses/")):
            raise QolError(f"unexpected top-level QoL path: {rel}")
        files[rel] = path.read_bytes()
    check_inventory(files, manifest)


def verify_cache(cache: Path | None = None, manifest_path: Path | None = None) -> dict:
    cache = Path(cache) if cache is not None else default_cache_root()
    manifest_file = MANIFEST_PATH if manifest_path is None else Path(manifest_path)
    manifest_bytes = manifest_file.read_bytes()
    manifest = _load_json_bytes(manifest_bytes, manifest_file.name)
    verify_sources(cache, manifest)
    verify_qol_dir(cache / "qol", manifest, manifest_bytes)
    copied = cache / "manifest.json"
    if not copied.is_file() or copied.read_bytes() != manifest_bytes:
        raise QolError(f"QoL cache manifest copy is missing or differs from {manifest_file}: {copied}")
    return manifest


def build_cache(cache: Path | None = None, manifest_path: Path | None = None) -> dict:
    cache = Path(cache) if cache is not None else default_cache_root()
    manifest_file = MANIFEST_PATH if manifest_path is None else Path(manifest_path)
    manifest_bytes = manifest_file.read_bytes()
    manifest = _load_json_bytes(manifest_bytes, manifest_file.name)
    files = selected_files(cache, manifest)
    check_inventory(files, manifest)
    destination = cache / "qol"
    if destination.is_symlink():
        raise QolError(f"refusing symlink cache qol folder: {destination}")
    tmp = Path(tempfile.mkdtemp(prefix="qol-build-", dir=cache))
    try:
        for rel, data in sorted(files.items()):
            target = tmp / rel
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(data)
        (tmp / "manifest.json").write_bytes(manifest_bytes)
        verify_qol_dir(tmp, manifest, manifest_bytes)
        if destination.exists():
            shutil.rmtree(destination)
        os.replace(tmp, destination)
    except Exception:
        shutil.rmtree(tmp, ignore_errors=True)
        raise
    (cache / "manifest.json").write_bytes(manifest_bytes)
    verify_cache(cache, manifest_file)
    return manifest


def fetch_cache(cache: Path | None = None, fairraces_zip: Path | None = None, manifest_path: Path | None = None) -> dict:
    """Re-fetch pinned official sources into cache/raw and record retrieval metadata."""
    cache = Path(cache) if cache is not None else default_cache_root()
    manifest_file = MANIFEST_PATH if manifest_path is None else Path(manifest_path)
    manifest = _load_json_bytes(manifest_file.read_bytes(), manifest_file.name)
    raw = cache / "raw"
    raw.mkdir(parents=True, exist_ok=True)
    recorded = {}
    for source in manifest["sources"]:
        sid = source["id"]
        dest = raw / source["filename"]
        url = source.get("url")
        if url:
            request = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
            with urllib.request.urlopen(request, timeout=120) as response:
                data = response.read()
            if len(data) != source["size"] or sha256_bytes(data) != source["sha256"]:
                raise QolError(f"fetched source does not match pins: {sid} ({url})")
            dest.write_bytes(data)
            recorded[sid] = {
                "url": url,
                "filename": source["filename"],
                "size": len(data),
                "sha256": source["sha256"],
                "fetched_utc": utc_now(),
            }
        else:
            origin = fairraces_zip if sid == "fairraces_archive" else None
            if origin is None:
                if not dest.is_file():
                    raise QolError(f"source {sid} has no URL and no local archive was provided")
            else:
                origin = Path(origin)
                if not origin.is_file():
                    raise QolError(f"local source for {sid} not found: {origin}")
                data = origin.read_bytes()
                if len(data) != source["size"] or sha256_bytes(data) != source["sha256"]:
                    raise QolError(f"local source does not match pins: {sid} ({origin})")
                dest.write_bytes(data)
            recorded[sid] = {
                "url": None,
                "origin": str(origin) if origin is not None else "existing pinned cache/raw",
                "filename": source["filename"],
                "size": source["size"],
                "sha256": source["sha256"],
                "fetched_utc": utc_now(),
            }
    metadata = {"schema": 1, "cache": str(cache), "recorded_utc": utc_now(), "sources": recorded}
    (cache / "retrieval.json").write_text(json.dumps(metadata, indent=2) + "\n", encoding="utf-8")
    build_cache(cache, manifest_file)
    return metadata


def verify_tree(tree: Path, manifest_path: Path | None = None) -> dict:
    """Verify <release-tree>/qol against the pinned manifest (fail closed)."""
    tree = Path(tree)
    qol_dir = tree / "qol"
    manifest_file = MANIFEST_PATH if manifest_path is None else Path(manifest_path)
    manifest_bytes = manifest_file.read_bytes()
    manifest = _load_json_bytes(manifest_bytes, manifest_file.name)
    if tree.name == "qol" and (tree / "manifest.json").is_file():
        qol_dir = tree
    elif not qol_dir.is_dir():
        raise QolError(f"release tree has no qol/ folder: {tree}")
    verify_qol_dir(qol_dir, manifest, manifest_bytes)
    return manifest


def verify_archive(archive_path: Path, manifest_path: Path | None = None) -> int:
    """Verify all qol/ entries of a portable or update payload zip against the pins."""
    archive_path = Path(archive_path)
    manifest_file = MANIFEST_PATH if manifest_path is None else Path(manifest_path)
    manifest = _load_json_bytes(manifest_file.read_bytes(), manifest_file.name)
    expected = {"qol/" + row["path"]: (row["size"], row["sha256"]) for row in manifest["files"]}
    with zipfile.ZipFile(archive_path) as archive:
        names = archive.namelist()
        if len(set(names)) != len(names):
            raise QolError(f"archive has duplicate entries: {archive_path}")
        entries = {}
        for name in names:
            if name.startswith("qol/"):
                entries[name] = archive.read(name)
    if "qol/manifest.json" not in entries:
        raise QolError(f"archive has no qol/manifest.json: {archive_path}")
    if entries["qol/manifest.json"] != manifest_file.read_bytes():
        raise QolError(f"archive qol/manifest.json differs from pins: {archive_path}")
    del entries["qol/manifest.json"]
    if set(entries) != set(expected):
        missing = sorted(set(expected) - set(entries))
        extra = sorted(set(entries) - set(expected))
        raise QolError(f"archive QoL inventory mismatch: missing={missing[:5]} extra={extra[:5]}")
    for name, data in entries.items():
        size, digest = expected[name]
        if len(data) != size or sha256_bytes(data) != digest:
            raise QolError(f"archive QoL file hash/size mismatch: {name}")
    return len(expected) + 1


def portable_entries(cache: Path | None = None, manifest_path: Path | None = None) -> dict[str, bytes]:
    """Verified qol/ entries (release-tree paths) for the portable package."""
    cache = Path(cache) if cache is not None else default_cache_root()
    verify_cache(cache, manifest_path)
    qol_dir = cache / "qol"
    entries = {}
    for path in sorted(qol_dir.rglob("*")):
        if path.is_file():
            rel = path.relative_to(qol_dir).as_posix()
            entries["qol/" + rel] = path.read_bytes()
    return entries


def stage_tree(cache: Path | None, tree: Path, replace: bool = False, manifest_path: Path | None = None) -> int:
    cache = Path(cache) if cache is not None else default_cache_root()
    verify_cache(cache, manifest_path)
    tree = Path(tree)
    if not tree.is_dir():
        raise QolError(f"release tree folder does not exist: {tree}")
    target = tree / "qol"
    if target.exists():
        if not replace:
            raise QolError(f"release tree already has qol/: {tree} (pass --replace to rebuild it)")
        if target.is_symlink():
            raise QolError(f"refusing to replace symlinked qol folder: {target}")
        if target.is_dir():
            shutil.rmtree(target)
        else:
            target.unlink()
    shutil.copytree(cache / "qol", target)
    verify_tree(tree, manifest_path)
    return sum(1 for p in target.rglob("*") if p.is_file())


def summary(cache: Path | None = None) -> dict:
    cache = Path(cache) if cache is not None else default_cache_root()
    manifest = verify_cache(cache)
    return {
        "cache": str(cache),
        "manifest_sha256": sha256_file(MANIFEST_PATH),
        "file_count": manifest["file_count"],
        "total_bytes": manifest["total_bytes"],
        "live_files": sum(1 for row in manifest["files"] if row["path"].startswith("live/")),
        "license_files": sum(1 for row in manifest["files"] if row["path"].startswith("licenses/")),
        "release_tree_files_including_manifest": manifest["file_count"] + 1,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command", required=True)

    def add_cache_command(name: str, help_text: str):
        p = sub.add_parser(name, help=help_text)
        p.add_argument("--cache", type=Path, default=None, help="payload cache root (default: $INDICA_QOL_CACHE or sibling payload-cache/indica-0.3.1-qol)")
        return p

    sub.add_parser("default-cache", help="print the resolved default cache path")
    add_cache_command("verify-cache", "verify pinned raw archives and extracted cache/qol against qol-manifest.json")
    add_cache_command("build-cache", "extract and verify cache/qol from pinned raw archives")
    fetch = add_cache_command("fetch", "re-fetch pinned official sources into cache/raw, record retrieval.json and rebuild cache/qol")
    fetch.add_argument("--fairraces-zip", type=Path, default=None, help="local FairRaces-0-4-1.zip (no official URL)")
    stage = add_cache_command("stage-tree", "copy verified cache/qol into a release tree")
    stage.add_argument("--tree", type=Path, required=True)
    stage.add_argument("--replace", action="store_true")
    verify_t = sub.add_parser("verify-tree", help="verify <release-tree>/qol against qol-manifest.json")
    verify_t.add_argument("--tree", type=Path, required=True)
    verify_a = sub.add_parser("verify-archive", help="verify qol/ entries inside a portable/payload zip")
    verify_a.add_argument("--archive", type=Path, required=True)
    add_cache_command("summary", "print verified cache summary JSON")

    args = parser.parse_args(argv)
    try:
        if args.command == "default-cache":
            print(default_cache_root())
        elif args.command == "verify-cache":
            info = summary(args.cache)
            print(json.dumps(info, indent=2))
        elif args.command == "build-cache":
            manifest = build_cache(args.cache)
            print(f"built {Path(args.cache) if args.cache else default_cache_root()}: files={manifest['file_count']} bytes={manifest['total_bytes']}")
        elif args.command == "fetch":
            meta = fetch_cache(args.cache, args.fairraces_zip)
            manifest = load_manifest()
            print(f"fetched {len(meta['sources'])} sources into {meta['cache']}: files={manifest['file_count']} bytes={manifest['total_bytes']}")
        elif args.command == "stage-tree":
            count = stage_tree(args.cache, args.tree, args.replace)
            print(f"staged {args.tree / 'qol'}: {count} files")
        elif args.command == "verify-tree":
            manifest = verify_tree(args.tree)
            print(f"qol tree OK: {args.tree / 'qol'} ({manifest['file_count']} + manifest files, {manifest['total_bytes']} bytes)")
        elif args.command == "verify-archive":
            count = verify_archive(args.archive)
            print(f"archive qol OK: {args.archive} ({count} files)")
        elif args.command == "summary":
            print(json.dumps(summary(args.cache), indent=2))
        else:
            parser.error("unknown command")
    except (QolError, OSError, zipfile.BadZipFile) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
