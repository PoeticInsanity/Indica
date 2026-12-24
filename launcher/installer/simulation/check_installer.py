# Copyright (C) 2026 the Coroq contributors and Indica contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Static checks of the Indica installer script and build helpers (no ISCC needed)."""
import importlib.util
import json
import pathlib
import re
import sys

HERE = pathlib.Path(__file__).resolve().parent
INSTALLER = HERE.parent
LAUNCHER = INSTALLER.parent
ROOT = LAUNCHER.parent


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def need(ok, what):
    if not ok:
        raise AssertionError(what)


def main():
    iss = (INSTALLER / "indica.iss").read_text(encoding="utf-8-sig")
    need(not (INSTALLER / "coroq.iss").exists(), "old coroq.iss removed")
    for token in [
        "AppId={{7E3B2A41-9C5D-4F18-A6E2-3D8B5C1F9A27}",
        "AppName=Indica",
        "AppVersion={#AppVersion}",
        "VersionInfoVersion={#AppNumericVersion}",
        "OutputBaseFilename=Indica-Setup-{#AppSemver}",
        "UninstallDisplayName=Indica {#AppVersion}",
        "DefaultDirName={autopf}\\Indica",
        "UsePreviousAppDir=yes",
        "SetupIconFile={#RepoDir}\\assets\\launcher\\indica.ico",
        "UninstallDisplayIcon={app}\\Indica.exe",
        "DefaultDirName={autopf}\\Indica",
        "OwnEntry = '{7E3B2A41-9C5D-4F18-A6E2-3D8B5C1F9A27}_is1';",
        "ExpandConstant('{app}\\indica-files.json')",
        "UninstallList[I] := 'indica-files.json';",
        "ExpandConstant('{app}\\IndicaSetup.exe')",
        "ExpandConstant('{app}\\.indica-version')",
        "Name: \"{autoprograms}\\Indica\"; Filename: \"{app}\\Indica.exe\"",
        "Name: \"{autodesktop}\\Indica\"; Filename: \"{app}\\Indica.exe\"",
        "Type: filesandordirs; Name: \"{app}\\.indica-*\"",
        "SetupMutex=IndicaSetup,Global\\IndicaSetup",
        "WizardBackColor=#F4F0FA",
        "WizardBackColorDynamicDark=#07040D",
        'Source: "{#SourceDir}\\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs',
    ]:
        need(token in iss, f"indica.iss is missing: {token}")
    # Visible Coroq names must not appear outside legal/internal names.
    legal = ("Copyright (C) 2026 the Coroq contributors", "SignTool=coroq", "coroq-cli.exe", "coroq-desktop.exe",
             "coroq-engine.exe", "coroq-engine-znver5.exe", "coroq-engine-znver4.exe", "coroq-watch.exe", "coroq-nvprofile.exe")
    for number, line in enumerate(iss.splitlines(), 1):
        if re.search("coroq", line, re.I) and not any(token.lower() in line.lower() for token in legal):
            raise AssertionError(f"indica.iss:{number}: unexpected Coroq: {line}")
    for visible in ["Coroq.exe", "CoroqSetup.exe", "CoroqSetup", "coroq.app", "gtahub", "fluxer"]:
        need(visible.lower() not in iss.lower(), f"indica.iss still names {visible}")

    for fn in ["PointUninstallToFrontEnd", "CleanEntriesAt", "ProductEntryHere", "EntryAnywhere", "WriteFrontEndEntry", "RemoveOtherEntries"]:
        need(fn in iss, f"indica.iss is missing the multi-view ARP helper {fn}")
    for token in ["HKCU32", "HKCU64", "HKLM32", "HKLM64",
                  "RegWriteStringValue(Root, Key, 'DisplayName', 'Indica {#AppVersion}')",
                  "RegWriteStringValue(Root, Key, 'DisplayVersion', '{#AppVersion}')",
                  "RegWriteStringValue(Root, Key, 'InstallLocation', Folder)"]:
        need(token in iss, f"indica.iss multi-view ARP is missing: {token}")

    installer = load("indica_build_installer", INSTALLER / "build_installer.py")
    bundle = load("indica_build_bundle", INSTALLER / "build_bundle.py")
    for module, name in [(installer, "build_installer"), (bundle, "build_bundle")]:
        need(hasattr(module, "version_parts"), f"{name} version_parts")
        need(module.version_parts("0.3.0 RC.2") == ("0.3.0-rc.2", "0.3.0 RC.2", "0.3.0.0"), f"{name} RC display/semver/numeric")
        need(module.version_parts("0.3.0-rc.2") == ("0.3.0-rc.2", "0.3.0 RC.2", "0.3.0.0"), f"{name} semver input")
        need(module.version_parts("0.3.0") == ("0.3.0", "0.3.0", "0.3.0.0"), f"{name} release version")
        try:
            module.version_parts("0.3.0.0")
            raise AssertionError(f"{name} accepted a four-part numeric version as input")
        except ValueError:
            pass
    build_installer = (INSTALLER / "build_installer.py").read_text(encoding="utf-8")
    need('str(HERE / "indica.iss")' in build_installer and "Indica-Setup-{semver}.exe" in build_installer, "build_installer Indica script/output")
    for required in ("Indica.exe", "coroq-desktop.exe", "native/coroq-engine.exe", "indica-files.json", "LICENSE.txt"):
        need(f'"{required}"' in build_installer, f"build_installer tree requirement {required}")
    build_bundle = (INSTALLER / "build_bundle.py").read_text(encoding="utf-8")
    for token in ['"IndicaSetup.exe"', "Indica-Setup-{semver}.exe", '"version": display', 'HERE / "build_installer.py"']:
        need(token in build_bundle, f"build_bundle.py is missing {token}")
    need("CoroqSetup" not in build_bundle and "Coroq-Setup" not in build_bundle and "CoroqSetup" not in build_installer, "old setup names gone from build helpers")

    art = load("indica_check_art", HERE / "check_art.py")
    art.main()

    print("installer static checks: OK (indica.iss identity/version/ARP/markers, display/semver/numeric ordering, build helpers)")


if __name__ == "__main__":
    try:
        main()
    except AssertionError as error:
        print("installer static checks: FAIL -", error)
        sys.exit(1)
