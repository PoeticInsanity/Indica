#!/usr/bin/env python3
"""Assemble a clean Indica update payload zip from build outputs (local tool).

Only managed release files are written:
  indica.exe, Indica Launcher.exe, indica-version.txt, shader-replace/**

No saves, configs, caches, logs, mod user data, trainer state, or secrets are
read. The zip has fixed timestamps so identical inputs produce identical bytes.

Example:
  python tools/indica-update/build-payload.py --version 0.2.0-exp.2 \
    --runtime-exe target/release/vodka.exe --launcher-exe target/release/larp-launcher.exe \
    --shader-pack target/release/shader-replace --out indica-payload.zip
"""
from __future__ import annotations
import argparse
import hashlib
import pathlib
import re
import sys
import zipfile

VERSION_RE = re.compile(r"^[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z][0-9A-Za-z.-]*)?$")
FIXED_TIME = (2026, 1, 1, 0, 0, 0)


def add_bytes(zf: zipfile.ZipFile, name: str, data: bytes) -> None:
    info = zipfile.ZipInfo(name, FIXED_TIME)
    info.compress_type = zipfile.ZIP_DEFLATED
    info.external_attr = 0o644 << 16
    zf.writestr(info, data, compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--version", required=True)
    ap.add_argument("--runtime-exe", required=True)
    ap.add_argument("--launcher-exe", required=True)
    ap.add_argument("--shader-pack", required=True)
    ap.add_argument("--out", required=True)
    args = ap.parse_args()
    if not VERSION_RE.match(args.version):
        raise SystemExit("version must look like 0.2.0 or 0.2.0-exp.2 (no leading v)")
    runtime = pathlib.Path(args.runtime_exe)
    launcher = pathlib.Path(args.launcher_exe)
    shaders = pathlib.Path(args.shader_pack)
    if not runtime.is_file():
        raise SystemExit(f"runtime exe not found: {runtime}")
    if not launcher.is_file():
        raise SystemExit(f"launcher exe not found: {launcher}")
    if not shaders.is_dir():
        raise SystemExit(f"shader pack folder not found: {shaders}")
    entries: list[tuple[str, bytes]] = [
        ("indica.exe", runtime.read_bytes()),
        ("Indica Launcher.exe", launcher.read_bytes()),
        ("indica-version.txt", (args.version + "\n").encode("ascii")),
    ]
    seen: set[str] = set()
    for path in sorted(shaders.rglob("*")):
        if not path.is_file():
            continue
        rel = path.relative_to(shaders).as_posix()
        parts = rel.split("/")
        if rel.startswith("/") or ":" in rel or ".." in parts or "" in parts:
            raise SystemExit(f"unsafe shader-pack path: {rel}")
        lower = rel.lower()
        if lower.startswith(("data/", "cache/", "logs/", "backups/")) or lower.endswith((".log", ".ini", ".csv", ".key")):
            raise SystemExit(f"shader-pack folder contains a non-release file: {rel}")
        if lower in seen:
            raise SystemExit(f"duplicate release path: {rel}")
        seen.add(lower)
        entries.append(("shader-replace/" + rel, path.read_bytes()))
    if not any(name.startswith("shader-replace/") and name.endswith(".dxil") for name, _ in entries):
        raise SystemExit("shader pack contains no .dxil replacements")
    out = pathlib.Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
        for name, data in entries:
            add_bytes(zf, name, data)
    raw = out.read_bytes()
    digest = hashlib.sha256(raw).hexdigest()
    print(f"wrote {out}: files={len(entries)} bytes={len(raw)} sha256={digest}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
