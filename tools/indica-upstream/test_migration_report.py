#!/usr/bin/env python3
"""Offline, read-only tests for tools/indica-upstream/migration-report.py."""
from __future__ import annotations

import hashlib
import importlib.util
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
TOOL = HERE / "migration-report.py"

_spec = importlib.util.spec_from_file_location("indica_upstream_migration_report", TOOL)
report_mod = importlib.util.module_from_spec(_spec)
sys.modules[_spec.name] = report_mod
_spec.loader.exec_module(report_mod)

GIT_ENV = os.environ.copy()
GIT_ENV.update({
    "GIT_CONFIG_NOSYSTEM": "1",
    "GIT_CONFIG_GLOBAL": os.devnull,
    "GIT_AUTHOR_NAME": "Indica Test",
    "GIT_AUTHOR_EMAIL": "test@indica.local",
    "GIT_COMMITTER_NAME": "Indica Test",
    "GIT_COMMITTER_EMAIL": "test@indica.local",
    "GIT_AUTHOR_DATE": "2026-01-01T00:00:00Z",
    "GIT_COMMITTER_DATE": "2026-01-01T00:00:00Z",
    "GIT_TERMINAL_PROMPT": "0",
})


def git(repo: Path, *args: str) -> str:
    p = subprocess.run(
        ["git", "--no-optional-locks", "-C", str(repo), *args],
        capture_output=True, env=GIT_ENV, text=True, encoding="utf-8", errors="replace",
    )
    if p.returncode != 0:
        raise AssertionError(f"git {' '.join(args)} failed ({p.returncode}): {p.stderr}")
    return p.stdout.strip()


def write_files(repo: Path, files: dict[str, object]) -> None:
    for rel, content in files.items():
        path = repo / rel
        if content is None:
            if path.exists():
                path.unlink()
            continue
        path.parent.mkdir(parents=True, exist_ok=True)
        if isinstance(content, bytes):
            path.write_bytes(content)
        else:
            path.write_bytes(str(content).encode("utf-8"))


def commit(repo: Path, message: str, files: dict[str, object] | None = None) -> str:
    if files:
        write_files(repo, files)
    git(repo, "add", "-A")
    git(repo, "commit", "-q", "-m", message)
    return git(repo, "rev-parse", "HEAD")


def init_repo(path: Path) -> Path:
    path.mkdir(parents=True)
    git(path, "init", "-q")
    git(path, "config", "user.name", "Indica Test")
    git(path, "config", "user.email", "test@indica.local")
    git(path, "symbolic-ref", "HEAD", "refs/heads/main")
    return path


def snapshot_repo(path: Path) -> dict[str, object]:
    entries = {}
    for p in sorted(path.rglob("*")):
        rel = p.relative_to(path).as_posix()
        if p.is_dir():
            entries[rel] = "dir"
        else:
            entries[rel] = hashlib.sha256(p.read_bytes()).hexdigest()
    return {
        "files": entries,
        "status": git(path, "status", "--porcelain=v1"),
        "head": git(path, "rev-parse", "HEAD"),
        "refs": git(path, "for-each-ref", "--format=%(refname) %(objectname)"),
    }


class MigrationReportTests(unittest.TestCase):
    def setUp(self) -> None:
        tmp_root = Path(os.environ.get("INDICA_MIGRATION_TMP", tempfile.gettempdir()))
        tmp_root.mkdir(parents=True, exist_ok=True)
        self._tmp = tempfile.TemporaryDirectory(prefix="indica-upstream-test-", dir=str(tmp_root))
        self.tmp = Path(self._tmp.name)
        self.repo = init_repo(self.tmp / "repo")
        self.scratch = self.tmp / "merge-tmp"
        self.scratch.mkdir()

    def tearDown(self) -> None:
        self._tmp.cleanup()

    def run_cli(self, base: str, upstream: str, indica: str, *extra: str) -> subprocess.CompletedProcess:
        return subprocess.run(
            [sys.executable, str(TOOL), "--repo", str(self.repo), "--base", base,
             "--upstream", upstream, "--indica", indica, "--tmp-dir", str(self.scratch), *extra],
            capture_output=True, text=True, encoding="utf-8", env=GIT_ENV,
        )

    def test_identity_clean_carry_cli_determinism_and_read_only(self) -> None:
        base = commit(self.repo, "base", {
            "README.md": "base\n",
            "src/app.txt": "one\ntwo\n",
            "only-base.txt": "bye\n",
        })
        git(self.repo, "checkout", "-q", "-b", "indica", base)
        indica = commit(self.repo, "indica delta", {
            "README.md": "indica\n",
            "indica-only.txt": "new\n",
            "only-base.txt": None,
        })
        git(self.repo, "checkout", "-q", "-b", "upstream", base)
        upstream = git(self.repo, "commit", "--allow-empty", "-q", "-m", "upstream identity tree")
        upstream = git(self.repo, "rev-parse", "HEAD")
        before = snapshot_repo(self.repo)
        r1 = self.run_cli(base, upstream, indica, "--format", "json")
        r2 = self.run_cli(base, upstream, indica, "--format", "json")
        after = snapshot_repo(self.repo)
        self.assertEqual(r1.returncode, 0, r1.stderr)
        self.assertEqual(r1.stdout, r2.stdout)
        report = json.loads(r1.stdout)
        self.assertEqual(report["schema"], 1)
        self.assertTrue(report["identity"]["base_tree_equals_upstream_tree"])
        self.assertEqual(report["summary"]["indica_delta_files"], 3)
        self.assertEqual(report["summary"]["upstream_delta_files"], 0)
        self.assertEqual(report["summary"]["indica_vs_upstream_files"], 3)
        self.assertEqual(report["summary"]["overlap_files"], 0)
        self.assertEqual(report["summary"]["conflict_files"], 0)
        self.assertEqual(report["migration"]["result"], "clean")
        self.assertEqual(set(report["migration"]["carried_from_indica"]),
                         {"README.md", "indica-only.txt", "only-base.txt"})
        self.assertEqual(before, after)
        out_file = self.tmp / "report.json"
        r3 = self.run_cli(base, upstream, indica, "--format", "json", "--out", str(out_file))
        self.assertEqual(r3.returncode, 0)
        self.assertEqual(out_file.read_text(encoding="utf-8"), r1.stdout)
        text = self.run_cli(base, upstream, indica, "--format", "text")
        self.assertEqual(text.returncode, 0)
        self.assertIn("migration: clean", text.stdout)
        self.assertIn("indica_vs_base=3", text.stdout)

    def test_disjoint_overlap_merges_cleanly(self) -> None:
        lines = "".join(f"{i}\n" for i in range(1, 13))
        base = commit(self.repo, "base", {"shared.txt": lines, "stay.txt": "stay\n"})
        git(self.repo, "checkout", "-q", "-b", "indica", base)
        indica = commit(self.repo, "indica line 2", {
            "shared.txt": lines.replace("2\n", "2-indica\n"),
            "indica-new.txt": "indica\n",
        })
        git(self.repo, "checkout", "-q", "-b", "upstream", base)
        upstream = commit(self.repo, "upstream line 10", {
            "shared.txt": lines.replace("10\n", "10-upstream\n"),
            "upstream-new.txt": "upstream\n",
        })
        before = snapshot_repo(self.repo)
        report = report_mod.build_report(self.repo, base, upstream, indica, self.scratch)
        self.assertEqual(before, snapshot_repo(self.repo))
        self.assertEqual(report["migration"]["result"], "clean")
        self.assertEqual(report["summary"]["overlap_files"], 1)
        self.assertEqual(report["overlaps"][0]["path"], "shared.txt")
        self.assertFalse(report["overlaps"][0]["same_change"])
        self.assertEqual(report["migration"]["clean_overlaps"], ["shared.txt"])
        self.assertEqual(report["migration"]["preserved_from_upstream"], ["upstream-new.txt"])
        self.assertEqual(report["migration"]["carried_from_indica"], ["indica-new.txt"])
        self.assertEqual(report["summary"]["conflict_files"], 0)

    def test_conflict_hunks_reported_exactly(self) -> None:
        base = commit(self.repo, "base", {"shared.txt": "1\n2\n3\n4\n"})
        git(self.repo, "checkout", "-q", "-b", "indica", base)
        indica = commit(self.repo, "indica line 3", {"shared.txt": "1\n2\n3-indica\n4\n"})
        git(self.repo, "checkout", "-q", "-b", "upstream", base)
        upstream = commit(self.repo, "upstream line 3", {"shared.txt": "1\n2\n3-upstream\n4\n"})
        before = snapshot_repo(self.repo)
        res = self.run_cli(base, upstream, indica, "--format", "json")
        self.assertEqual(before, snapshot_repo(self.repo))
        self.assertEqual(res.returncode, 1, res.stderr)
        report = json.loads(res.stdout)
        self.assertEqual(report["migration"]["result"], "conflicts")
        self.assertEqual(report["summary"]["conflict_files"], 1)
        self.assertEqual(report["summary"]["conflict_hunks"], 1)
        conflict = report["migration"]["conflicts"][0]
        self.assertEqual(conflict["path"], "shared.txt")
        self.assertEqual(conflict["kind"], "content")
        self.assertEqual(len(conflict["hunks"]), 1)
        hunk = conflict["hunks"][0]
        self.assertIn("3-upstream\n", hunk["upstream"])
        self.assertIn("3\n", hunk["base"])
        self.assertIn("3-indica\n", hunk["indica"])
        self.assertTrue(hunk["markers"].startswith("<<<<<<< upstream\n"))
        text = self.run_cli(base, upstream, indica, "--format", "text")
        self.assertEqual(text.returncode, 1)
        self.assertIn("shared.txt: content (1 hunk(s))", text.stdout)

    def test_modify_delete_and_add_add_conflicts(self) -> None:
        base = commit(self.repo, "base", {"drop.txt": "base\n", "keep.txt": "keep\n"})
        git(self.repo, "checkout", "-q", "-b", "indica", base)
        indica = commit(self.repo, "indica changes", {
            "drop.txt": None,
            "new.txt": "indica\n",
        })
        git(self.repo, "checkout", "-q", "-b", "upstream", base)
        upstream = commit(self.repo, "upstream changes", {
            "drop.txt": "upstream edit\n",
            "new.txt": "upstream\n",
        })
        report = report_mod.build_report(self.repo, base, upstream, indica, self.scratch)
        self.assertEqual(report["migration"]["result"], "conflicts")
        conflicts = {c["path"]: c for c in report["migration"]["conflicts"]}
        self.assertEqual(set(conflicts), {"drop.txt", "new.txt"})
        self.assertEqual(conflicts["drop.txt"]["kind"], "modify/delete")
        self.assertEqual(conflicts["drop.txt"]["hunks"], [])
        self.assertEqual(conflicts["new.txt"]["kind"], "add/add")
        self.assertEqual(len(conflicts["new.txt"]["hunks"]), 1)
        hunk = conflicts["new.txt"]["hunks"][0]
        self.assertEqual(hunk["base"], "")
        self.assertIn("upstream", hunk["upstream"])
        self.assertIn("indica", hunk["indica"])
        self.assertEqual(report["summary"]["conflict_files"], 2)

    def test_binary_conflict_and_invalid_revision(self) -> None:
        base = commit(self.repo, "base binary", {"blob.bin": b"\x00\x01base"})
        git(self.repo, "checkout", "-q", "-b", "indica", base)
        indica = commit(self.repo, "indica binary", {"blob.bin": b"\x00\x02indica"})
        git(self.repo, "checkout", "-q", "-b", "upstream", base)
        upstream = commit(self.repo, "upstream binary", {"blob.bin": b"\x00\x03upstream"})
        before = snapshot_repo(self.repo)
        report = report_mod.build_report(self.repo, base, upstream, indica, self.scratch)
        self.assertEqual(before, snapshot_repo(self.repo))
        conflict = report["migration"]["conflicts"][0]
        self.assertEqual(conflict["path"], "blob.bin")
        self.assertEqual(conflict["kind"], "binary")
        self.assertEqual(conflict["hunks"], [])
        bad = self.run_cli("0" * 40, upstream, indica, "--format", "json")
        self.assertEqual(bad.returncode, 2)
        self.assertTrue(bad.stderr.startswith("error: "))


if __name__ == "__main__":
    unittest.main()
