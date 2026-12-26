#!/usr/bin/env python3
"""Build the Indica signed-feed update payload from a complete release tree (Coroq 1.5.1 base).

The output zip contains every file of the release tree, including the release
manifest (`indica-files.json`) and the pinned QoL payload, and is uploaded as
`indica-payload.zip` on the matching GitHub release. The launcher verifies its
SHA-256 and size from the signed feed before staging any file.

Example:
  python tools/indica-update/build-payload.py \
    --tree D:\\VodkaMod\\staging\\indica-0.3.3 \
    --version 0.3.3 --out indica-payload.zip

Never reads saves, user settings, caches, logs, keys or private files.
"""
from __future__ import annotations

import argparse
import ast
import hashlib
import json
import re
import sys
import zipfile
from pathlib import Path

VERSION_RE = re.compile(r"^[0-9]+\.[0-9]+\.[0-9]+(?:-rc\.[1-9][0-9]{0,4})?$")
FIXED_TIME = (2026, 1, 1, 0, 0, 0)
MAX_FILE = 8 << 30
MAX_TOTAL = 32 << 30
MAX_ENTRIES = 20000
REQUIRED_FILES = (
    "Indica.exe", "coroq-desktop.exe", "coroq-cli.exe", "coroq-nvprofile.exe", "coroq_simd.dll",
    "IndicaSetup.exe",
    "native/coroq-engine.exe", "native/coroq-watch.exe", "native/engine-switches.txt",
    "native/manifest/pipelines-series-s.cqm", "native/manifest/pipelines-series-x.cqm",
    "native/streamline/nvngx_dlssnr.dll",
    "changelog.json", "RELEASE_NOTES.md", "LICENSE.txt", "NOTICE", "THIRD_PARTY.md",
    "docs/overview.md", "docs/overview.fr.md", "docs/mods.md", "docs/mods.fr.md",
    "docs/script-hooks.md", "docs/script-hooks.fr.md", "docs/cli.md", "docs/cli.fr.md",
    "docs/mcp.md", "docs/mcp.fr.md", "docs/f10-controls.md", "docs/f10-controls.fr.md",
    "docs/f10-quick.md", "docs/f10-quick.fr.md", "docs/manual-migration.md",
)
TRUEKEYS_DOCS = ("docs/f10-controls.md", "docs/f10-controls.fr.md")
REQUIRED_GROUPS = (
    "docs/", "licenses/", "runtime/", "native/D3D12/", "native/shader-replace/",
    "native/fsr/", "native/xess/", "native/streamline/", "native/manifest/",
    "native/benchmark/", "native/mfg-unlocker/",
)
PRIVATE_PREFIXES = ("data/", "cache/", "logs/", "backups/", "secrets/", ".git/")
PRIVATE_SUFFIXES = (".key", ".pem", ".pfx", ".p12")
PACKAGE_WINDOWS = Path(__file__).resolve().parents[2] / "launcher" / "scripts" / "package_windows.py"
QOL_PAYLOAD = Path(__file__).resolve().parents[2] / "tools" / "indica-qol" / "qol_payload.py"


def verify_qol_tree(tree: Path) -> dict:
    """Require and verify the pinned 0.3.1 qol/ folder before writing a payload."""
    try:
        import importlib.util

        if not QOL_PAYLOAD.is_file():
            raise ValueError(f"QoL payload helper is missing: {QOL_PAYLOAD}")
        spec = importlib.util.spec_from_file_location("indica_qol_payload", QOL_PAYLOAD)
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        return module.verify_tree(tree)
    except Exception as exc:
        fail(f"release tree qol/ is missing or invalid: {exc}")


def fail(message: str) -> "None":
    print(f"error: {message}", file=sys.stderr)
    raise SystemExit(1)


def pinned_streamline_names() -> list[str]:
    try:
        module = ast.parse(PACKAGE_WINDOWS.read_text(encoding="utf-8"))
    except OSError as exc:
        fail(f"cannot read pinned Streamline list {PACKAGE_WINDOWS}: {exc}")
    for node in module.body:
        if isinstance(node, ast.Assign) and any(isinstance(t, ast.Name) and t.id == "STREAMLINE" for t in node.targets):
            pins = ast.literal_eval(node.value)
            if isinstance(pins, dict) and pins and all(isinstance(k, str) for k in pins):
                return sorted(pins)
            break
    fail(f"{PACKAGE_WINDOWS} has no pinned STREAMLINE map")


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
    parser.add_argument("--tree", required=True, help="complete Indica 0.3.3 release tree (Coroq 1.5.1 base; with indica-files.json)")
    parser.add_argument("--version", required=True, help="version such as 0.3.3 or 0.3.3-rc.1 (no leading v)")
    parser.add_argument("--out", required=True, help="output payload zip, upload as indica-payload.zip")
    parser.add_argument("--file-list", default="indica-files.json", help="manifest file name inside the release tree")
    parser.add_argument("--parity-out", default="", help="optional parity report JSON for the A1 parity audit (required for release builds)")
    args = parser.parse_args()

    version = args.version
    if version.startswith("v") or not VERSION_RE.match(version):
        fail("version must look like 0.3.0 or 0.3.0-rc.2 (no leading v; rc channel accepts only -rc.N, N >= 1)")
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
        lower_name = name.lower()
        if lower_name.startswith(PRIVATE_PREFIXES) or lower_name.endswith(PRIVATE_SUFFIXES):
            fail(f"private/user-data path refused in release tree: {name}")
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
    for required in REQUIRED_FILES:
        if required not in names:
            fail(f"release tree is incomplete (missing required Coroq 1.5.1/Indica component): {required}")
    for streamline in pinned_streamline_names():
        required = "native/streamline/" + streamline
        if required not in names:
            fail(f"release tree is incomplete (missing pinned NVIDIA Streamline runtime file): {required}")
    lower_names = [name.lower() for name in names]
    for prefix in REQUIRED_GROUPS:
        if not any(name.startswith(prefix.lower()) for name in lower_names):
            fail(f"release tree is incomplete (missing required Coroq 1.5.1 component group): {prefix}")
    record_map = dict(records)
    for doc_name in TRUEKEYS_DOCS:
        if "TrueKeys" not in record_map[doc_name].decode("utf-8", "replace"):
            fail(f"release tree is incomplete (missing Coroq 1.5.1 TrueKeys docs): {doc_name}")
    manifest_path = tree / args.file_list
    manifest_bytes = manifest_path.read_bytes()
    qol_manifest = verify_qol_tree(tree)
    qol_manifest_bytes = (tree / "qol" / "manifest.json").read_bytes()
    try:
        manifest = json.loads(manifest_bytes.decode("utf-8-sig"))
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
    payload_sha = sha256_bytes(raw)
    if args.parity_out:
        hashes_by_name = {name: sha256_bytes(data) for name, data in records}
        groups = {"launcher": 0, "native": 0, "runtime": 0, "docs": 0, "licenses": 0, "qol": 0, "other": 0}
        for name, _ in records:
            lower = name.lower()
            if lower.startswith("qol/"):
                groups["qol"] += 1
            elif lower.startswith("native/"):
                groups["native"] += 1
            elif lower.startswith("runtime/"):
                groups["runtime"] += 1
            elif lower.startswith("docs/"):
                groups["docs"] += 1
            elif lower.startswith("licenses/"):
                groups["licenses"] += 1
            elif "/" not in name and lower.endswith((".exe", ".dll", ".json", ".md", ".txt")) or lower in ("notice", "license.txt", "third_party.md"):
                groups["launcher"] += 1
            else:
                groups["other"] += 1
        parity = {
            "schema": 1,
            "product": "indica",
            "version": version,
            "channel": "stable" if "-" not in version else "rc",
            "coroq_base": "1.5.1",
            "complete_tree": True,
            "file_list": args.file_list,
            "file_list_sha256": sha256_bytes(manifest_bytes),
            "payload_sha256": payload_sha,
            "payload_size": len(raw),
            "file_count": len(records),
            "total_uncompressed_bytes": total,
            "groups": groups,
            "qol": {
                "manifest_sha256": sha256_bytes(qol_manifest_bytes),
                "file_count": qol_manifest["file_count"] + 1,
                "total_bytes": qol_manifest["total_bytes"] + len(qol_manifest_bytes),
            },
            "files": [{"path": name, "size": len(data), "sha256": hashes_by_name[name]} for name, data in records],
        }
        parity_path = Path(args.parity_out)
        parity_path.parent.mkdir(parents=True, exist_ok=True)
        parity_path.write_text(json.dumps(parity, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
        print(f"parity report {parity_path}: files={len(records)} manifest_sha256={parity['file_list_sha256']}")
    print(f"wrote {out}: version={version} files={len(records)} bytes={len(raw)} sha256={payload_sha}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
