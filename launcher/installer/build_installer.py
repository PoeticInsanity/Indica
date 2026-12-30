# Copyright (C) 2026 the Coroq contributors and Indica contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Build the Windows installer from the release tree.

  python installer/build_installer.py --tree TREE --version "0.4.0-alpha.1"

TREE is the release tree written by scripts/release_tree.py tree, including the
verified qol/ folder (tools/indica-qol/qol-manifest.json). The setup is unsigned.

--version takes the display form ("0.4.0 Alpha 1") or semver ("0.4.0-alpha.1"); alpha, beta, rc and test prerelease forms are accepted. The display form
goes into the ARP DisplayName/DisplayVersion and marker, the semver names the output
Indica-Setup-<semver>.exe, and the numeric form (0.4.0.0) is the Windows FileVersion.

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
QOL_PAYLOAD = ROOT.parent / "tools" / "indica-qol" / "qol_payload.py"
REQUIRED_TREE_FILES = (
    "Indica.exe", "coroq-desktop.exe", "coroq-cli.exe", "coroq-nvprofile.exe", "coroq_simd.dll",
    "native/coroq-engine.exe", "native/coroq-watch.exe", "native/engine-switches.txt",
    "native/manifest/pipelines-series-s.cqm", "native/manifest/pipelines-series-x.cqm",
    "changelog.json", "RELEASE_NOTES.md", "LICENSE.txt", "NOTICE", "THIRD_PARTY.md",
    "docs/overview.md", "docs/overview.fr.md", "docs/mods.md", "docs/mods.fr.md",
    "docs/script-hooks.md", "docs/script-hooks.fr.md", "docs/cli.md", "docs/cli.fr.md",
    "docs/mcp.md", "docs/mcp.fr.md", "docs/f10-controls.md", "docs/f10-controls.fr.md",
    "docs/f10-quick.md", "docs/f10-quick.fr.md", "docs/manual-migration.md",
    "indica-files.json", "qol/manifest.json",
)


def check_qol_tree(tree):
    """Refuse to compile an Indica installer without the pinned qol/ payload tree."""
    import importlib.util

    if not QOL_PAYLOAD.is_file():
        raise ValueError(f"QoL payload helper is missing: {QOL_PAYLOAD}")
    spec = importlib.util.spec_from_file_location("indica_qol_payload", QOL_PAYLOAD)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    module.verify_tree(Path(tree))


def check_151_tree(tree):
    """Every Indica 1.6.x installer tree must carry the TrueKeys documentation."""
    tree = Path(tree)
    for name in ("docs/f10-controls.md", "docs/f10-controls.fr.md"):
        path = tree / name
        if not path.is_file():
            raise ValueError(f"release tree is missing {name} (TrueKeys docs)")
        if "TrueKeys" not in path.read_text(encoding="utf-8", errors="replace"):
            raise ValueError(f"{name} does not document TrueKeys")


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
    parser.add_argument("--version", required=True, help='display or semver version, e.g. "0.4.0-alpha.1" or "0.4.0 Alpha 1"')
    parser.add_argument("--out", type=Path, default=ROOT / "target/dist")
    args = parser.parse_args()
    try:
        semver, display, numeric = version_parts(args.version)
    except ValueError as error:
        parser.error(str(error))
    if not re.fullmatch(r"\d+\.\d+\.\d+(-[a-z]+\.[0-9]+)?", semver):
        parser.error("--version X.Y.Z, X.Y.Z-alpha.N, X.Y.Z-rc.N, X.Y.Z-beta.N or X.Y.Z-test.N")
    tree = args.tree.resolve()
    for required in REQUIRED_TREE_FILES:
        if not (tree / required).is_file():
            parser.error(f"{tree} is not a release tree: no {required} (scripts/release_tree.py tree)")
    try:
        check_151_tree(tree)
        check_qol_tree(tree)
    except Exception as exc:
        parser.error(f"{tree} is not a valid Indica 0.4.0 release tree: {exc}")
    args.out.mkdir(parents=True, exist_ok=True)
    command = [
        str(find_iscc()), "/Qp",
        f"/DAppVersion={display}",
        f"/DAppSemver={semver}",
        f"/DAppNumericVersion={numeric}",
        f"/DSourceDir={tree}",
        f"/DOutputDir={args.out.resolve()}",
        f"/DRepoDir={ROOT}",
        str(HERE / "indica.iss"),
    ]
    subprocess.run(command, check=True)
    setup = args.out / f"Indica-Setup-{semver}.exe"
    print(f"{setup} ({setup.stat().st_size / 1e6:.1f} MB), unsigned (test build)")


if __name__ == "__main__":
    main()
