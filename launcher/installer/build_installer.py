# Copyright (C) 2026 the Coroq contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Build the Windows installer from the release tree.

  python installer/build_installer.py --tree TREE --version X.Y.Z

TREE is the release tree written by scripts/release_tree.py tree. The setup is unsigned.

Needs Inno Setup 6.5+ (ISCC.exe) and the Microsoft VC++ 2015-2022 x64 redistributable from a
Visual Studio installation (VC\\Redist\\MSVC\\<version>\\vc_redist.x64.exe) or --redist.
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

def version_parts(version):
    text = version.strip().replace(" RC.", "-rc.")
    match = re.fullmatch(r"(\d+)\.(\d+)\.(\d+)(?:-(test|beta|rc)\.(\d+))?", text)
    if not match:
        raise ValueError(f"unsupported version: {version}")
    core = ".".join(match.group(i) for i in (1, 2, 3))
    kind, number = match.group(4), match.group(5)
    display = f"{core} RC.{number}" if kind == "rc" else (f"{core}-{kind}.{number}" if kind else core)
    numeric = core + "." + (number if kind == "test" else "0")
    return text, display, numeric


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


def find_redist():
    best = None
    for base in (os.environ.get("ProgramFiles(x86)"), os.environ.get("ProgramFiles")):
        if not base:
            continue
        for path in Path(base, "Microsoft Visual Studio").glob("*/*/VC/Redist/MSVC/*/vc_redist.x64.exe"):
            match = re.fullmatch(r"(\d+)\.(\d+)\.(\d+)", path.parent.name)
            if match:
                version = tuple(int(x) for x in match.groups())
                if best is None or version > best[1]:
                    best = (path, version)
    if best is None:
        sys.exit("error: no vc_redist.x64.exe in a Visual Studio installation; pass --redist and --redist-version")
    return best


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--tree", required=True, type=Path)
    parser.add_argument("--version", required=True)
    parser.add_argument("--out", type=Path, default=ROOT / "target/dist")
    parser.add_argument("--redist", type=Path)
    parser.add_argument("--redist-version", help="Major.Minor.Build of --redist")
    args = parser.parse_args()
    semver, display, numeric = version_parts(args.version)
    if not re.fullmatch(r"\d+\.\d+\.\d+(-[a-z]+\.[0-9]+)?", semver):
        parser.error("--version X.Y.Z, X.Y.Z-rc.N, X.Y.Z-beta.N or X.Y.Z-test.N")
    tree = args.tree.resolve()
    for required in ("Indica.exe", "coroq-desktop.exe", "native/coroq-engine.exe", "indica-files.json", "LICENSE.txt"):
        if not (tree / required).is_file():
            parser.error(f"{tree} is not a release tree: no {required} (scripts/release_tree.py tree)")
    if args.redist:
        if not args.redist_version or not re.fullmatch(r"\d+\.\d+\.\d+", args.redist_version):
            parser.error("--redist needs --redist-version Major.Minor.Build")
        redist, redist_version = args.redist, tuple(int(x) for x in args.redist_version.split("."))
    else:
        redist, redist_version = find_redist()
    if tuple(redist_version) < (14, 40, 0):
        parser.error(f"the VC++ redistributable {'.'.join(map(str, redist_version))} is older than 14.40")
    args.out.mkdir(parents=True, exist_ok=True)
    command = [
        str(find_iscc()), "/Qp",
        f"/DAppVersion={display}",
        f"/DAppSemver={semver}",
        f"/DAppNumericVersion={numeric}",
        f"/DSourceDir={tree}",
        f"/DOutputDir={args.out.resolve()}",
        f"/DRepoDir={ROOT}",
        f"/DRedist={Path(redist).resolve()}",
        f"/DRedistMajor={redist_version[0]}",
        f"/DRedistMinor={redist_version[1]}",
        f"/DRedistBuild={redist_version[2]}",
    ]
    command.append(str(HERE / "indica.iss"))
    subprocess.run(command, check=True)
    setup = args.out / f"Indica-Setup-{semver}.exe"
    print(f"{setup} ({setup.stat().st_size / 1e6:.1f} MB), unsigned (test build)")


if __name__ == "__main__":
    main()
