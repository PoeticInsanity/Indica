#!/usr/bin/env python3
"""Offline, read-only Indica-vs-upstream delta and migration conflict report.

Given a base tree (the upstream snapshot Indica forked from, real or synthetic),
an upstream tree and an Indica tree, this reports:
  * file changes between base -> Indica,
  * file changes between base -> upstream,
  * direct Indica-vs-upstream file changes,
  * files changed on both sides (overlaps), and
  * files/hunks that would conflict when carrying the Indica delta onto upstream.

The tool only reads Git objects and runs `git merge-file -p` on temporary copies in a
private temporary directory (or --tmp-dir). It never checks out files, updates refs,
writes Git objects, fetches, or contacts the network. Output is deterministic.

Exit codes:
  0  migration rehearsal report has no conflicts
  1  report has migration conflicts (files/hunks listed)
  2  invalid arguments, Git error or unexpected merge-file failure
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import subprocess
import sys
import tempfile
from dataclasses import dataclass
from pathlib import Path
from typing import Dict, Iterable, List, Optional, Sequence, Tuple

SCHEMA = 1
GIT_TIMEOUT = 120


class ReportError(Exception):
    """A user-facing error while reading repository data."""


@dataclass(frozen=True)
class Entry:
    mode: str
    kind: str
    oid: str

    def as_dict(self) -> Dict[str, str]:
        return {"mode": self.mode, "type": self.kind, "oid": self.oid}


def _git(repo: Path, *args: str, input_bytes: Optional[bytes] = None) -> subprocess.CompletedProcess:
    env = os.environ.copy()
    env["GIT_TERMINAL_PROMPT"] = "0"
    env["GIT_NO_LAZY_FETCH"] = "1"
    env["GIT_OPTIONAL_LOCKS"] = "0"
    cmd = ["git", "--no-optional-locks", "-C", str(repo), *args]
    try:
        p = subprocess.run(cmd, input=input_bytes, capture_output=True, timeout=GIT_TIMEOUT, env=env)
    except (OSError, subprocess.TimeoutExpired) as exc:
        raise ReportError(f"git {' '.join(args[:2])}: {exc}") from exc
    if p.returncode != 0:
        err = p.stderr.decode("utf-8", "replace").strip().splitlines()
        detail = err[0] if err else f"exit {p.returncode}"
        raise ReportError(f"git {' '.join(args[:2])}: {detail}")
    return p


def resolve_commit(repo: Path, revision: str, label: str) -> str:
    if not revision or revision.startswith("-") or any(c in revision for c in "\r\n\0"):
        raise ReportError(f"invalid {label} revision")
    p = _git(repo, "rev-parse", "--verify", revision + "^{commit}")
    oid = p.stdout.decode("utf-8", "replace").strip()
    if len(oid) != 40 or any(c not in "0123456789abcdef" for c in oid):
        raise ReportError(f"could not resolve {label} revision to a commit: {revision}")
    return oid


def commit_info(repo: Path, oid: str) -> Dict[str, object]:
    tree = _git(repo, "rev-parse", "--verify", oid + "^{tree}").stdout.decode().strip()
    parents = _git(repo, "show", "-s", "--format=%P", oid).stdout.decode().strip().split()
    subject = _git(repo, "show", "-s", "--format=%s", oid).stdout.decode("utf-8", "replace").strip()
    return {"commit": oid, "tree": tree, "parents": parents, "subject": subject}


def ls_tree(repo: Path, commit: str) -> Dict[str, Entry]:
    p = _git(repo, "ls-tree", "-r", "-z", "--full-tree", commit)
    entries: Dict[str, Entry] = {}
    for record in p.stdout.split(b"\0"):
        if not record:
            continue
        meta, sep, raw_path = record.partition(b"\t")
        if not sep:
            raise ReportError("unexpected ls-tree record")
        mode, kind, oid = meta.decode("ascii").split(" ")
        try:
            path = raw_path.decode("utf-8")
        except UnicodeDecodeError as exc:
            raise ReportError("tree contains a non-UTF-8 path") from exc
        entries[path] = Entry(mode=mode, kind=kind, oid=oid)
    return entries


def blob_bytes(repo: Path, oid: str) -> bytes:
    return _git(repo, "cat-file", "blob", oid).stdout


def diff_trees(base: Dict[str, Entry], side: Dict[str, Entry]) -> List[Dict[str, object]]:
    changes: List[Dict[str, object]] = []
    for path in sorted(set(base) | set(side)):
        old, new = base.get(path), side.get(path)
        if old == new:
            continue
        if old is None:
            changes.append({"path": path, "status": "added", "side": new.as_dict()})
        elif new is None:
            changes.append({"path": path, "status": "deleted", "base": old.as_dict()})
        else:
            changes.append({
                "path": path, "status": "modified",
                "base": old.as_dict(), "side": new.as_dict(),
            })
    return changes


def _parse_conflict_hunks(merged: bytes) -> List[Dict[str, object]]:
    """Split `git merge-file --diff3` output into exact marker blocks."""
    lines = merged.splitlines(keepends=True)
    hunks: List[Dict[str, object]] = []
    state: Optional[str] = None
    ours: List[bytes] = []
    base: List[bytes] = []
    theirs: List[bytes] = []
    marker: List[bytes] = []
    for line in lines:
        if line.startswith(b"<<<<<<< "):
            if state is not None:
                raise ReportError("malformed merge-file conflict block")
            state = "ours"
            ours, base, theirs, marker = [], [], [], [line]
        elif state == "ours" and line.startswith(b"||||||| "):
            state = "base"
            marker.append(line)
        elif state in ("ours", "base") and line == b"=======\n":
            state = "theirs"
            marker.append(line)
        elif state == "theirs" and line.startswith(b">>>>>>> "):
            marker.append(line)
            hunks.append({
                "index": len(hunks) + 1,
                "upstream": b"".join(ours).decode("utf-8", "replace"),
                "base": b"".join(base).decode("utf-8", "replace"),
                "indica": b"".join(theirs).decode("utf-8", "replace"),
                "markers": b"".join(marker).decode("utf-8", "replace"),
            })
            state = None
        elif state == "ours":
            ours.append(line)
        elif state == "base":
            base.append(line)
        elif state == "theirs":
            theirs.append(line)
    if state is not None:
        raise ReportError("unterminated merge-file conflict block")
    return hunks


def merge_file_conflict(repo: Path, upstream: bytes, base: bytes, indica: bytes,
                        tmp_dir: Optional[Path]) -> Tuple[int, bytes, Optional[int]]:
    """Run non-destructive `git merge-file -p` on temp copies; returns (rc, merged, hunks)."""
    if tmp_dir is not None and not tmp_dir.is_dir():
        raise ReportError(f"--tmp-dir is not a directory: {tmp_dir}")
    try:
        with tempfile.TemporaryDirectory(prefix="indica-upstream-", dir=str(tmp_dir) if tmp_dir else None) as td:
            t = Path(td)
            up_p, base_p, ind_p = t / "upstream", t / "base", t / "indica"
            up_p.write_bytes(upstream)
            base_p.write_bytes(base)
            ind_p.write_bytes(indica)
            env = os.environ.copy()
            env["GIT_TERMINAL_PROMPT"] = "0"
            env["GIT_NO_LAZY_FETCH"] = "1"
            env["GIT_OPTIONAL_LOCKS"] = "0"
            p = subprocess.run(
                ["git", "--no-optional-locks", "merge-file", "-p", "--diff3",
                 "-L", "upstream", "-L", "base", "-L", "indica",
                 str(up_p), str(base_p), str(ind_p)],
                capture_output=True, timeout=GIT_TIMEOUT, env=env,
            )
    except (OSError, subprocess.TimeoutExpired) as exc:
        raise ReportError(f"git merge-file setup failed: {exc}") from exc
    rc = p.returncode
    if rc != 0 and (rc < 0 or rc > 127):
        detail = p.stderr.decode("utf-8", "replace").strip().splitlines()
        raise ReportError("git merge-file failed: " + (detail[0] if detail else f"exit {rc}"))
    return rc, p.stdout, (rc if rc > 0 else 0)


def build_report(repo: Path, base_rev: str, upstream_rev: str, indica_rev: str,
                 tmp_dir: Optional[Path]) -> Dict[str, object]:
    if not repo.is_dir():
        raise ReportError(f"repository directory not found: {repo}")
    base_commit = resolve_commit(repo, base_rev, "base")
    upstream_commit = resolve_commit(repo, upstream_rev, "upstream")
    indica_commit = resolve_commit(repo, indica_rev, "indica")
    commits = {
        "base": commit_info(repo, base_commit),
        "upstream": commit_info(repo, upstream_commit),
        "indica": commit_info(repo, indica_commit),
    }
    trees = {k: ls_tree(repo, v["commit"]) for k, v in commits.items()}
    base_tree, upstream_tree, indica_tree = trees["base"], trees["upstream"], trees["indica"]

    indica_delta = diff_trees(base_tree, indica_tree)
    upstream_delta = diff_trees(base_tree, upstream_tree)
    direct_delta = diff_trees(upstream_tree, indica_tree)
    indica_by_path = {c["path"]: c for c in indica_delta}
    upstream_by_path = {c["path"]: c for c in upstream_delta}

    def final_entry(side: Dict[str, Entry], path: str) -> Optional[Entry]:
        return side.get(path)

    overlaps: List[Dict[str, object]] = []
    for path in sorted(set(indica_by_path) & set(upstream_by_path)):
        i_entry = final_entry(indica_tree, path)
        u_entry = final_entry(upstream_tree, path)
        overlaps.append({
            "path": path,
            "indica_status": indica_by_path[path]["status"],
            "upstream_status": upstream_by_path[path]["status"],
            "same_change": i_entry == u_entry,
        })

    conflicts: List[Dict[str, object]] = []
    carried: List[str] = []
    preserved: List[str] = []
    clean_overlaps: List[str] = []
    identical_changes: List[str] = []
    conflict_hunk_total = 0

    for path in sorted(set(indica_by_path) | set(upstream_by_path)):
        in_indica = path in indica_by_path
        in_upstream = path in upstream_by_path
        if in_indica and not in_upstream:
            carried.append(path)
            continue
        if in_upstream and not in_indica:
            preserved.append(path)
            continue
        b = base_tree.get(path)
        u = upstream_tree.get(path)
        i = indica_tree.get(path)
        if u == i:
            identical_changes.append(path)
            continue
        if i is None and u is None:
            identical_changes.append(path)
            continue
        if i is None:
            conflicts.append({
                "path": path, "kind": "modify/delete", "hunks": [],
                "upstream": u.as_dict() if u else None, "base": b.as_dict() if b else None, "indica": None,
                "description": "upstream modified the file, Indica deleted it",
            })
            continue
        if u is None:
            conflicts.append({
                "path": path, "kind": "delete/modify", "hunks": [],
                "upstream": None, "base": b.as_dict() if b else None, "indica": i.as_dict(),
                "description": "upstream deleted the file, Indica modified it",
            })
            continue
        # Both sides exist and differ. Only regular blobs can be merged line-wise.
        if b is not None and (b.kind != "blob" or u.kind != "blob" or i.kind != "blob"):
            conflicts.append({
                "path": path, "kind": "entry-type", "hunks": [],
                "upstream": u.as_dict(), "base": b.as_dict(), "indica": i.as_dict(),
                "description": "non-blob entries differ between sides",
            })
            continue
        if u.kind != "blob" or i.kind != "blob":
            conflicts.append({
                "path": path, "kind": "entry-type", "hunks": [],
                "upstream": u.as_dict(), "base": b.as_dict() if b else None, "indica": i.as_dict(),
                "description": "non-blob entries differ between sides",
            })
            continue
        if b is not None and u.mode != i.mode:
            conflicts.append({
                "path": path, "kind": "mode", "hunks": [],
                "upstream": u.as_dict(), "base": b.as_dict(), "indica": i.as_dict(),
                "description": "file modes differ between sides",
            })
            continue
        base_blob = blob_bytes(repo, b.oid) if b is not None else b""
        up_blob = blob_bytes(repo, u.oid)
        ind_blob = blob_bytes(repo, i.oid)
        kind = "add/add" if b is None else "content"
        if b"\0" in base_blob or b"\0" in up_blob or b"\0" in ind_blob:
            conflicts.append({
                "path": path, "kind": "binary", "hunks": [],
                "upstream": u.as_dict(), "base": b.as_dict() if b else None, "indica": i.as_dict(),
                "description": "binary files differ on both sides",
            })
            continue
        rc, merged, conflicts_count = merge_file_conflict(repo, up_blob, base_blob, ind_blob, tmp_dir)
        if rc == 0:
            clean_overlaps.append(path)
            continue
        hunks = _parse_conflict_hunks(merged)
        if not hunks:
            raise ReportError(f"merge-file reported {conflicts_count} conflict(s) but no conflict blocks for {path}")
        conflict_hunk_total += len(hunks)
        conflicts.append({
            "path": path, "kind": kind, "hunks": hunks,
            "upstream": u.as_dict(), "base": b.as_dict() if b else None, "indica": i.as_dict(),
            "description": "content conflict" if kind == "content" else "both sides added different content",
        })

    result = "conflicts" if conflicts else "clean"
    report = {
        "schema": SCHEMA,
        "repository": str(repo.resolve()),
        "commits": commits,
        "identity": {
            "base_tree": commits["base"]["tree"],
            "upstream_tree": commits["upstream"]["tree"],
            "indica_tree": commits["indica"]["tree"],
            "base_tree_equals_upstream_tree": commits["base"]["tree"] == commits["upstream"]["tree"],
            "base_tree_equals_indica_tree": commits["base"]["tree"] == commits["indica"]["tree"],
            "upstream_tree_equals_indica_tree": commits["upstream"]["tree"] == commits["indica"]["tree"],
        },
        "deltas": {
            "indica_vs_base": indica_delta,
            "upstream_vs_base": upstream_delta,
            "indica_vs_upstream": direct_delta,
        },
        "overlaps": overlaps,
        "migration": {
            "result": result,
            "conflict_files": len(conflicts),
            "conflict_hunks": conflict_hunk_total,
            "conflicts": conflicts,
            "carried_from_indica": carried,
            "preserved_from_upstream": preserved,
            "clean_overlaps": clean_overlaps,
            "identical_changes": identical_changes,
        },
        "summary": {
            "indica_delta_files": len(indica_delta),
            "upstream_delta_files": len(upstream_delta),
            "indica_vs_upstream_files": len(direct_delta),
            "overlap_files": len(overlaps),
            "conflict_files": len(conflicts),
            "conflict_hunks": conflict_hunk_total,
            "carried_files": len(carried),
            "preserved_upstream_files": len(preserved),
            "clean_overlap_files": len(clean_overlaps),
        },
    }
    return report


def format_text(report: Dict[str, object]) -> str:
    c = report["commits"]
    s = report["summary"]
    lines = [
        "Indica upstream migration delta/conflict report",
        f"base:     {c['base']['commit']} tree {c['base']['tree']}",
        f"upstream: {c['upstream']['commit']} tree {c['upstream']['tree']}",
        f"indica:   {c['indica']['commit']} tree {c['indica']['tree']}",
        f"identity: base==upstream={report['identity']['base_tree_equals_upstream_tree']} "
        f"upstream==indica={report['identity']['upstream_tree_equals_indica_tree']}",
        f"deltas: indica_vs_base={s['indica_delta_files']} upstream_vs_base={s['upstream_delta_files']} "
        f"indica_vs_upstream={s['indica_vs_upstream_files']}",
        f"overlaps: {s['overlap_files']}",
        f"migration: {report['migration']['result']} conflict_files={s['conflict_files']} "
        f"conflict_hunks={s['conflict_hunks']} carried={s['carried_files']} "
        f"preserved_upstream={s['preserved_upstream_files']} clean_overlaps={s['clean_overlap_files']}",
    ]
    if report["overlaps"]:
        lines.append("overlap files:")
        for o in report["overlaps"]:
            lines.append(f"  {o['path']} ({o['indica_status']} / {o['upstream_status']}, same_change={o['same_change']})")
    if report["migration"]["conflicts"]:
        lines.append("conflicts:")
        for cnf in report["migration"]["conflicts"]:
            lines.append(f"  {cnf['path']}: {cnf['kind']} ({len(cnf['hunks'])} hunk(s))")
            for h in cnf["hunks"]:
                lines.append(f"    hunk {h['index']}:")
                for part in ("upstream", "base", "indica"):
                    lines.append(f"      {part}: {h[part]!r}")
    return "\n".join(lines) + "\n"


def parse_args(argv: Optional[Sequence[str]] = None) -> argparse.Namespace:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--repo", default=".", help="Git repository/worktree to read (default: current directory)")
    p.add_argument("--base", required=True, help="base commit/tree-ish (upstream snapshot Indica forked from)")
    p.add_argument("--upstream", required=True, help="target upstream commit/tree-ish")
    p.add_argument("--indica", default="HEAD", help="Indica commit/tree-ish (default: HEAD)")
    p.add_argument("--format", choices=("text", "json"), default="text")
    p.add_argument("--out", help="write report to this file instead of stdout")
    p.add_argument("--tmp-dir", help="private temporary directory for git merge-file inputs")
    return p.parse_args(argv)


def main(argv: Optional[Sequence[str]] = None) -> int:
    try:
        args = parse_args(argv)
        repo = Path(args.repo)
        tmp_dir = Path(args.tmp_dir) if args.tmp_dir else None
        report = build_report(repo, args.base, args.upstream, args.indica, tmp_dir)
        output = json.dumps(report, indent=2, sort_keys=True) + "\n" if args.format == "json" else format_text(report)
        if args.out:
            out_path = Path(args.out)
            out_path.write_text(output, encoding="utf-8", newline="\n")
        else:
            sys.stdout.write(output)
        return 1 if report["migration"]["conflicts"] else 0
    except ReportError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
