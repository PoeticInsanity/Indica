#!/usr/bin/env python3
# Copyright (C) 2026 the Coroq contributors and Indica contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Negative-fixture tests for the offline distribution parity checker.

Runs against a real isolated package by mirroring it with hardlinks into a
temporary folder beside the package (same volume), then mutating only the
mirrored entries (unlink + rewrite) and rebuilding its own manifest where the
negative case must be caught by baseline/expected/role policy rather than a
trivial manifest hash mismatch. The source package is never modified.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import unittest

HERE = pathlib.Path(__file__).resolve().parent
VERIFY = HERE / "verify_distribution.py"
REPO = HERE.parents[1]
DEFAULT_QOL_TOOL = REPO / "tools" / "indica-qol" / "qol_payload.py"
DEFAULTS = {
    "package": pathlib.Path("fixtures/package"),
    "baseline": pathlib.Path("fixtures/baseline/indica-files.json"),
    "expected": pathlib.Path("fixtures/expected/parity-expected.json"),
    "stock_cli": pathlib.Path("fixtures/stock/coroq-cli.exe"),
    "stock_simd": pathlib.Path("fixtures/stock/coroq_simd.dll"),
    "stock_coroq": pathlib.Path("fixtures/stock/Coroq.exe"),
    "stable_desktop": pathlib.Path("fixtures/stable/coroq-desktop.exe"),
    "stable_setup": pathlib.Path("fixtures/stable/IndicaSetup.exe"),
    "stable_bootstrap": pathlib.Path("fixtures/stable/Indica.exe"),
    "stable_qol_manifest": pathlib.Path("fixtures/stable/qol/manifest.json"),
}


def sha(path: pathlib.Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def mirror(src: pathlib.Path, dst: pathlib.Path):
    dst.mkdir(parents=True, exist_ok=True)
    for root, dirs, files in os.walk(src):
        rel = pathlib.Path(root).relative_to(src)
        (dst / rel).mkdir(parents=True, exist_ok=True)
        for name in files:
            s = pathlib.Path(root) / name
            d = dst / rel / name
            try:
                os.link(s, d)
            except OSError:
                shutil.copyfile(s, d)


def unlink(path: pathlib.Path):
    try:
        path.unlink()
    except FileNotFoundError:
        pass


def write_new(path: pathlib.Path, data: bytes):
    unlink(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)


def copy_new(src: pathlib.Path, dst: pathlib.Path):
    unlink(dst)
    dst.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(src, dst)


CONTEXT = {}


def check(pkg: pathlib.Path):
    cmd = [sys.executable, str(VERIFY), "--package", str(pkg), "--baseline", str(CONTEXT["baseline"]),
           "--expected", str(CONTEXT["expected"]), "--qol-tool", str(DEFAULT_QOL_TOOL)]
    proc = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8", errors="replace")
    return proc.returncode, proc.stdout + proc.stderr


class ParityNegativeTests(unittest.TestCase):
    def setUp(self):
        self.tmp = pathlib.Path(tempfile.mkdtemp(prefix=".parity-neg-", dir=CONTEXT["package"].parent))
        self.pkg = self.tmp / "pkg"
        mirror(CONTEXT["package"], self.pkg)
        self.manifest_path = self.pkg / "indica-files.json"
        self.manifest = json.loads(self.manifest_path.read_text(encoding="utf-8"))

    def tearDown(self):
        shutil.rmtree(self.tmp, ignore_errors=True)

    def rebuild_manifest(self):
        files = sorted((p.relative_to(self.pkg).as_posix() for p in self.pkg.rglob("*")
                        if p.is_file() and p.relative_to(self.pkg).as_posix() != "indica-files.json"), key=str.lower)
        hashes = {rel: sha(self.pkg / rel) for rel in files}
        out = {"format": 1, "sha256": hashes, "files": files + ["indica-files.json"]}
        write_new(self.manifest_path, (json.dumps(out, indent=1, ensure_ascii=False) + "\n").encode("utf-8"))

    def assertFails(self, needle: str, rebuild_manifest=True):
        if rebuild_manifest:
            self.rebuild_manifest()
        rc, text = check(self.pkg)
        self.assertNotEqual(rc, 0, f"expected failure for {self._testMethodName}; output: {text[:600]}")
        self.assertIn(needle, text, f"{self._testMethodName}: expected {needle!r}; output: {text[:1000]}")

    def test_clean_package_passes(self):
        rc, text = check(self.pkg)
        self.assertEqual(rc, 0, text[:1200])
        self.assertIn("distribution parity: PASS", text)

    def test_missing_qol_manifest(self):
        unlink(self.pkg / "qol" / "manifest.json")
        self.assertFails("qol")

    def test_missing_qol_live_file(self):
        unlink(self.pkg / "qol" / "live" / "Kerosene.asi")
        self.assertFails("qol")

    def test_tampered_qol_seed(self):
        write_new(self.pkg / "qol" / "live" / "Kerosene" / "settings.ini", b"# custom override must not ship\nmenu_key=none\n")
        self.assertFails("qol")

    def test_wrong_qol_manifest(self):
        copy_new(CONTEXT["stable_qol_manifest"], self.pkg / "qol" / "manifest.json")
        self.assertFails("qol")

    def test_stock_cli(self):
        copy_new(CONTEXT["stock_cli"], self.pkg / "coroq-cli.exe")
        self.assertFails("stock")

    def test_stock_simd(self):
        copy_new(CONTEXT["stock_simd"], self.pkg / "coroq_simd.dll")
        self.assertFails("stock")

    def test_stock_coroq_bootstrap(self):
        unlink(self.pkg / "Indica.exe")
        copy_new(CONTEXT["stock_coroq"], self.pkg / "Coroq.exe")
        self.assertFails("forbidden")

    def test_wrong_desktop_version(self):
        copy_new(CONTEXT["stable_desktop"], self.pkg / "coroq-desktop.exe")
        self.assertFails("launcher_version")

    def test_wrong_setup_version(self):
        copy_new(CONTEXT["stable_setup"], self.pkg / "IndicaSetup.exe")
        self.assertFails("launcher_version")

    def test_wrong_bootstrap_build(self):
        copy_new(CONTEXT["stable_bootstrap"], self.pkg / "Indica.exe")
        self.assertFails("pin")

    def test_extra_coroq_exe(self):
        copy_new(CONTEXT["stock_coroq"], self.pkg / "Coroq.exe")
        self.assertFails("forbidden")

    def test_missing_readme(self):
        unlink(self.pkg / "README.md")
        self.assertFails("README.md")

    def test_missing_source_zip(self):
        unlink(self.pkg / "native" / "source.zip")
        self.assertFails("source.zip")

    def test_missing_setup(self):
        unlink(self.pkg / "IndicaSetup.exe")
        self.assertFails("IndicaSetup.exe")

    def test_corrupt_manifest_self_hash(self):
        write_new(self.pkg / "README.md", (self.pkg / "README.md").read_bytes() + b"\nextra\n")
        # Deliberately do not rebuild the manifest: the hash mismatch must fail.
        self.assertFails("manifest", rebuild_manifest=False)

    def test_build_json_tamper(self):
        b = json.loads((self.pkg / "native" / "build.json").read_text(encoding="utf-8"))
        b["revision"] = "0" * 40
        write_new(self.pkg / "native" / "build.json", (json.dumps(b, indent=2) + "\n").encode())
        self.assertFails("build_json")


def main():
    parser = argparse.ArgumentParser()
    for key, val in DEFAULTS.items():
        parser.add_argument("--" + key.replace("_", "-"), type=pathlib.Path, default=val)
    parser.add_argument("--only", default=None)
    args, rest = parser.parse_known_args()
    values = {k: getattr(args, k) for k in DEFAULTS}
    missing = [k for k, p in values.items() if not p.exists()]
    if missing:
        print("missing fixture inputs: " + ", ".join(f"{k}={values[k]}" for k in missing), file=sys.stderr)
        return 2
    CONTEXT.update(values)
    loader = unittest.TestLoader()
    suite = loader.loadTestsFromTestCase(ParityNegativeTests)
    if args.only:
        suite = unittest.TestSuite([t for t in suite if args.only in t.id()])
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    return 0 if result.wasSuccessful() else 1


if __name__ == "__main__":
    sys.exit(main())
