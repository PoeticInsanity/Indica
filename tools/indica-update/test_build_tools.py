#!/usr/bin/env python3
"""Local tests for the Indica updater release tools (no signing key needed)."""
from __future__ import annotations

import hashlib
import importlib.util
import json
import shutil
import subprocess
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
PAYLOAD = HERE / "build-payload.py"
FEED = HERE / "build-feed.py"
QOL_PAYLOAD = HERE.parent / "indica-qol" / "qol_payload.py"
REQUIRED_FILES = [
    "Indica.exe", "coroq-desktop.exe", "coroq-cli.exe", "coroq-nvprofile.exe", "coroq_simd.dll", "IndicaSetup.exe",
    "native/coroq-engine.exe", "native/coroq-watch.exe", "native/engine-switches.txt",
    "native/manifest/pipelines-series-s.cqm", "native/manifest/pipelines-series-x.cqm",
    "native/streamline/nvngx_dlss.dll", "native/streamline/nvngx_dlss.license.txt",
    "native/streamline/nvngx_dlssd.dll", "native/streamline/nvngx_dlssnr.dll",
    "native/streamline/nvngx_dlssg.dll", "native/streamline/nvngx_latewarp.dll",
    "native/streamline/reflex.license.txt", "native/streamline/sl.common.dll",
    "native/streamline/sl.dlss_g.dll", "native/streamline/sl.interposer.dll",
    "native/streamline/sl.pcl.dll", "native/streamline/sl.reflex.dll",
    "native/streamline/streamline.license.txt",
    "changelog.json", "RELEASE_NOTES.md", "LICENSE.txt", "NOTICE", "THIRD_PARTY.md",
    "docs/overview.md", "docs/overview.fr.md", "docs/mods.md", "docs/mods.fr.md",
    "docs/script-hooks.md", "docs/script-hooks.fr.md", "docs/cli.md", "docs/cli.fr.md",
    "docs/mcp.md", "docs/mcp.fr.md", "docs/f10-controls.md", "docs/f10-controls.fr.md",
    "docs/f10-quick.md", "docs/f10-quick.fr.md", "docs/manual-migration.md",
]
REQUIRED_GROUPS = [
    "docs/", "licenses/", "runtime/", "native/D3D12/", "native/shader-replace/",
    "native/fsr/", "native/xess/", "native/streamline/", "native/manifest/",
    "native/benchmark/", "native/mfg-unlocker/",
]


def qol_tool():
    spec = importlib.util.spec_from_file_location("indica_qol_payload", QOL_PAYLOAD)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def derived_cache(root: Path) -> Path:
    """Build an isolated temporary cache from read-only pinned raw archives."""
    qol = qol_tool()
    raw_source = qol.default_cache_root() / "raw"
    if not raw_source.is_dir():
        raise unittest.SkipTest(f"pinned QoL raw cache not present: {raw_source}")
    cache = root / "cache"
    raw = cache / "raw"
    raw.mkdir(parents=True)
    copied = 0
    for source in sorted(raw_source.iterdir()):
        if source.is_file():
            shutil.copyfile(source, raw / source.name)
            copied += 1
    if not copied:
        raise unittest.SkipTest(f"pinned QoL raw cache is empty: {raw_source}")
    qol.build_cache(cache, qol.MANIFEST_PATH)
    return cache


def write_tree(root: Path, cache: Path) -> dict[str, bytes]:
    files: dict[str, bytes] = {}
    for i, name in enumerate(REQUIRED_FILES):
        if name in ("docs/f10-controls.md", "docs/f10-controls.fr.md"):
            files[name] = b"Coroq 1.5.1 TrueKeys documentation\n"
        else:
            files[name] = (f"component {i} {name}\n").encode()
    for i, prefix in enumerate(REQUIRED_GROUPS):
        name = prefix + f"sample-{i}.bin"
        if name not in files:
            files[name] = (f"group {i} {name}\n").encode()
    for name, data in files.items():
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    qol = qol_tool()
    qol.stage_tree(cache, root)
    for path in sorted(root.rglob("*")):
        if path.is_file():
            files[path.relative_to(root).as_posix()] = path.read_bytes()
    manifest_names = sorted(files) + ["indica-files.json"]
    manifest = {
        "format": 1,
        "sha256": {name: hashlib.sha256(data).hexdigest() for name, data in sorted(files.items())},
        "files": manifest_names,
    }
    (root / "indica-files.json").write_text(json.dumps(manifest, indent=1) + "\n", encoding="utf-8")
    files["indica-files.json"] = (root / "indica-files.json").read_bytes()
    return files


def run(cmd: list[str]) -> subprocess.CompletedProcess[str]:
    return subprocess.run(cmd, capture_output=True, text=True)


class BuildToolsTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls._cache_tmp = Path(tempfile.mkdtemp(prefix="indica-tools-cache-"))
        try:
            cls.cache = derived_cache(cls._cache_tmp)
        except Exception:
            shutil.rmtree(cls._cache_tmp, ignore_errors=True)
            raise

    @classmethod
    def tearDownClass(cls) -> None:
        shutil.rmtree(cls._cache_tmp, ignore_errors=True)

    def setUp(self) -> None:
        self.tmp = Path(tempfile.mkdtemp(prefix="indica-tools-test-"))
        self.tree = self.tmp / "tree"
        self.tree.mkdir()
        self.files = write_tree(self.tree, self.cache)

    def tearDown(self) -> None:
        shutil.rmtree(self.tmp, ignore_errors=True)

    def payload(self, version: str = "0.3.1", parity: bool = True) -> subprocess.CompletedProcess[str]:
        cmd = [sys.executable, str(PAYLOAD), "--tree", str(self.tree), "--version", version, "--out", str(self.tmp / "indica-payload.zip")]
        if parity:
            cmd += ["--parity-out", str(self.tmp / "parity.json")]
        return run(cmd)

    def test_complete_payload_and_parity_report(self) -> None:
        result = self.payload()
        self.assertEqual(result.returncode, 0, result.stderr)
        zip_path = self.tmp / "indica-payload.zip"
        with zipfile.ZipFile(zip_path) as zf:
            self.assertEqual(sorted(zf.namelist()), sorted(self.files))
            self.assertIn("docs/script-hooks.md", zf.namelist())
            self.assertIn("docs/mods.md", zf.namelist())
            self.assertIn("docs/f10-controls.md", zf.namelist())
            self.assertIn("docs/f10-controls.fr.md", zf.namelist())
            self.assertIn("docs/f10-quick.md", zf.namelist())
            self.assertIn("IndicaSetup.exe", zf.namelist())
            self.assertIn("native/engine-switches.txt", zf.namelist())
            self.assertIn("native/manifest/pipelines-series-s.cqm", zf.namelist())
            self.assertIn("licenses/sample-1.bin", zf.namelist())
            self.assertIn("runtime/sample-2.bin", zf.namelist())
            self.assertIn("native/shader-replace/sample-4.bin", zf.namelist())
            self.assertIn("qol/manifest.json", zf.namelist())
            self.assertIn("qol/live/ViceHook.dll", zf.namelist())
            self.assertIn("qol/live/ViceHookKelvaroq.dll", zf.namelist())
            self.assertIn("qol/live/Kerosene.asi", zf.namelist())
            self.assertIn("qol/live/FairRaces.asi", zf.namelist())
            self.assertIn("qol/live/vi_radio.asi", zf.namelist())
            self.assertIn("qol/licenses/Spotify/LICENSE", zf.namelist())
            self.assertIn("qol/live/Kerosene/themes/indica-purple-haze.ini", zf.namelist())
            self.assertIn("qol/live/Kerosene/themes/indica-logo.png", zf.namelist())
            self.assertIn("qol/live/Kerosene/themes/indica-purple-haze-credits.txt", zf.namelist())
            self.assertIn("qol/licenses/Indica-Purple-Haze/CREDITS.txt", zf.namelist())
            self.assertNotIn("qol/live/Kerosene/update.bat", zf.namelist())
        parity = json.loads((self.tmp / "parity.json").read_text(encoding="utf-8"))
        self.assertTrue(parity["complete_tree"])
        self.assertEqual(parity["version"], "0.3.1")
        self.assertEqual(parity["channel"], "stable")
        self.assertEqual(parity["coroq_base"], "1.5.1")
        self.assertEqual(parity["payload_sha256"], hashlib.sha256(zip_path.read_bytes()).hexdigest())
        self.assertEqual(parity["payload_size"], zip_path.stat().st_size)
        self.assertEqual(parity["file_count"], len(self.files))
        self.assertEqual(parity["groups"]["qol"], 263)
        self.assertEqual(parity["qol"]["file_count"], 263)
        self.assertEqual(parity["qol"]["total_bytes"], 27759037 + (self.tree / "qol" / "manifest.json").stat().st_size)
        self.assertEqual(parity["qol"]["manifest_sha256"], hashlib.sha256((self.tree / "qol" / "manifest.json").read_bytes()).hexdigest())
        self.assertEqual(sorted(row["path"] for row in parity["files"]), sorted(self.files))
        self.assertEqual(parity["file_list_sha256"], hashlib.sha256((self.tree / "indica-files.json").read_bytes()).hexdigest())
        first = parity["payload_sha256"]
        again = self.payload()
        self.assertEqual(again.returncode, 0, again.stderr)
        self.assertEqual(hashlib.sha256(zip_path.read_bytes()).hexdigest(), first, "payload must be deterministic")

    def test_rejects_subset_tree_and_bad_manifest_and_private_paths(self) -> None:
        missing = self.tree / "docs" / "script-hooks.md"
        saved = missing.read_bytes()
        missing.unlink()
        self.assertNotEqual(self.payload(parity=False).returncode, 0, "missing required doc must fail")
        missing.write_bytes(saved)
        group = self.tree / "native" / "D3D12" / "sample-3.bin"
        saved_group = group.read_bytes()
        group.unlink()
        self.assertNotEqual(self.payload(parity=False).returncode, 0, "missing required component group must fail")
        group.write_bytes(saved_group)
        dlssnr = self.tree / "native" / "streamline" / "nvngx_dlssnr.dll"
        saved_dlssnr = dlssnr.read_bytes()
        dlssnr.unlink()
        self.assertNotEqual(self.payload(parity=False).returncode, 0, "missing pinned NVIDIA DLSS 5 NR runtime must fail")
        dlssnr.write_bytes(saved_dlssnr)
        (self.tree / "cache").mkdir()
        (self.tree / "cache" / "user.dat").write_bytes(b"private")
        self.assertNotEqual(self.payload(parity=False).returncode, 0, "private user path must fail")
        shutil.rmtree(self.tree / "cache")
        manifest = json.loads((self.tree / "indica-files.json").read_text(encoding="utf-8"))
        manifest["files"] = [n for n in manifest["files"] if n != "docs/overview.md"]
        (self.tree / "indica-files.json").write_text(json.dumps(manifest), encoding="utf-8")
        self.assertNotEqual(self.payload(parity=False).returncode, 0, "manifest that omits a tree file must fail")

    def test_rejects_missing_coroq_151_components(self) -> None:
        for name, message in [
            ("native/engine-switches.txt", "missing engine switches must fail"),
            ("native/manifest/pipelines-series-s.cqm", "missing pipeline manifest must fail"),
            ("docs/f10-controls.fr.md", "missing 1.5.1 TrueKeys docs must fail"),
            ("IndicaSetup.exe", "missing setup front-end must fail"),
        ]:
            path = self.tree / name
            saved = path.read_bytes()
            path.unlink()
            self.assertNotEqual(self.payload(parity=False).returncode, 0, message)
            path.write_bytes(saved)
        controls = self.tree / "docs" / "f10-controls.md"
        saved = controls.read_bytes()
        controls.write_bytes(b"Coroq 1.5.0 controls\n")
        self.assertNotEqual(self.payload(parity=False).returncode, 0, "controls doc without TrueKeys must fail")
        controls.write_bytes(saved)

    def test_version_rules_for_tools(self) -> None:
        for version in ("0.3.0-beta.1", "0.3.0-test.1", "0.3.0-rc.0", "1.5.0", "1.5.1", "v0.3.0-rc.2"):
            self.assertNotEqual(self.payload(version, parity=False).returncode, 0, version)
            self.assertNotEqual(self.feed(version).returncode, 0, version)
        self.assertNotEqual(self.feed("0.3.0").returncode, 0, "stable version on rc feed must be refused")
        self.assertEqual(self.payload("0.3.1", parity=False).returncode, 0)
        self.assertEqual(self.payload("0.3.1-rc.1", parity=False).returncode, 0, "prerelease payloads remain supported")
        self.assertEqual(self.payload("0.3.0", parity=False).returncode, 0)
        self.assertEqual(self.payload("0.3.0-rc.2", parity=False).returncode, 0, "prerelease payloads remain supported")

    def feed(self, version: str) -> subprocess.CompletedProcess[str]:
        return run([sys.executable, str(FEED), "--channel", "rc", "--version", version, "--build-id", "x",
                    "--payload", str(self.tmp / "none.zip"), "--notes", "n", "--key", str(self.tmp / "none.key"),
                    "--signer", str(self.tmp / "none.exe"), "--out", str(self.tmp / "latest.json")])


if __name__ == "__main__":
    unittest.main(verbosity=2)
