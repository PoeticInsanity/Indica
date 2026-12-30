#!/usr/bin/env python3
# Copyright (C) 2026 the Coroq contributors and Indica contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Fail-closed offline distribution parity checker for Indica packages.

This does not trust the package's own `indica-files.json`: it verifies that
manifest for self-consistency, then independently compares the tree with the
verified shipped Indica 0.3.3 manifest (pinned SHA-256) and with an expected
build receipt (changed/added files and binary versions). It also verifies the
pinned QoL payload, `native/build.json` (including the upstream 1.6.1
`cache_digests` map), stock-binary traps, required roles, private-path exclusions
and PE version resources for the current Indica release (0.4.0-rc.1 /
0.4.0 RC.1 for launcher roles, with the frozen engine still carrying its internal
0.4.0-alpha.1 metadata, or the values pinned in the expected receipt).

Usage:
  python tools/indica-package-parity/verify_distribution.py \
      --package DIR --baseline STABLE_0.3.3/indica-files.json \
      --expected r3-expected.json --report report.json
"""
from __future__ import annotations

import argparse
import ctypes
import hashlib
import json
import pathlib
import re
import struct
import sys
import zipfile

HERE = pathlib.Path(__file__).resolve().parent
REPO = HERE.parents[1]
DEFAULT_QOL_TOOL = REPO / "tools" / "indica-qol" / "qol_payload.py"

# Verified stable Indica 0.3.3 shipped manifest (indica-files.json).
STABLE_MANIFEST_SHA256 = "f12ff09d772adfeddd017df7e506bc4f884af978807906a9ff9d0e67b2c473b3"

# Stock Coroq 1.5.1 / first-bad-preview traps.
STOCK_FORBIDDEN = {
    "coroq-cli.exe": ("6855a1fc947634ee59dc47df1e74f14fd42f55115aed2ad42b757cde1833b8f6", 4838912),
    "coroq_simd.dll": ("2264735711ffad8b5be15e82fbbad5e8c15403f4dbbfac2e6db0c6463ba7b43a", 140800),
    "Coroq.exe": ("700ccfab9850b2cc1b9f621f49d214522e265750b270026f4bd1eb213954990e", 2567680),
    "coroq-desktop.exe": ("9726a22bb3adda2ecbc71d45059b33d34ee6b5ab25bb242cd56859e67dd093aa", 11825664),
    "coroq-nvprofile.exe": ("0dab279ffdf6cec1a92f97fd9555b55b368c8e8fcce34506a59fa335e9a2617a", 85504),
    "native/coroq-engine.exe": ("6025ccb41db6952ca100e8db244a24049b81c0d8c4223fe6e9615a910f920388", 47889920),
}

REQUIRED_FILES = (
    "Indica.exe", "coroq-desktop.exe", "coroq-cli.exe", "coroq-nvprofile.exe", "coroq_simd.dll",
    "IndicaSetup.exe", "README.md", "changelog.json", "RELEASE_NOTES.md", "LICENSE.txt", "NOTICE", "THIRD_PARTY.md",
    "native/coroq-engine.exe", "native/coroq-watch.exe", "native/engine-switches.txt",
    "native/source.zip", "native/build.json",
    "native/manifest/pipelines-series-s.cqm", "native/manifest/pipelines-series-x.cqm",
    "native/streamline/nvngx_dlssnr.dll",
    "docs/overview.md", "docs/overview.fr.md", "docs/mods.md", "docs/mods.fr.md",
    "docs/script-hooks.md", "docs/script-hooks.fr.md", "docs/cli.md", "docs/cli.fr.md",
    "docs/mcp.md", "docs/mcp.fr.md", "docs/f10-controls.md", "docs/f10-controls.fr.md",
    "docs/f10-quick.md", "docs/f10-quick.fr.md", "docs/manual-migration.md",
    "docs/skills/coroq-mods/SKILL.md", "qol/manifest.json",
)
REQUIRED_PREFIXES = (
    "docs/", "licenses/", "runtime/", "qol/", "qol/live/", "qol/licenses/",
    "native/D3D12/", "native/shader-replace/", "native/fsr/", "native/xess/",
    "native/streamline/", "native/manifest/", "native/benchmark/", "native/mfg-unlocker/",
)
FORBIDDEN_NAMES = {"Coroq.exe", "CoroqSetup.exe", "coroq-files.json", ".indica-version", "unins000.exe", "unins000.dat"}
FORBIDDEN_PREFIXES = (".indica-previous", ".git/", "saves/", "cache/", "data/", "backups/", "logs/", "secrets/", "userdata/")
FORBIDDEN_SUFFIXES = (".key", ".pem", ".pfx", ".p12", ".tmp")
QOL_REQUIRED_COMPONENT_DEFAULTS = {
    "vicehook": True, "vicehook_loader": True, "fairraces": True, "kerosene": True, "spotify_radio": False,
}
QOL_REQUIRED_DOWNLOAD_DEFAULTS = {"leonida_motels": False, "homestead": False}

PE_FILES = {
    "Indica.exe": True, "coroq-desktop.exe": True, "coroq-nvprofile.exe": True,
    "IndicaSetup.exe": True, "native/coroq-engine.exe": True, "native/coroq-watch.exe": True,
}


def sha256_file(path: pathlib.Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as stream:
        for chunk in iter(lambda: stream.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def read_pe_version(path: pathlib.Path) -> dict:
    """Read VERSIONINFO strings without executing the binary (Windows only)."""
    if sys.platform != "win32":
        return {}
    try:
        version = ctypes.WinDLL("version", use_last_error=True)
        size = version.GetFileVersionInfoSizeW(str(path), None)
        if not size:
            return {}
        buf = ctypes.create_string_buffer(size)
        if not version.GetFileVersionInfoW(str(path), 0, size, buf):
            return {}
        out = {}
        ptr = ctypes.c_void_p()
        length = ctypes.c_uint()
        # Read translations to find the language/codepage table.
        translations = []
        if version.VerQueryValueW(buf, "\\VarFileInfo\\Translation", ctypes.byref(ptr), ctypes.byref(length)) and ptr.value:
            raw = ctypes.string_at(ptr.value, length.value)
            translations = [struct.unpack_from("<HH", raw, i) for i in range(0, len(raw) - 3, 4)]
        if not translations:
            translations = [(0x0409, 0x04B0)]
        for lang, codepage in translations[:4]:
            for key in ("ProductName", "ProductVersion", "FileVersion", "FileDescription", "CompanyName", "OriginalFilename"):
                sub = f"\\StringFileInfo\\{lang:04x}{codepage:04x}\\{key}"
                ptr = ctypes.c_void_p()
                length = ctypes.c_uint()
                if version.VerQueryValueW(buf, sub, ctypes.byref(ptr), ctypes.byref(length)) and ptr.value:
                    out[key] = ctypes.wstring_at(ptr.value, length.value).rstrip("\x00")
        # Fixed file version gives a stable fallback if StringFileInfo is missing.
        ptr = ctypes.c_void_p()
        length = ctypes.c_uint()
        if version.VerQueryValueW(buf, "\\", ctypes.byref(ptr), ctypes.byref(length)) and ptr.value and length.value >= 16:
            sig, struc, ms, ls = struct.unpack_from("<IIII", ctypes.string_at(ptr.value, 16), 0)
            if sig == 0xFEEF04BD:
                out.setdefault("FixedFileVersion", f"{ms >> 16}.{ms & 0xffff}.{ls >> 16}.{ls & 0xffff}")
        return out
    except Exception:
        return {}


def load_qol_module(path: pathlib.Path):
    import importlib.util

    spec = importlib.util.spec_from_file_location("indica_qol_payload_verify", path)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"cannot load QoL helper {path}")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class Result:
    def __init__(self):
        self.errors = []
        self.checks = []

    def fail(self, code: str, detail: str):
        self.errors.append({"code": code, "detail": detail})

    def ok(self, code: str, detail: str = ""):
        self.checks.append({"code": code, "detail": detail})

    def require(self, condition: bool, code: str, detail: str = ""):
        if condition:
            self.ok(code, detail)
        else:
            self.fail(code, detail)
        return condition


def check_package(package: pathlib.Path, baseline: pathlib.Path, expected_path: pathlib.Path | None,
                  qol_tool: pathlib.Path = DEFAULT_QOL_TOOL, source_repo: pathlib.Path | None = None) -> dict:
    result = Result()
    package = pathlib.Path(package)
    baseline = pathlib.Path(baseline)
    qol_tool = pathlib.Path(qol_tool)
    if not package.is_dir():
        result.fail("package_missing", f"package folder not found: {package}")
        return report(result, package, baseline, expected_path)

    # ---------------------------------------------------------------- manifest
    manifest_path = package / "indica-files.json"
    if not manifest_path.is_file():
        result.fail("manifest_missing", "indica-files.json is missing")
        return report(result, package, baseline, expected_path)
    manifest_sha = sha256_file(manifest_path)
    try:
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    except Exception as exc:
        result.fail("manifest_invalid_json", str(exc))
        return report(result, package, baseline, expected_path)
    result.require(manifest.get("format") == 1, "manifest_format", "format must be 1")
    files = manifest.get("files")
    hashes = manifest.get("sha256")
    result.require(isinstance(files, list) and isinstance(hashes, dict), "manifest_shape", "files list and sha256 map required")
    if not isinstance(files, list) or not isinstance(hashes, dict):
        return report(result, package, baseline, expected_path)

    # Enumerate tree without following reparse points/symlinks.
    actual = {}
    symlinks = []
    for path in sorted(package.rglob("*"), key=lambda p: str(p).lower()):
        if path.is_symlink():
            symlinks.append(path.relative_to(package).as_posix())
            continue
        if path.is_file():
            rel = path.relative_to(package).as_posix()
            actual[rel] = path
    result.require(not symlinks, "no_symlinks", f"symlinks/reparse points refused: {symlinks[:5]}")
    lower = {}
    dupes = []
    for rel in actual:
        k = rel.lower()
        if k in lower:
            dupes.append((lower[k], rel))
        lower[k] = rel
    result.require(not dupes, "case_duplicates", f"paths differ only by case: {dupes[:5]}")

    # Manifest must list exactly the tree, including itself, and every hash must match.
    result.require(len(files) == len(set(files)), "manifest_unique_files", "duplicate entries in manifest files")
    listed = set(files)
    actual_set = set(actual)
    result.require(listed == actual_set, "manifest_file_inventory",
                   f"missing_from_manifest={sorted(actual_set-listed)[:8]} extra_in_manifest={sorted(listed-actual_set)[:8]}")
    result.require("indica-files.json" in listed, "manifest_self_entry", "manifest must list itself")
    expected_hashes = actual_set - {"indica-files.json"}
    result.require(set(hashes) == expected_hashes, "manifest_hash_inventory",
                   f"hash map mismatch: extra={sorted(set(hashes)-expected_hashes)[:5]} missing={sorted(expected_hashes-set(hashes))[:5]}")
    actual_hashes = {}
    # Hash every packaged file once; serves manifest, baseline and expected checks.
    for rel, path in actual.items():
        if rel == "indica-files.json":
            continue
        actual_hashes[rel] = sha256_file(path)
    bad_hash = [rel for rel in sorted(expected_hashes & set(hashes)) if actual_hashes[rel] != str(hashes[rel]).lower()]
    result.require(not bad_hash, "manifest_hashes", f"hash mismatches: {bad_hash[:8]}")
    if result.errors:
        return report(result, package, baseline, expected_path)  # fail closed early; parity meaningless

    # ------------------------------------------------------------- forbidden
    forbidden_hits = []
    for rel in actual:
        parts = rel.split("/")
        if rel in FORBIDDEN_NAMES or rel.lower() in {n.lower() for n in FORBIDDEN_NAMES}:
            forbidden_hits.append(rel)
        elif any(rel.lower().startswith(p.lower()) for p in FORBIDDEN_PREFIXES):
            forbidden_hits.append(rel)
        elif rel.lower().endswith(FORBIDDEN_SUFFIXES):
            forbidden_hits.append(rel)
    result.require(not forbidden_hits, "no_forbidden_paths", f"forbidden/private/installer-state paths: {forbidden_hits[:10]}")
    stock_hits = []
    for rel, (bad_sha, bad_size) in STOCK_FORBIDDEN.items():
        if rel in actual and (actual_hashes[rel] == bad_sha or actual[rel].stat().st_size == bad_size):
            stock_hits.append(rel)
    result.require(not stock_hits, "no_stock_binaries", f"stock Coroq/first-bad-preview binaries present: {stock_hits}")

    # ------------------------------------------------------------- required
    missing_required = [r for r in REQUIRED_FILES if r not in actual]
    result.require(not missing_required, "required_files", f"missing roles: {missing_required[:12]}")
    missing_prefix = [p for p in REQUIRED_PREFIXES if not any(rel.startswith(p) for rel in actual)]
    result.require(not missing_prefix, "required_groups", f"missing role groups: {missing_prefix}")
    for doc in ("docs/f10-controls.md", "docs/f10-controls.fr.md"):
        if doc in actual and b"TrueKeys" not in actual[doc].read_bytes():
            result.fail("truekeys_docs", f"{doc} does not document TrueKeys")

    # --------------------------------------------------------------- baseline
    baseline_sha = sha256_file(baseline)
    result.require(baseline_sha == STABLE_MANIFEST_SHA256, "baseline_pin",
                   f"baseline manifest SHA-256 {baseline_sha} != pinned stable 0.3.3 {STABLE_MANIFEST_SHA256}")
    base = json.loads(baseline.read_text(encoding="utf-8"))
    base_files = set(base.get("files", [])) - {"indica-files.json"}
    base_hashes = base.get("sha256", {})
    missing_base = sorted(base_files - actual_set)
    result.require(not missing_base, "baseline_no_missing_paths",
                   f"stable 0.3.3 roles missing/removed ({len(missing_base)}): {missing_base[:15]}")
    changed_vs_base = sorted(rel for rel in base_files & actual_set if actual_hashes[rel] != base_hashes.get(rel))
    added_vs_base = sorted(actual_set - set(base.get("files", [])))
    result.ok("baseline_compare",
              f"baseline={len(base_files)} present={len(base_files)-len(missing_base)} changed={len(changed_vs_base)} added={len(added_vs_base)}")

    # ---------------------------------------------------------------- expected
    expected = None
    if expected_path is not None:
        try:
            expected = json.loads(pathlib.Path(expected_path).read_text(encoding="utf-8"))
        except Exception as exc:
            result.fail("expected_invalid", str(exc))
            expected = None
    if expected is not None:
        result.require(expected.get("schema") == 1 and expected.get("product") == "indica", "expected_header",
                       "expected receipt schema/product")
        exp_changed = expected.get("changed", {})
        exp_added = expected.get("added", {})
        result.require(isinstance(exp_changed, dict) and isinstance(exp_added, dict), "expected_delta_shape",
                       "expected changed/added maps required")
        if isinstance(exp_changed, dict) and isinstance(exp_added, dict):
            unexpected_changed = [r for r in changed_vs_base if r not in exp_changed]
            wrong_changed_hash = [r for r in changed_vs_base if r in exp_changed and actual_hashes[r] != exp_changed[r]]
            expected_but_unchanged = [r for r in exp_changed if r in base_files and r in actual_set and actual_hashes[r] == base_hashes.get(r)]
            unexpected_added = [r for r in added_vs_base if r not in exp_added]
            wrong_added_hash = [r for r in added_vs_base if r in exp_added and actual_hashes[r] != exp_added[r]]
            expected_added_missing = [r for r in exp_added if r not in actual_set]
            result.require(not unexpected_changed, "expected_changed_allowlist",
                           f"changed vs stable but not declared (max 15): {unexpected_changed[:15]}")
            result.require(not wrong_changed_hash, "expected_changed_hashes",
                           f"declared changed files with unexpected hash: {wrong_changed_hash[:10]}")
            result.require(not expected_but_unchanged, "expected_changed_not_baseline",
                           f"declared changed but still equal to stable: {expected_but_unchanged[:10]}")
            result.require(not unexpected_added, "expected_added_allowlist",
                           f"extra files not declared: {unexpected_added[:15]}")
            result.require(not wrong_added_hash, "expected_added_hashes",
                           f"declared added files with unexpected hash: {wrong_added_hash[:10]}")
            result.require(not expected_added_missing, "expected_added_missing",
                           f"declared added files missing: {expected_added_missing[:10]}")
        pins = expected.get("pins", {})
        if isinstance(pins, dict):
            for rel, pin in pins.items():
                if rel not in actual:
                    result.fail("pin_missing", f"pinned file missing: {rel}")
                    continue
                if isinstance(pin, str):
                    pin = {"sha256": pin}
                if "sha256" in pin and actual_hashes.get(rel) != str(pin["sha256"]).lower():
                    result.fail("pin_hash", f"{rel}: {actual_hashes.get(rel)} != expected {pin['sha256']}")
                if "bytes" in pin and actual[rel].stat().st_size != int(pin["bytes"]):
                    result.fail("pin_size", f"{rel}: {actual[rel].stat().st_size} != expected {pin['bytes']}")
                if any(k in pin for k in ("product_name", "product_version", "file_version")):
                    pv = read_pe_version(actual[rel])
                    for key, pekey in (("product_name", "ProductName"), ("product_version", "ProductVersion"), ("file_version", "FileVersion")):
                        if key in pin and pv.get(pekey) != pin[key]:
                            result.fail("pin_version", f"{rel}: {pekey}={pv.get(pekey)!r} != expected {pin[key]!r}")
            result.ok("pins_checked", f"{len(pins)} pinned entries")

    # ---------------------------------------------------------- version policy
    for rel in PE_FILES:
        if rel not in actual:
            continue
        pv = read_pe_version(actual[rel])
        if not pv:
            result.fail("pe_version_unreadable", f"{rel}: no Windows VERSIONINFO")
            continue
        product = (pv.get("ProductName") or "")
        result.require("Coroq" not in product and product.startswith("Indica"), "indica_product_name",
                       f"{rel}: ProductName={product!r}")
        ffixed = pv.get("FixedFileVersion") or pv.get("FileVersion") or ""
        if product.startswith("Coroq") or (pv.get("ProductVersion") or "").startswith(("1.5.1", "1.6.1")):
            result.fail("wrong_identity", f"{rel}: stock Coroq identity {pv}")
    # Cross-role version consistency for the current Indica release. An expected
    # receipt may pin exact ProductVersion/FileVersion overrides per role in
    # `pins` (preferred) or `versions`.
    def expected_version(rel, key, default):
        pins = expected.get("pins", {}) if isinstance(expected, dict) else {}
        pin = pins.get(rel) if isinstance(pins, dict) else None
        if isinstance(pin, dict):
            pin_key = {"product_version": "product_version", "file_version": "file_version"}.get(key)
            if pin_key and pin_key in pin:
                return str(pin[pin_key])
        versions = expected.get("versions", {}) if isinstance(expected, dict) else {}
        role = {"Indica.exe": "bootstrap", "coroq-desktop.exe": "launcher", "coroq-nvprofile.exe": "launcher",
                "IndicaSetup.exe": "launcher", "native/coroq-engine.exe": "engine", "native/coroq-watch.exe": "engine"}.get(rel)
        if isinstance(versions, dict) and role:
            names = {"product_version": role + "_product", "file_version": role + "_file"}
            if names[key] in versions:
                return str(versions[names[key]])
        return default
    if "Indica.exe" in actual:
        pv = read_pe_version(actual["Indica.exe"])
        want_product = expected_version("Indica.exe", "product_version", "0.4.0 RC.1")
        want_file = expected_version("Indica.exe", "file_version", "0.4.0 RC.1")
        result.require(pv.get("ProductVersion") == want_product and pv.get("FileVersion") == want_file, "bootstrap_version",
                       f"Indica.exe ProductVersion/FileVersion={pv.get('ProductVersion')}/{pv.get('FileVersion')} (expected {want_product}/{want_file})")
    for rel in ("coroq-desktop.exe", "coroq-nvprofile.exe", "IndicaSetup.exe"):
        if rel in actual:
            pv = read_pe_version(actual[rel])
            default_product = "0.4.0 RC.1" if rel == "IndicaSetup.exe" else "0.4.0-rc.1"
            want_product = expected_version(rel, "product_version", default_product)
            result.require(pv.get("ProductVersion") == want_product, "launcher_version",
                           f"{rel}: ProductVersion={pv.get('ProductVersion')!r} (expected {want_product})")
    for rel in ("native/coroq-engine.exe", "native/coroq-watch.exe"):
        if rel in actual:
            pv = read_pe_version(actual[rel])
            want_product = expected_version(rel, "product_version", "0.4.0-alpha.1")
            want_file = expected_version(rel, "file_version", "0.4.0.0")
            result.require(pv.get("ProductVersion") == want_product and pv.get("FileVersion") == want_file, "engine_version",
                           f"{rel}: ProductVersion/FileVersion={pv.get('ProductVersion')}/{pv.get('FileVersion')} (expected {want_product}/{want_file})")

    # ------------------------------------------------------------- build.json
    build_path = package / "native" / "build.json"
    if build_path.is_file():
        build_sha = sha256_file(build_path)
        try:
            receipt = json.loads(build_path.read_text(encoding="utf-8"))
        except Exception as exc:
            result.fail("build_json_invalid", str(exc))
            receipt = {}
        if receipt:
            result.require(set(receipt) in (
                               {"revision", "name", "patched_tree", "patches", "sha256", "cache_digest"},
                               {"revision", "name", "patched_tree", "patches", "sha256", "cache_digest", "cache_digests"}),
                           "build_json_shape", f"keys={sorted(receipt)}")
            result.require(bool(re.fullmatch(r"[0-9a-f]{40}", str(receipt.get("revision", "")))),
                           "build_json_revision", f"revision={receipt.get('revision')!r}")
            result.require(re.fullmatch(r"[0-9a-f]{64}", str(receipt.get("cache_digest", ""))) is not None,
                           "build_json_cache_digest", f"cache_digest={receipt.get('cache_digest')!r}")
            if "cache_digests" in receipt:
                digests = receipt.get("cache_digests")
                result.require(isinstance(digests, dict) and set(digests) == {"nvidia", "amd", "intel"}
                               and all(isinstance(v, str) and re.fullmatch(r"[0-9a-f]{64}", v) for v in digests.values()),
                               "build_json_cache_digests", f"cache_digests={digests!r}")
            if "native/coroq-engine.exe" in actual_hashes:
                result.require(receipt.get("patched_tree") == actual_hashes["native/coroq-engine.exe"],
                               "build_json_engine_hash", "patched_tree must equal native/coroq-engine.exe SHA-256")
            native_hashes = receipt.get("sha256", {})
            if isinstance(native_hashes, dict):
                bad_native = []
                for rel, digest in native_hashes.items():
                    pkg_rel = "native/" + rel
                    if pkg_rel not in actual_hashes or actual_hashes[pkg_rel] != str(digest).lower():
                        bad_native.append(rel)
                result.require(not bad_native, "build_json_native_hashes",
                               f"receipt entries mismatch/missing ({len(bad_native)}): {bad_native[:8]}")
                result.require("coroq-engine.exe" in native_hashes, "build_json_engine_entry",
                               "receipt must include coroq-engine.exe")
                result.require(not any(k.startswith("streamline/") or k == "source.zip" for k in native_hashes),
                               "build_json_excluded_roles", "receipt must not include streamline/ or source.zip (stable layout)")
                if expected and isinstance(expected.get("native_build"), dict):
                    nb = expected["native_build"]
                    if "sha256" in nb:
                        result.require(build_sha == nb["sha256"], "build_json_pin", f"{build_sha} != {nb['sha256']}")
                    for key in ("revision", "patched_tree", "cache_digest"):
                        if key in nb:
                            result.require(receipt.get(key) == nb[key], f"build_json_{key}",
                                           f"{receipt.get(key)} != expected {nb[key]}")
                    if "sha_keys" in nb:
                        result.require(len(native_hashes) == int(nb["sha_keys"]), "build_json_sha_count",
                                       f"{len(native_hashes)} != {nb['sha_keys']}")
            else:
                result.fail("build_json_hashes_shape", "sha256 map required")
            result.ok("build_json_checked", f"revision={receipt.get('revision')} keys={len(receipt.get('sha256', {}))}")

    # --------------------------------------------------------------------- QoL
    qol_manifest_path = package / "qol" / "manifest.json"
    if not qol_tool.is_file():
        result.fail("qol_tool_missing", f"QoL verifier missing: {qol_tool}")
    elif not qol_manifest_path.is_file():
        result.fail("qol_missing", "qol/manifest.json is missing: QoL layer would not load")
    else:
        try:
            module = load_qol_module(qol_tool)
            qm = module.verify_tree(package)
            result.ok("qol_verify_tree", f"files={qm.get('file_count')} bytes={qm.get('total_bytes')}")
            qm_bytes = qol_manifest_path.read_bytes()
            result.require(qm.get("product") == "indica" and qm.get("payload_set") == "indica-0.3.1-qol",
                           "qol_identity", f"payload_set={qm.get('payload_set')!r}")
            # Defaults (optional disabled behavior / custom overrides).
            comps = {c.get("id"): c.get("default_enabled") for c in qm.get("components", [])}
            for cid, want in QOL_REQUIRED_COMPONENT_DEFAULTS.items():
                result.require(comps.get(cid) is want, "qol_component_default",
                               f"{cid}: default_enabled={comps.get(cid)!r} expected {want!r}")
            dl = {e.get("id"): e.get("default_enabled") for e in qm.get("download_only", {}).get("entries", [])}
            for did, want in QOL_REQUIRED_DOWNLOAD_DEFAULTS.items():
                result.require(dl.get(did) is want, "qol_download_default",
                               f"{did}: default_enabled={dl.get(did)!r} expected {want!r}")
            # No personal state in the package.
            for forbidden_qol in ("qol/state.json", "qol/live/state.json"):
                result.require(forbidden_qol not in actual, "qol_no_user_state", f"personal state must not ship: {forbidden_qol}")
            if expected and isinstance(expected.get("qol"), dict):
                qexp = expected["qol"]
                if "manifest_sha256" in qexp:
                    result.require(hashlib.sha256(qm_bytes).hexdigest() == qexp["manifest_sha256"], "qol_manifest_sha",
                                   f"qol manifest SHA {hashlib.sha256(qm_bytes).hexdigest()} != {qexp['manifest_sha256']}")
                if "file_count" in qexp:
                    result.require(qm.get("file_count") == qexp["file_count"], "qol_file_count",
                                   f"{qm.get('file_count')} != {qexp['file_count']}")
                if "total_bytes" in qexp:
                    result.require(qm.get("total_bytes") == qexp["total_bytes"], "qol_total_bytes",
                                   f"{qm.get('total_bytes')} != {qexp['total_bytes']}")
                if "files_total" in qexp:
                    qfiles = [r for r in actual if r.startswith("qol/")]
                    result.require(len(qfiles) == qexp["files_total"], "qol_files_total",
                                   f"{len(qfiles)} != {qexp['files_total']}")
        except Exception as exc:
            result.fail("qol_verify_failed", str(exc))

    # -------------------------------------------------------------- source.zip
    source_zip = package / "native" / "source.zip"
    if not source_zip.is_file():
        result.fail("source_zip_missing", "native/source.zip (GPL source archive) is missing")
    else:
        try:
            with zipfile.ZipFile(source_zip) as archive:
                names = [i.filename for i in archive.infolist() if not i.is_dir()]
                bad_entry = [n for n in names if n.startswith("/") or "\\" in n or ".." in n.split("/")
                             or n.lower().startswith((".git/", "bin/"))
                             or any(p.lower() == ".git" for p in n.split("/"))
                             or n.lower().startswith(("data/", "cache/", "logs/", "backups/", "secrets/"))]
                result.require(not bad_entry, "source_zip_safe_entries", f"unsafe/private/source-bin entries: {bad_entry[:8]}")
                for need in ("LICENSE", "README.md", "launcher/NOTICE", "launcher/THIRD_PARTY.md",
                             "engine/NOTICE", "engine/THIRD_PARTY.md", "launcher/Cargo.toml",
                             "engine/Cargo.toml", "tools/indica-qol/qol_payload.py"):
                    result.require(need in names, "source_zip_required", f"source archive lacks {need}")
                if expected and isinstance(expected.get("source_zip"), dict):
                    sz = expected["source_zip"]
                    if "sha256" in sz:
                        result.require(sha256_file(source_zip) == sz["sha256"], "source_zip_sha",
                                       f"{sha256_file(source_zip)} != {sz['sha256']}")
                    if "bytes" in sz:
                        result.require(source_zip.stat().st_size == int(sz["bytes"]), "source_zip_bytes",
                                       f"{source_zip.stat().st_size} != {sz['bytes']}")
                    if "entries" in sz:
                        result.require(len(names) == int(sz["entries"]), "source_zip_entries",
                                       f"{len(names)} != {sz['entries']}")
                result.ok("source_zip_checked", f"entries={len(names)} bytes={source_zip.stat().st_size}")
        except Exception as exc:
            result.fail("source_zip_invalid", str(exc))

    # ---------------------------------------------------- README / role sanity
    if "README.md" in actual:
        text = actual["README.md"].read_text(encoding="utf-8", errors="replace")
        result.require("Indica" in text and "0.4.0" in text and "RC.1" in text, "readme_content",
                       "README.md missing Indica 0.4.0 RC.1 version context")
    # QoL seed defaults are defaults, not user overrides.
    for seed in ("qol/live/ViceHook.ini", "qol/live/Kerosene/settings.ini", "qol/live/vi_radio.toml"):
        if seed in actual:
            result.require(actual[seed].stat().st_size < 200000, "qol_seed_small", f"{seed} unexpectedly large")

    # Optional independent source archive check against git tree.
    if source_repo is not None and expected and expected.get("source_commit") and source_zip.is_file():
        try:
            import subprocess
            repo = pathlib.Path(source_repo)
            commit = expected["source_commit"]
            tracked = subprocess.check_output(["git", "-C", str(repo), "ls-tree", "-r", "-z", "--name-only", commit],
                                              text=False).split(b"\x00")
            want = sorted(x.decode("utf-8") for x in tracked if x and not x.startswith(b"bin/"))
            with zipfile.ZipFile(source_zip) as archive:
                names = sorted(i.filename for i in archive.infolist() if not i.is_dir())
                result.require(names == want, "source_zip_git_inventory",
                               f"inventory differs from git {commit} (non-bin): missing={sorted(set(want)-set(names))[:5]} extra={sorted(set(names)-set(want))[:5]}")
                mism = []
                for name in want:
                    data = subprocess.check_output(["git", "-C", str(repo), "show", f"{commit}:{name}"])
                    if archive.read(name) != data:
                        mism.append(name)
                result.require(not mism, "source_zip_git_bytes", f"entries differ from git blobs: {mism[:5]}")
        except Exception as exc:
            result.fail("source_zip_git_check_failed", str(exc))

    return report(result, package, baseline, expected_path)


def report(result: Result, package, baseline, expected_path) -> dict:
    return {
        "schema": 1,
        "kind": "indica-distribution-parity-check",
        "verdict": "PASS" if not result.errors else "FAIL",
        "package": str(package),
        "baseline": str(baseline),
        "expected": str(expected_path) if expected_path is not None else None,
        "checks": result.checks,
        "errors": result.errors,
    }


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--package", required=True, type=pathlib.Path)
    parser.add_argument("--baseline", required=True, type=pathlib.Path, help="verified stable 0.3.3 indica-files.json")
    parser.add_argument("--expected", type=pathlib.Path, default=None, help="expected build receipt JSON")
    parser.add_argument("--qol-tool", type=pathlib.Path, default=DEFAULT_QOL_TOOL)
    parser.add_argument("--source-repo", type=pathlib.Path, default=None,
                        help="optional git repo to verify source.zip against expected.source_commit")
    parser.add_argument("--report", type=pathlib.Path, default=None)
    args = parser.parse_args(argv)
    out = check_package(args.package, args.baseline, args.expected, args.qol_tool, args.source_repo)
    text = json.dumps(out, indent=2, ensure_ascii=False) + "\n"
    if args.report:
        args.report.parent.mkdir(parents=True, exist_ok=True)
        args.report.write_text(text, encoding="utf-8", newline="\n")
    print(f"distribution parity: {out['verdict']} checks={len(out['checks'])} errors={len(out['errors'])}")
    for err in out["errors"][:40]:
        print(f"  ERROR {err['code']}: {err['detail']}")
    return 0 if out["verdict"] == "PASS" else 1


if __name__ == "__main__":
    sys.exit(main())
