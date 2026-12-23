# Copyright (C) 2026 the Coroq contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Build the Windows installer from the release tree.

  python installer/build_installer.py --tree TREE --version X.Y.Z

TREE is the release tree written by scripts/release_tree.py tree. The setup is unsigned.

Needs Inno Setup 6.5+ (ISCC.exe).
"""

import argparse
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path


HERE = Path(__file__).resolve().parent
ROOT = HERE.parent


def checked_compiler(path):
    if os.getenv("COROQ_ISCC_SIGNATURE") == "0":
        sys.exit("error: compiler signature verification required")
    signature = path.with_name("ISCmplr.dll.issig")
    if not signature.is_file() or not signature.stat().st_size:
        sys.exit("error: missing ISCmplr.dll.issig")
    return path


def find_iscc():
    configured = os.environ.get("COROQ_ISCC")
    if configured:
        path = Path(configured)
        if not path.is_absolute() or path.name.lower() != "iscc.exe" or not path.is_file():
            sys.exit("error: invalid COROQ_ISCC")
        return checked_compiler(path)
    for base in (os.environ.get("LOCALAPPDATA", ""), os.environ.get("ProgramFiles(x86)", ""), os.environ.get("ProgramFiles", "")):
        for sub in ("Programs/Inno Setup 6/ISCC.exe", "Inno Setup 6/ISCC.exe"):
            path = Path(base) / sub
            if base and path.is_file():
                return checked_compiler(path)
    found = shutil.which("ISCC.exe")
    if found:
        return checked_compiler(Path(found))
    sys.exit("error: Inno Setup 6 (ISCC.exe) not found: winget install JRSoftware.InnoSetup")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--tree", required=True, type=Path)
    parser.add_argument("--version", required=True)
    parser.add_argument("--out", type=Path, default=ROOT / "target/dist")
    args = parser.parse_args()
    if not re.fullmatch(r"\d+\.\d+\.\d+(-test\.\d+)?", args.version):
        parser.error("--version X.Y.Z or X.Y.Z-test.N")
    tree = args.tree.resolve()
    for required in ("Coroq.exe", "coroq-desktop.exe", "native/coroq-engine.exe", "coroq-files.json", "LICENSE.txt"):
        if not (tree / required).is_file():
            parser.error(f"{tree} is not a release tree: no {required} (scripts/release_tree.py tree)")
    args.out.mkdir(parents=True, exist_ok=True)
    command = [
        str(find_iscc()), "/Qp",
        f"/DAppVersion={args.version}",
        f"/DSourceDir={tree}",
        f"/DOutputDir={args.out.resolve()}",
        f"/DRepoDir={ROOT}",
    ]
    command.append(str(HERE / "coroq.iss"))
    subprocess.run(command, check=True)
    setup = args.out / f"Coroq-Setup-{args.version}.exe"
    print(f"{setup} ({setup.stat().st_size / 1e6:.1f} MB), unsigned (test build)")


if __name__ == "__main__":
    main()
