#!/usr/bin/env python3
"""Targeted offline tests for tools/indica-preflight (synthetic temp data on D: only)."""
from __future__ import annotations

import hashlib
import importlib.util
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import unittest

HERE = pathlib.Path(__file__).resolve().parent
SCRIPT = HERE / "indica_preflight.py"


def _token(*codes):
    """Assemble synthetic path-token spellings at runtime so this test stays token-clean."""
    return "".join(chr(c) for c in codes)


_BS = chr(92)
_USER_TOKEN = _token(67, 58, 92, 85, 115, 101, 114, 115, 92, 82, 117, 100, 121)
_ROOT_TOKEN = _token(68, 58, 92, 86, 111, 100, 107, 97, 77, 111, 100)


spec = importlib.util.spec_from_file_location("indica_preflight", str(SCRIPT))
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


def write(p: pathlib.Path, data):
    p.parent.mkdir(parents=True, exist_ok=True)
    if isinstance(data, bytes):
        p.write_bytes(data)
    else:
        p.write_text(data, encoding="utf-8", newline="\n")
    return p


class PreflightTests(unittest.TestCase):
    def setUp(self):
        self.td = tempfile.TemporaryDirectory(prefix="indica-pf-")
        self.root = pathlib.Path(self.td.name)
        self.proj = self.root / "proj"
        self.proj.mkdir()

    def tearDown(self):
        self.td.cleanup()

    def git(self, *args):
        env = dict(os.environ, GIT_TERMINAL_PROMPT="0", GCM_INTERACTIVE="never")
        return subprocess.run(["git", "-C", str(self.repo), *args], check=True, capture_output=True, text=True, env=env).stdout.strip()

    def test_guarded_paths(self):
        allowed = self.root / "allowed"
        denied = self.root / "denied"
        allowed.mkdir(); denied.mkdir()
        target = allowed / "out" / "a.txt"
        rec = mod.check_guarded_path(target, [allowed])
        self.assertTrue(rec["ok"], rec)
        rec = mod.check_guarded_path(allowed / ".." / "escape.txt", [allowed])
        self.assertFalse(rec["ok"])
        rec = mod.check_guarded_path(denied / "x.txt", [allowed, denied], [denied])
        self.assertFalse(rec["ok"])
        rec = mod.check_guarded_path(allowed, [allowed])
        self.assertFalse(rec["ok"])
        rec = mod.check_guarded_path(r"\\server\share\x", [allowed])
        self.assertFalse(rec["ok"])
        rec = mod.check_guarded_path(r"\\?\X:\example\x", [allowed])
        self.assertFalse(rec["ok"])

    def test_guarded_paths_real_junction_refused(self):
        allowed = self.root / "allowed"; outside = self.root / "outside"
        allowed.mkdir(); outside.mkdir()
        write(outside / "evil.txt", "outside data\n")
        link = allowed / "junction"
        cp = subprocess.run(["cmd", "/c", "mklink", "/J", str(link), str(outside)], capture_output=True, text=True)
        if cp.returncode != 0:
            try:
                os.symlink(str(outside), str(link), target_is_directory=True)
            except Exception:
                self.skipTest("cannot create junction/symlink fixture: " + (cp.stderr or cp.stdout))
        try:
            rec = mod.check_guarded_path(link / "evil.txt", [allowed])
            self.assertFalse(rec["ok"], rec)
            self.assertIn("reparse", rec["error"].lower())
            rec2 = mod.check_guarded_path(allowed / "safe.txt", [link])
            self.assertFalse(rec2["ok"], rec2)
        finally:
            if os.path.lexists(link):
                os.rmdir(link)

    def test_offline_deps(self):
        vendor = self.root / "vendor"
        crate = vendor / "crate_a"
        write(crate / ".cargo-checksum.json", json.dumps({"files": {"src/lib.rs": "00"}, "package": "00"}))
        write(crate / "src/lib.rs", "pub fn a() {}\n")
        cfg = write(self.root / "cargo-home/config.toml",
                    '[source.crates-io]\nreplace-with = "vendored-sources"\n[source.vendored-sources]\ndirectory = "' + vendor.as_posix() + '"\n')
        rec = mod.check_offline_deps(cfg, vendor, True, {"CARGO_NET_OFFLINE": "true"})
        self.assertTrue(rec["ok"], rec)
        rec = mod.check_offline_deps(cfg, vendor, True, {})
        self.assertFalse(rec["ok"])
        (crate / ".cargo-checksum.json").unlink()
        rec = mod.check_offline_deps(cfg, vendor, True, {"CARGO_NET_OFFLINE": "true"})
        self.assertFalse(rec["ok"])

    def test_remaps_cover_engine_and_vendor(self):
        engine = self.root / "remap" / "src" / "engine"
        vendor = self.root / "remap" / "v"
        engine.mkdir(parents=True); vendor.mkdir()
        all_root = self.root / "remap"
        rec = mod.check_remaps([engine, vendor], [str(all_root) + "=/build"])
        self.assertTrue(rec["ok"], rec)
        self.assertTrue(all(c["covered"] for c in rec["coverage"]))
        # Option A bug: remap only the engine home, vendor left uncovered -> fail
        rec = mod.check_remaps([engine, vendor], [str(engine) + "=/build"])
        self.assertFalse(rec["ok"])
        self.assertFalse(rec["coverage"][1]["covered"])
        rec = mod.check_remaps([engine, vendor], [str(engine) + "=/build", str(vendor) + "=/vendor"])
        self.assertTrue(rec["ok"])
        rec = mod.check_remaps([engine], [str(engine) + "=relative"])
        self.assertFalse(rec["ok"])

    def test_leak_scan_utf8_utf16_allowlist(self):
        scan = self.root / "scan"
        write(scan / "clean.txt", "no paths here\n")
        write(scan / "sub" / "leak.txt", "root " + _ROOT_TOKEN + _BS + "secret\n")
        write(scan / "sub" / "leak16.bin", "x".encode("utf-8") + (_USER_TOKEN + _BS + "x").encode("utf-16-le"))
        write(scan / "docs" / "allowed.md", "example " + _ROOT_TOKEN + _BS + "example once\n")
        rec = mod.scan_leaks([scan])
        self.assertFalse(rec["ok"])
        rels = {h.get("relative") for h in rec["hits"]}
        self.assertIn("sub/leak.txt", rels)
        self.assertIn("sub/leak16.bin", rels)
        self.assertNotIn("clean.txt", rels)
        rec2 = mod.scan_leaks([scan], allow=[{"glob": "docs/allowed.md", "token": _ROOT_TOKEN, "max": 1}])
        self.assertIn("docs/allowed.md", {h.get("relative") for h in rec2.get("allowed_hits", [])})
        # allowed file alone passes
        only = self.root / "only"
        write(only / "docs" / "allowed.md", "example " + _ROOT_TOKEN + _BS + "example once\n")
        rec3 = mod.scan_leaks([only], allow=[{"glob": "docs/allowed.md", "token": _ROOT_TOKEN, "max": 1}])
        self.assertTrue(rec3["ok"], rec3)
        rec4 = mod.scan_leaks([only], allow=[{"glob": "docs/allowed.md", "token": _ROOT_TOKEN, "max": 0}])
        self.assertFalse(rec4["ok"])

    def test_build_reuse(self):
        src = self.root / "input"
        write(src / "a.txt", "alpha\n")
        write(src / "b.txt", "beta\n")
        art = write(self.root / "out" / "artifact.bin", b"artifact-v1")
        sig, _ = mod.collect_input_signature([src])
        manifest = write(self.root / "manifest.json", json.dumps({"components": {"comp": {"input_signature": sig, "artifacts": [{"name": "artifact.bin", "bytes": art.stat().st_size, "sha256": mod.sha256_file(art)}]}}}))
        rec = mod.check_build_reuse(manifest, "comp", [src], ["artifact.bin=" + str(art)])
        self.assertTrue(rec["ok"]); self.assertTrue(rec["reusable"]); self.assertEqual(rec["status"], "REUSE_OK")
        write(src / "b.txt", "sample\n")
        rec = mod.check_build_reuse(manifest, "comp", [src], ["artifact.bin=" + str(art)])
        self.assertFalse(rec["reusable"]); self.assertEqual(rec["status"], "REBUILD_REQUIRED")
        write(src / "b.txt", "beta\n")
        write(art, b"tampered")
        rec = mod.check_build_reuse(manifest, "comp", [src], ["artifact.bin=" + str(art)])
        self.assertFalse(rec["reusable"]); self.assertEqual(rec["status"], "REBUILD_REQUIRED")
        rec = mod.check_build_reuse(self.root / "missing.json", "comp", [src], ["artifact.bin=" + str(art)])
        self.assertFalse(rec["reusable"]); self.assertNotEqual(rec["status"], "FAIL")

    def test_upstream_offline_check_and_snapshot(self):
        self.repo = self.root / "upstream"
        self.repo.mkdir()
        self.git("init", "-b", "main")
        self.git("config", "user.name", "Test"); self.git("config", "user.email", "t@example.invalid")
        write(self.repo / "a.txt", "v1.5.1\n")
        self.git("add", "a.txt"); self.git("commit", "-m", "v1.5.1")
        self.git("tag", "-a", "v1.5.1", "-m", "v1.5.1")
        sha = self.git("rev-parse", "HEAD")
        rec = mod.check_upstream(self.repo, "1.5.1", sha)
        self.assertTrue(rec["ok"], rec); self.assertEqual(rec["highest_stable_tag"], "v1.5.1")
        rec = mod.check_upstream(self.repo, "1.5.1", "0" * 40)
        self.assertFalse(rec["ok"])
        self.git("tag", "-a", "v1.6.0", "-m", "v1.6.0")
        rec = mod.check_upstream(self.repo, "1.5.1", sha)
        self.assertTrue(rec["ok"]); self.assertTrue(rec["attention"]); self.assertEqual(rec["status"], "ATTENTION")
        snap = write(self.root / "refs.txt", "1" * 40 + "\trefs/pull/42/head\n")
        rec = mod.check_upstream(self.repo, "1.5.1", sha, str(snap))
        self.assertIn("refs/pull/42/head", rec["pull_refs"])
        self.assertTrue(rec["attention"], rec)
        self.assertEqual(rec["status"], "ATTENTION")

    def test_cli_run_combined(self):
        allowed = self.root / "okroot"; allowed.mkdir()
        write(allowed / "f.txt", "clean\n")
        cfg = {"guarded_paths": [{"name": "out", "target": str(allowed / "x.txt"), "allowed_roots": [str(allowed)]}],
               "leak_scan": {"roots": [str(allowed)]}}
        cfgp = write(self.root / "cfg.json", json.dumps(cfg))
        out = self.root / "report.json"
        env = dict(os.environ, PYTHONDONTWRITEBYTECODE="1")
        cp = subprocess.run([sys.executable, "-B", str(SCRIPT), "--json-out", str(out), "run", "--config", str(cfgp)], capture_output=True, text=True, env=env)
        self.assertEqual(cp.returncode, 0, cp.stdout + cp.stderr)
        rep = json.loads(out.read_text(encoding="utf-8"))
        self.assertTrue(rep["ok"]); self.assertIn("guarded:out", rep["sections"])

    def test_cli_json_out_guarded_root(self):
        allowed = self.root / "okroot"; allowed.mkdir()
        write(allowed / "f.txt", "clean\n")
        cfg = {"leak_scan": {"roots": [str(allowed)]}}
        cfgp = write(self.root / "cfg.json", json.dumps(cfg))
        env = dict(os.environ, PYTHONDONTWRITEBYTECODE="1")
        out = allowed / "nested" / "report.json"
        cp = subprocess.run([sys.executable, "-B", str(SCRIPT), "--json-out", str(out),
                             "--allowed-out-root", str(allowed), "run", "--config", str(cfgp)],
                            capture_output=True, text=True, env=env)
        self.assertEqual(cp.returncode, 0, cp.stdout + cp.stderr)
        self.assertTrue(out.is_file())
        bad = self.root / "outside.json"
        cp = subprocess.run([sys.executable, "-B", str(SCRIPT), "--json-out", str(bad),
                             "--allowed-out-root", str(allowed), "run", "--config", str(cfgp)],
                            capture_output=True, text=True, env=env)
        self.assertEqual(cp.returncode, 1, cp.stdout + cp.stderr)
        self.assertFalse(bad.exists())
        self.assertIn("unsafe --json-out path", cp.stdout)


if __name__ == "__main__":
    unittest.main(verbosity=2)
