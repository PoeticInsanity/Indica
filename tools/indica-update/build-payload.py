#!/usr/bin/env python3
"""Build the Indica 1.5.0 signed-feed update payload from a release tree (local tool).

The output zip contains every file of the release tree, including the release
manifest (`indica-files.json`), and is uploaded as `indica-payload.zip` on the
matching GitHub release. The launcher verifies its SHA-256 and size from the
signed feed before staging any file.

Example:
  python tools/indica-update/build-payload.py \
    --tree D:\\VodkaMod\\staging\\indica-0.3.0-rc2 \
    --version 0.3.0-rc.2 --out indica-payload.zip

Never reads saves, user settings, caches, logs, keys or private files.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
import zipfile
from pathlib import Path

VERSION_RE = re.compile(r"^[0-9]+\.[0-9]+\.[0-9]+(?:-[a-z]{1,10}\.(?:0|[1-9][0-9]{0,4}))?$")
FIXED_TIME = (2026, 1, 1, 0, 0, 0)
MAX_FILE = 8 << 30
MAX_TOTAL = 32 << 30
MAX_ENTRIES = 20000
REQUIRED = ("Indica.exe", "coroq-desktop.exe", "indica-files.json")


def fail(message: str) -> "None":
    print(f"error: {message}", file=sys.stderr)
    raise SystemExit(1)


def safe_path(name: str) -> bool:
    if not name or len(name) > 240 or "\\" in name or ":" in name or name.startswith("/"):
        return False
    parts = name.split("/")
    if any(part in ("", ".", "..") for part in parts):
        return False
    if parts[0].lower().startswith(".indica-"):
        return False
    if any(ch in '<>"|?*' or ord(ch) < 32 for ch in name):
        return False
    return True


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--tree", required=True, help="complete 1.5.0 Indica release tree (with indica-files.json)")
    parser.add_argument("--version", required=True, help="version such as 0.3.0-rc.2 (no leading v)")
    parser.add_argument("--out", required=True, help="output payload zip, upload as indica-payload.zip")
    parser.add_argument("--file-list", default="indica-files.json", help="manifest file name inside the release tree")
    args = parser.parse_args()

    version = args.version
    if version.startswith("v") or not VERSION_RE.match(version):
        fail("version must look like 0.3.0 or 0.3.0-rc.2 (no leading v, lower-case prerelease word)")
    if int(version.split(".")[0]) != 0:
        fail("Indica release line is 0.x; upstream 1.x versions are not accepted")
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]{0,99}", args.file_list):
        fail("file-list must be a plain file name")
    tree = Path(args.tree)
    if not tree.is_dir():
        fail(f"release tree not found: {tree}")

    records: list[tuple[str, bytes]] = []
    seen: set[str] = set()
    total = 0
    for path in sorted(tree.rglob("*")):
        if path.is_symlink():
            fail(f"symlink refused in release tree: {path}")
        if not path.is_file():
            continue
        name = path.relative_to(tree).as_posix()
        if not safe_path(name):
            fail(f"unsafe path in release tree: {name}")
        key = name.lower()
        if key in seen:
            fail(f"duplicate release path (case-insensitive): {name}")
        seen.add(key)
        data = path.read_bytes()
        if len(data) > MAX_FILE:
            fail(f"file too large: {name}")
        total += len(data)
        if len(records) + 1 > MAX_ENTRIES or total > MAX_TOTAL:
            fail("release tree exceeds launcher limits")
        records.append((name, data))

    names = {name for name, _ in records}
    if args.file_list not in names:
        fail(f"release tree has no manifest {args.file_list} (build it with the release tooling first)")
    for required in REQUIRED:
        if required == args.file_list:
            continue
        if required not in names:
            fail(f"release tree is missing required file: {required}")
    try:
        manifest = json.loads((tree / args.file_list).read_text(encoding="utf-8-sig"))
    except Exception as exc:
        fail(f"{args.file_list} is not valid JSON: {exc}")
    listed = manifest.get("files") if isinstance(manifest, dict) else None
    if not isinstance(listed, list) or not all(isinstance(n, str) for n in listed):
        fail(f"{args.file_list} has no files list")
    if len(set(listed)) != len(listed) or set(listed) != names:
        fail(f"{args.file_list} does not list exactly the files of the release tree")
    hashes = manifest.get("sha256")
    if isinstance(hashes, dict):
        by_name = dict(records)
        for name, data in records:
            if name == args.file_list:
                continue
            expected = hashes.get(name)
            if not isinstance(expected, str) or expected.lower() != sha256_bytes(data):
                fail(f"{args.file_list} SHA-256 does not match the release file: {name}")
    elif len(records) > 1:
        fail(f"{args.file_list} has no sha256 map for the release files")

    out = Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    if out.exists():
        out.unlink()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
        for name, data in records:
            info = zipfile.ZipInfo(name, FIXED_TIME)
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o644 << 16
            zf.writestr(info, data, compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)
    raw = out.read_bytes()
    print(f"wrote {out}: version={version} files={len(records)} bytes={len(raw)} sha256={sha256_bytes(raw)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
