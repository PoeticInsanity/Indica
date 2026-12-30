# Copyright (C) 2026 the Coroq contributors and Indica contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Indica Setup = the launcher-styled front-end (IndicaSetup.exe) carrying the Inno Setup
installer (installer/indica.iss) as a resource, which it runs silently.

  1. python installer/build_bundle.py light --tree TREE --version "0.4.0-alpha.1"
     Builds the front-end without payload and puts it in the release tree as IndicaSetup.exe
     (installed beside the launcher, it opens from Windows' Apps list to uninstall).
  2. python installer/build_bundle.py full --tree TREE --version "0.4.0-alpha.1"
     Builds the silent installer from the tree, then the front-end carrying it, and writes
     target/dist/IndicaSetup.exe, unsigned. Every release publishes it under that one name
     beside the backend Indica-Setup-<semver>.exe.

TREE is the release tree written by scripts/release_tree.py tree. Both commands verify
the pinned qol/ payload folder (tools/indica-qol/qol-manifest.json) before building.
"""

import argparse
import hashlib
import importlib.util
import json
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
QOL_PAYLOAD = ROOT.parent / "tools" / "indica-qol" / "qol_payload.py"


def check_qol_tree(tree):
    import importlib.util

    if not QOL_PAYLOAD.is_file():
        raise ValueError(f"QoL payload helper is missing: {QOL_PAYLOAD}")
    spec = importlib.util.spec_from_file_location("indica_qol_payload", QOL_PAYLOAD)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    module.verify_tree(Path(tree))


def version_parts(version):
    text = version.strip().replace(" RC.", "-rc.")
    match = re.fullmatch(r"(\d+)\.(\d+)\.(\d+)(?:-(alpha|test|beta|rc)\.(\d+))?", text)
    if not match:
        raise ValueError(f"unsupported version: {version}")
    core = ".".join(match.group(i) for i in (1, 2, 3))
    kind, number = match.group(4), match.group(5)
    if kind == "alpha":
        display = f"{core} Alpha {number}"
    elif kind == "rc":
        display = f"{core} RC.{number}"
    else:
        display = f"{core}-{kind}.{number}" if kind else core
    numeric = core + "." + (number if kind == "test" else "0")
    return text, display, numeric


def release_tool():
    spec = importlib.util.spec_from_file_location("release_tree", ROOT / "scripts/release_tree.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def front_end(out, version, payload=None, payload_json=None):
    builder = ROOT / "scripts/build_setup.py"
    if not builder.is_file():
        sys.exit("error: scripts/build_setup.py (the front-end's builder) is missing")
    command = [sys.executable, str(builder), "--out", str(out), "--version", version]
    if payload:
        command += ["--payload", str(payload), "--payload-json", str(payload_json)]
    subprocess.run(command, check=True)
    exe = Path(out) / "IndicaSetup.exe"
    if not exe.is_file():
        sys.exit(f"error: the builder wrote no {exe}")
    return exe


def sha256(path):
    with open(path, "rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def cmd_light(args):
    tree = Path(args.tree)
    check_qol_tree(tree)
    with tempfile.TemporaryDirectory(prefix="indica-setup-light-") as work:
        exe = front_end(work, args.version)
        shutil.copyfile(exe, tree / "IndicaSetup.exe")
    release_tool().write_file_list(tree)
    print(f"{tree / 'IndicaSetup.exe'} (front-end without payload, in the release tree)")


def cmd_full(args):
    tree, out = Path(args.tree), Path(args.out)
    check_qol_tree(tree)
    if not (tree / "IndicaSetup.exe").is_file():
        sys.exit("error: run `light` first: the release tree has no IndicaSetup.exe")
    out.mkdir(parents=True, exist_ok=True)
    try:
        semver, display, numeric = version_parts(args.version)
    except ValueError as error:
        sys.exit(f"error: {error}")
    with tempfile.TemporaryDirectory(prefix="indica-setup-full-") as work:
        work = Path(work)
        command = [sys.executable, str(HERE / "build_installer.py"), "--tree", str(tree), "--version", display, "--out", str(work)]
        subprocess.run(command, check=True)
        payload = work / f"Indica-Setup-{semver}.exe"
        installed = sum(p.stat().st_size for p in tree.rglob("*") if p.is_file())
        (work / "payload.json").write_text(json.dumps({
            "version": display, "sha256": sha256(payload), "size": payload.stat().st_size, "installed_bytes": installed,
        }), encoding="utf-8")
        exe = front_end(work / "front-end", args.version, payload, work / "payload.json")
        target = out / "IndicaSetup.exe"
        shutil.copyfile(exe, target)
        shutil.copyfile(payload, out / payload.name)
    print(f"{target} ({target.stat().st_size / 1e6:.1f} MB, UNSIGNED (test build)); backend {out / payload.name}")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command", required=True)
    p = sub.add_parser("light"); p.add_argument("--tree", required=True); p.add_argument("--version", required=True)
    p.set_defaults(func=cmd_light)
    p = sub.add_parser("full"); p.add_argument("--tree", required=True); p.add_argument("--version", required=True)
    p.add_argument("--out", default=str(ROOT / "target/dist"))
    p.set_defaults(func=cmd_full)
    args = parser.parse_args()
    try:
        args.func(args)
    except ValueError as error:
        sys.exit(f"error: {error}")


if __name__ == "__main__":
    main()
