# Copyright (C) 2026 the Coroq contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Unpack the Windows package into a release tree and write its file list, indica-files.json.

    python scripts/release_tree.py tree --package ZIP --out DIR
    python scripts/release_tree.py list --tree DIR

`list` writes the file list of a folder that is already complete. A release tree must
carry the pinned QoL payload folder qol/ (verified against tools/indica-qol/qol-manifest.json)
and every pinned NVIDIA Streamline runtime file. Neither command goes through when a program
of the tree needs a file of Microsoft's Visual C++ runtime that does not come with it, nor
when a file of OUTSIDE, which the repository does not hold, is not the one pinned here. A
tree may go without such a file and its folder.
"""

import argparse
import ast
import hashlib
import json
import re
import struct
import sys
import zipfile
from pathlib import Path, PurePosixPath

FILE_LIST = "indica-files.json"
OUTSIDE = {
    "native/dlss-int8/kernels.bin": (
        13948932, "1ca82eb22bc25ed87a872d60e58a392cafa02d81338f196ba62f4233cd4f2421", "the setting it is for stays hidden",
    ),
    "native/mfg-unlocker-1.8.1/MFGUnlocker.dll": (
        18609664, "9e2173a119684b0352f3390cd762905239ffcc23ad52b1011949700c5d1e8fa7", "RTX 20 and 30 cards use 1.7.3",
    ),
}
VC_RUNTIME = re.compile(r"(?:msvcp|vcruntime|concrt|vccorlib|vcomp)140\w*\.dll")
PACKAGE_WINDOWS = Path(__file__).resolve().with_name("package_windows.py")
QOL_PAYLOAD = Path(__file__).resolve().parents[2] / "tools" / "indica-qol" / "qol_payload.py"
REQUIRED_FILES = (
    "Indica.exe", "coroq-desktop.exe", "coroq-cli.exe", "coroq-nvprofile.exe", "coroq_simd.dll",
    "native/coroq-engine.exe", "native/coroq-watch.exe", "native/engine-switches.txt",
    "native/manifest/pipelines-series-s.cqm", "native/manifest/pipelines-series-x.cqm",
    "changelog.json", "RELEASE_NOTES.md", "LICENSE.txt", "NOTICE", "THIRD_PARTY.md",
    "docs/overview.md", "docs/overview.fr.md", "docs/mods.md", "docs/mods.fr.md",
    "docs/script-hooks.md", "docs/script-hooks.fr.md", "docs/cli.md", "docs/cli.fr.md",
    "docs/mcp.md", "docs/mcp.fr.md", "docs/f10-controls.md", "docs/f10-controls.fr.md",
    "docs/f10-quick.md", "docs/f10-quick.fr.md", "docs/manual-migration.md",
    "docs/skills/coroq-mods/SKILL.md",
)


def check_required(tree):
    """Require the complete Indica 0.4.0 / upstream 1.6.1 base binaries and docs."""
    tree = Path(tree)
    missing = [name for name in REQUIRED_FILES if not (tree / name).is_file()]
    if missing:
        fail("release tree is incomplete (missing Indica 0.4.0 / upstream 1.6.1 files): " + ", ".join(missing))
    for name in ("docs/f10-controls.md", "docs/f10-controls.fr.md"):
        if "TrueKeys" not in (tree / name).read_text(encoding="utf-8", errors="replace"):
            fail(f"release tree {name} does not document TrueKeys")


def check_qol(tree):
    """Every Indica release tree carries the pinned QoL payload folder."""
    try:
        import importlib.util

        if not QOL_PAYLOAD.is_file():
            raise ValueError(f"QoL payload helper is missing: {QOL_PAYLOAD}")
        spec = importlib.util.spec_from_file_location("indica_qol_payload", QOL_PAYLOAD)
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        module.verify_tree(Path(tree))
    except Exception as exc:
        fail(f"QoL payload invalid or missing in release tree ({Path(tree) / 'qol'}): {exc}")


def pinned_streamline():
    """Read the pinned NVIDIA Streamline runtime hashes from package_windows.py."""
    try:
        module = ast.parse(PACKAGE_WINDOWS.read_text(encoding="utf-8"))
    except OSError as exc:
        fail(f"cannot read pinned Streamline list {PACKAGE_WINDOWS}: {exc}")
    for node in module.body:
        if isinstance(node, ast.Assign) and any(isinstance(t, ast.Name) and t.id == "STREAMLINE" for t in node.targets):
            pins = ast.literal_eval(node.value)
            if isinstance(pins, dict) and pins and all(isinstance(k, str) and isinstance(v, str) for k, v in pins.items()):
                return pins
            break
    fail(f"{PACKAGE_WINDOWS} has no pinned STREAMLINE map")


def check_pinned_streamline(tree):
    tree = Path(tree)
    folder = tree / "native" / "streamline"
    missing, mismatched = [], []
    for name, expected in sorted(pinned_streamline().items()):
        path = folder / name
        if not path.is_file():
            missing.append(name)
        elif sha256(path) != expected.lower():
            mismatched.append(name)
    if missing:
        fail("pinned NVIDIA Streamline runtime missing from the release tree (native/streamline/): " + ", ".join(missing))
    if mismatched:
        fail("pinned NVIDIA Streamline runtime changed in the release tree (native/streamline/): " + ", ".join(mismatched))


def fail(message):
    print(f"error: {message}", file=sys.stderr)
    sys.exit(1)


def safe_path(name):
    path = PurePosixPath(name)
    return (
        name
        and "\\" not in name
        and ":" not in name
        and not path.is_absolute()
        and all(part not in ("", ".", "..") for part in name.split("/"))
        and not name.split("/")[0].lower().startswith((".indica-", ".coroq-"))
        and len(name) <= 240
    )


def tree_files(tree):
    files = []
    for path in sorted(p for p in Path(tree).rglob("*") if p.is_file()):
        name = path.relative_to(tree).as_posix()
        if not safe_path(name):
            fail(f"unsafe path in the release tree: {name}")
        files.append(name)
    return files


def cmd_tree(args):
    out = Path(args.out)
    if out.exists() and any(out.iterdir()):
        fail(f"{out} is not empty")
    out.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(args.package) as archive:
        for info in archive.infolist():
            if info.is_dir():
                continue
            if not safe_path(info.filename):
                fail(f"unsafe package entry {info.filename}")
            target = out / info.filename
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(archive.read(info))
    for required in ("Indica.exe", "coroq-desktop.exe", "native/coroq-engine.exe"):
        if not (out / required).is_file():
            fail(f"the package has no {required}")
    check_required(out)
    write_file_list(out)
    match = re.search(r"Indica-(\d+\.\d+\.\d+(?:-(?:alpha|beta|rc|test)\.\d+)?)(?:-.*)?-(?:windows-x64|portable)\.zip$", Path(args.package).name)
    print(f"release tree {out} ({len(tree_files(out))} files){', version ' + match.group(1) if match else ''}")


def sha256(path):
    with open(path, "rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def imported_names(data):
    if data[:2] != b"MZ":
        return []
    header = struct.unpack_from("<I", data, 0x3C)[0]
    count, optional_size = struct.unpack_from("<H12xH", data, header + 6)
    optional = header + 24
    directories = optional + (112 if struct.unpack_from("<H", data, optional)[0] == 0x20B else 96)
    sections = [struct.unpack_from("<4I", data, optional + optional_size + 40 * i + 8) for i in range(count)]

    def offset(address):
        return next((address - start + raw for size, start, stored, raw in sections if start <= address < start + max(size, stored)), None)

    names, entry = [], offset(struct.unpack_from("<I", data, directories + 8)[0])
    while entry is not None:
        name = offset(struct.unpack_from("<I", data, entry + 12)[0])
        if name is None:
            break
        names.append(data[name : data.index(b"\0", name)].decode("ascii", "replace").lower())
        entry += 20
    return names


def missing_runtime(tree, names):
    present, missing = {n.lower() for n in names}, set()
    for name in names:
        if not name.lower().endswith((".exe", ".dll", ".pyd", ".asi")):
            continue
        folder = name.split("/")[0].lower() + "/" if "/" in name else ""
        for needed in imported_names((tree / name).read_bytes()):
            if VC_RUNTIME.fullmatch(needed):
                # QoL plugins run inside the engine process, whose VC runtime comes from
                # native/; qol/ itself has a pinned manifest inventory and cannot carry extras.
                where = "native/" + needed if name.lower().startswith("qol/") else folder + needed
                if where not in present:
                    missing.add(where)
    return sorted(missing)


def outside_file(path, name):
    size, expected, without = OUTSIDE[name]
    if not path.parent.is_dir():
        print(f"no {path}: {without}")
        return None
    data = path.read_bytes() if path.is_file() else b""
    if len(data) != size or hashlib.sha256(data).hexdigest() != expected:
        fail(f"{path} is not there or not the pinned one ({size} bytes, SHA-256 {expected[:12]}...)")
    return data


def write_file_list(tree):
    tree = Path(tree)
    for name in OUTSIDE:
        outside_file(tree / name, name)
    check_pinned_streamline(tree)
    check_required(tree)
    check_qol(tree)
    names = [n for n in tree_files(tree) if n != FILE_LIST]
    missing = missing_runtime(tree, names)
    if missing:
        fail("Visual C++ files missing from the release tree: " + ", ".join(missing))
    listing = {"format": 1, "sha256": {n: sha256(tree / n) for n in names}, "files": names + [FILE_LIST]}
    (tree / FILE_LIST).write_text(json.dumps(listing, indent=1) + "\n", encoding="utf-8")
    return names


def cmd_list(args):
    names = write_file_list(args.tree)
    print(f"{Path(args.tree) / FILE_LIST}: {len(names)} files and their SHA-256")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command", required=True)
    tree = sub.add_parser("tree")
    tree.add_argument("--package", required=True)
    tree.add_argument("--out", required=True)
    tree.set_defaults(func=cmd_tree)
    listing = sub.add_parser("list")
    listing.add_argument("--tree", required=True)
    listing.set_defaults(func=cmd_list)
    args = parser.parse_args()
    args.func(args)


if __name__ == "__main__":
    main()
