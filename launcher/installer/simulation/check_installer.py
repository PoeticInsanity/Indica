# Copyright (C) 2026 the Coroq contributors and Indica contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Static checks of the Indica installer script and build helpers (no ISCC needed).

  python check_installer.py [--live-arp]

--live-arp additionally compiles indica.iss with Inno Setup into a temp folder and runs an
isolated per-user install, reinstall and uninstall against a temp /DIR (no UAC; refuses if a
real Indica ARP own entry or shortcut exists; restores HKCU and shortcuts).
"""
import argparse
import importlib.util
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import time

HERE = pathlib.Path(__file__).resolve().parent
INSTALLER = HERE.parent
LAUNCHER = INSTALLER.parent
ROOT = LAUNCHER.parent
QOL_PAYLOAD = ROOT / "tools" / "indica-qol" / "qol_payload.py"


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def need(ok, what):
    if not ok:
        raise AssertionError(what)


OWN_KEY = "{7E3B2A41-9C5D-4F18-A6E2-3D8B5C1F9A27}_is1"
UNINSTALL_KEY = r"Software\Microsoft\Windows\CurrentVersion\Uninstall"
DUPLICATE_KEY = "{33333333-4444-5555-6666-777777777777}_is1"
FOREIGN_KEY = "{99999999-2222-3333-4444-555555555555}_is1"
OTHER_FOLDER_KEY = "{44444444-5555-6666-7777-888888888888}_is1"


def same_root_view(iss):
    """Evaluate the real SameRootView expression from indica.iss over all root pairs."""
    match = re.search(r"function SameRootView\(A, B: Integer\): Boolean;\s*begin\s*Result := (.*?);\s*end;", iss, re.S)
    need(match is not None, "indica.iss SameRootView helper is missing")
    expression = " ".join(match.group(1).split())
    roots = {"HKCU32": 1, "HKCU64": 2, "HKLM32": 3, "HKLM64": 4}
    python = expression
    for name in sorted(roots, key=len, reverse=True):
        python = re.sub(r"\b" + name + r"\b", str(roots[name]), python)
    python = re.sub(r"(?<![<>=!])=(?!=)", "==", python)
    need(re.fullmatch(r"[0-9()=<>! A-Za-z]+", python) is not None, f"unexpected SameRootView expression: {expression}")

    def same(a, b):
        return bool(eval(python, {"__builtins__": {}}, {"A": roots[a], "B": roots[b]}))
    return same


def alias_model_checks(iss):
    same = same_root_view(iss)
    roots = ("HKCU32", "HKCU64", "HKLM32", "HKLM64")
    for a in roots:
        for b in roots:
            expected = (a == b) or (a.startswith("HKCU") and b.startswith("HKCU"))
            need(same(a, b) == expected, f"SameRootView({a}, {b}) should be {expected}")
    need("else if (CompareText(Names[I], OwnEntry) = 0) and (ProtectOwn or SameRootView(Root, KeepRoot)) then Skip := True;" in iss,
         "CleanEntriesAt must preserve OwnEntry across the HKCU32/HKCU64 alias")
    need("(ProtectOwn or (Root = KeepRoot))" not in iss, "CleanEntriesAt compares raw roots; HKCU32/HKCU64 alias deletes OwnEntry")
    for root in roots:
        need(f"CleanEntriesAt({root}, Folder, KeepRoot, False);" in iss, f"PointUninstallToFrontEnd does not clean {root} with KeepRoot")

    # Model the Windows views: HKCU32/HKCU64 alias the same physical HKCU key; HKLM views are distinct.
    storage = {"HKCU32": "HKCU", "HKCU64": "HKCU", "HKLM32": "HKLM32", "HKLM64": "HKLM64"}
    folder = r"C:\Apps\Indica"
    old_folder = r"C:\Apps\Indica Old"

    def entry(where, shown="Indica 0.3.3"):
        return {"DisplayName": shown, "InstallLocation": where, "UninstallString": f'"{where}\\unins000.exe"'}

    def seed():
        return {
            "HKCU": {
                OWN_KEY: entry(folder, "Indica"),
                DUPLICATE_KEY: entry(folder),
                OTHER_FOLDER_KEY: entry(old_folder),
                FOREIGN_KEY: entry(folder, "Other App"),
            },
            "HKLM32": {OWN_KEY: entry(folder)},
            "HKLM64": {OWN_KEY: entry(folder)},
        }

    def norm(text):
        return (text or "").rstrip("\\").lower()

    def product_entry_here(reg, root, name):
        item = reg[storage[root]].get(name)
        if not item:
            return False
        shown = (item.get("DisplayName") or "").lower()
        if shown != "indica" and not shown.startswith("indica ") and name.lower() != OWN_KEY.lower():
            return False
        return norm(item.get("InstallLocation")) == norm(folder)

    def clean(reg, root, keep_root, protect_own, alias_aware=True):
        removed = []
        for name in list(reg[storage[root]]):
            if not product_entry_here(reg, root, name):
                continue
            if name.lower() == OWN_KEY.lower():
                keep = True if protect_own else (same(root, keep_root) if alias_aware else root == keep_root)
                if keep:
                    continue
            del reg[storage[root]][name]
            removed.append(name)
        return removed

    # Per-user PointUninstallToFrontEnd: KeepRoot=HKCU64; HKCU32 must not delete the shared own entry.
    reg = seed()
    reg["HKCU"][OWN_KEY]["UninstallString"] = f'"{folder}\\IndicaSetup.exe" /uninstall /scope=user /target="{folder}"'
    for root in roots:
        clean(reg, root, "HKCU64", False)
    need(OWN_KEY in reg["HKCU"], "per-user KeepRoot HKCU64 deleted OwnEntry through the HKCU32/HKCU64 alias")
    need(reg["HKCU"][OWN_KEY]["UninstallString"] == f'"{folder}\\IndicaSetup.exe" /uninstall /scope=user /target="{folder}"',
         "front-end UninstallString was not kept")
    need(DUPLICATE_KEY not in reg["HKCU"], "duplicate entry of the same folder was not removed")
    need(OTHER_FOLDER_KEY in reg["HKCU"] and FOREIGN_KEY in reg["HKCU"],
         "another Indica folder or a foreign app entry was removed (per-user)")
    need(OWN_KEY not in reg["HKLM32"] and OWN_KEY not in reg["HKLM64"], "stale HKLM own entries were not cleaned for per-user")

    old = seed()
    clean(old, "HKCU32", "HKCU64", False, alias_aware=False)
    need(OWN_KEY not in old["HKCU"], "old raw-root comparison must reproduce the deleted OwnEntry regression")

    # Machine installs keep only the chosen HKLM view's own entry; HKLM32 and HKLM64 stay distinct.
    for keep in ("HKLM64", "HKLM32"):
        reg = seed()
        for root in roots:
            clean(reg, root, keep, False)
        other = "HKLM32" if keep == "HKLM64" else "HKLM64"
        need(OWN_KEY in reg[keep], f"machine KeepRoot {keep} lost its own entry")
        need(OWN_KEY not in reg[other], f"HKLM32/HKLM64 must stay distinct: {other} own entry should be cleaned")
        need(OWN_KEY not in reg["HKCU"], "machine keep should clean a stale HKCU own entry")
        need(DUPLICATE_KEY not in reg["HKCU"], "machine keep left the duplicate entry")
        need(OTHER_FOLDER_KEY in reg["HKCU"] and FOREIGN_KEY in reg["HKCU"], "machine keep removed another folder or foreign app")

    # RemoveOtherEntries (uninstall) protects OwnEntry everywhere and cleans true duplicates/other roots.
    reg = seed()
    for root in roots:
        clean(reg, root, -1, True)
    need(OWN_KEY in reg["HKCU"], "uninstall cleanup with ProtectOwn removed OwnEntry through the alias")
    need(OWN_KEY in reg["HKLM32"] and OWN_KEY in reg["HKLM64"], "ProtectOwn must leave OwnEntry untouched in every view")
    need(DUPLICATE_KEY not in reg["HKCU"], "uninstall cleanup left the duplicate entry")
    need(OTHER_FOLDER_KEY in reg["HKCU"] and FOREIGN_KEY in reg["HKCU"], "uninstall cleanup removed another folder or foreign app")


def find_iscc():
    configured = os.environ.get("COROQ_ISCC")
    if configured:
        path = pathlib.Path(configured)
        if path.is_file() and path.name.lower() == "iscc.exe":
            return path
        raise AssertionError(f"invalid COROQ_ISCC: {configured}")
    for base in (os.environ.get("LOCALAPPDATA", ""), os.environ.get("ProgramFiles(x86)", ""), os.environ.get("ProgramFiles", "")):
        if not base:
            continue
        for sub in ("Programs/Inno Setup 6/ISCC.exe", "Inno Setup 6/ISCC.exe"):
            path = pathlib.Path(base) / sub
            if path.is_file():
                return path
    found = shutil.which("ISCC.exe")
    if found:
        return pathlib.Path(found)
    raise AssertionError("live ARP check needs Inno Setup 6 ISCC.exe (set COROQ_ISCC)")


def live_arp_check():
    need(sys.platform == "win32", "live ARP check requires Windows")
    import winreg
    user, machine = winreg.HKEY_CURRENT_USER, winreg.HKEY_LOCAL_MACHINE
    views = (winreg.KEY_WOW64_64KEY, winreg.KEY_WOW64_32KEY)

    def read_entry(hive, view, name):
        try:
            with winreg.OpenKey(hive, UNINSTALL_KEY + "\\" + name, 0, winreg.KEY_READ | view) as key:
                values, index = {}, 0
                while True:
                    try:
                        field, value, _ = winreg.EnumValue(key, index)
                    except OSError:
                        break
                    values[field] = value
                    index += 1
                return values
        except FileNotFoundError:
            return None
        except OSError as error:
            if getattr(error, "winerror", None) == 2:
                return None
            raise

    def write_entry(hive, view, name, values):
        with winreg.CreateKeyEx(hive, UNINSTALL_KEY + "\\" + name, 0, winreg.KEY_WRITE | view) as key:
            for field, value in values.items():
                winreg.SetValueEx(key, field, 0, winreg.REG_SZ, value)

    def delete_entry(hive, view, name):
        try:
            winreg.DeleteKeyEx(hive, UNINSTALL_KEY + "\\" + name, view, 0)
        except OSError as error:
            if getattr(error, "winerror", None) != 2:
                raise

    def own_anywhere():
        return any(read_entry(hive, view, OWN_KEY) is not None for hive in (user, machine) for view in views)

    need(not own_anywhere(), "an Indica ARP own entry already exists; refusing isolated live ARP check")
    for name in (DUPLICATE_KEY, FOREIGN_KEY, OTHER_FOLDER_KEY):
        for view in views:
            need(read_entry(user, view, name) is None, f"test ARP key already exists: {name}")
    iscc = find_iscc()
    root = pathlib.Path(tempfile.mkdtemp(prefix="indica-live-arp-"))
    install_dir = root / "Indica Live ARP"
    seeded = False
    shortcuts = [pathlib.Path(os.environ["APPDATA"]) / r"Microsoft\Windows\Start Menu\Programs\Indica.lnk",
                 pathlib.Path(os.environ["USERPROFILE"]) / r"Desktop\Indica.lnk"]
    need(not any(path.exists() for path in shortcuts), "an Indica shortcut already exists; refusing isolated live install/cleanup")
    try:
        tree, out = root / "tree", root / "out"
        (tree / "native").mkdir(parents=True)
        tree_files = [
            "Indica.exe", "coroq-desktop.exe", "coroq-cli.exe", "coroq-nvprofile.exe", "coroq_simd.dll",
            "native/coroq-engine.exe", "native/coroq-watch.exe", "native/engine-switches.txt",
            "native/manifest/pipelines-series-s.cqm", "native/manifest/pipelines-series-x.cqm",
            "IndicaSetup.exe",
            "changelog.json", "RELEASE_NOTES.md", "LICENSE.txt", "NOTICE", "THIRD_PARTY.md",
            "docs/overview.md", "docs/overview.fr.md", "docs/mods.md", "docs/mods.fr.md",
            "docs/script-hooks.md", "docs/script-hooks.fr.md", "docs/cli.md", "docs/cli.fr.md",
            "docs/mcp.md", "docs/mcp.fr.md", "docs/f10-controls.md", "docs/f10-controls.fr.md",
            "docs/f10-quick.md", "docs/f10-quick.fr.md", "docs/manual-migration.md",
        ]
        for rel in tree_files:
            path = tree / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            if rel in ("docs/f10-controls.md", "docs/f10-controls.fr.md"):
                path.write_text("Coroq 1.5.1 TrueKeys documentation\n", encoding="utf-8")
            elif rel.endswith(".exe") or rel.endswith(".dll"):
                path.write_bytes(b"MZ dummy " + rel.encode("ascii") + b"\n")
            else:
                path.write_text("dummy " + rel + "\n", encoding="utf-8")
        qol = load("indica_qol_payload", QOL_PAYLOAD)
        qol.stage_tree(qol.default_cache_root(), tree)
        listed = sorted(p.relative_to(tree).as_posix() for p in tree.rglob("*") if p.is_file()) + ["indica-files.json"]
        (tree / "indica-files.json").write_text(json.dumps({"format": 1, "files": listed}), encoding="utf-8")
        env = dict(os.environ)
        env["COROQ_ISCC"] = str(iscc)
        build = subprocess.run(
            [sys.executable, str(INSTALLER / "build_installer.py"), "--tree", str(tree), "--version", "0.3.3", "--out", str(out)],
            env=env, capture_output=True, text=True, errors="replace", timeout=180)
        need(build.returncode == 0, f"ISCC compile of indica.iss failed: {build.stdout}\n{build.stderr}")
        setup = out / "Indica-Setup-0.3.3.exe"
        need(setup.is_file(), "ISCC produced no setup exe")

        def entry(where, shown="Indica 0.3.3"):
            return {"DisplayName": shown, "DisplayVersion": "0.3.3", "InstallLocation": str(where),
                    "UninstallString": f'"{where}\\IndicaSetup.exe" /uninstall /scope=user /target="{where}"'}

        write_entry(user, winreg.KEY_WOW64_64KEY, DUPLICATE_KEY, entry(install_dir))
        write_entry(user, winreg.KEY_WOW64_64KEY, FOREIGN_KEY,
                    {"DisplayName": "Other App", "DisplayVersion": "1.0", "InstallLocation": str(install_dir),
                     "UninstallString": f'"{install_dir}\\Other.exe" /uninstall'})
        write_entry(user, winreg.KEY_WOW64_64KEY, OTHER_FOLDER_KEY, entry(root / "Indica Keep"))
        seeded = True

        install_log = root / "install.log"
        result = subprocess.run(
            [str(setup), "/CURRENTUSER", "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/NOICONS", "/LANG=en",
             "/DIR=" + str(install_dir), "/LOG=" + str(install_log)],
            capture_output=True, text=True, errors="replace", timeout=180)
        need(result.returncode == 0, f"isolated per-user install failed: exit {result.returncode} {result.stderr}")
        log = install_log.read_text(encoding="utf-8", errors="replace") if install_log.is_file() else ""
        need("Administrative install mode: No" in log, "isolated install did not run per-user")
        need("Installation process succeeded." in log, "Inno Setup did not finish the isolated install")
        need(f"Uninstall entry points to {install_dir}\\IndicaSetup.exe" in log, "PointUninstallToFrontEnd did not rewrite the own entry")
        need(f"Removed a duplicate uninstall entry of this folder: {OWN_KEY}" not in log,
             "installer deleted its own ARP entry as a duplicate through the HKCU32/HKCU64 alias")
        need((install_dir / ".indica-version").read_text(encoding="utf-8").strip() == "0.3.3", "install marker missing")
        need((install_dir / "Indica.exe").is_file(), "dummy launcher not installed")

        expected = f'"{install_dir}\\IndicaSetup.exe" /uninstall /scope=user /target="{install_dir}"'
        for view in views:
            values = read_entry(user, view, OWN_KEY)
            need(values is not None, f"per-user install lost its HKCU ARP own entry (view {view})")
            need(values.get("UninstallString") == expected, f"UninstallString is not the front-end command: {values.get('UninstallString')}")
            need(values.get("QuietUninstallString") == expected + " /S", f"QuietUninstallString wrong: {values.get('QuietUninstallString')}")
            need(values.get("DisplayName") == "Indica 0.3.3" and values.get("DisplayVersion") == "0.3.3", f"display values wrong: {values}")
            need(os.path.normcase(str(values.get("InstallLocation", "")).rstrip("\\")) == os.path.normcase(str(install_dir)),
                 f"InstallLocation wrong: {values.get('InstallLocation')}")
            need(os.path.normcase(str(values.get("DisplayIcon", "")).rstrip("\\")) == os.path.normcase(str(install_dir / "Indica.exe")),
                 f"DisplayIcon wrong: {values.get('DisplayIcon')}")
        need(read_entry(user, winreg.KEY_WOW64_64KEY, DUPLICATE_KEY) is None, "duplicate Indica ARP entry of this folder was not removed")
        need(read_entry(user, winreg.KEY_WOW64_64KEY, FOREIGN_KEY) is not None, "foreign app ARP entry of this folder was removed")
        need(read_entry(user, winreg.KEY_WOW64_64KEY, OTHER_FOLDER_KEY) is not None, "another Indica folder's ARP entry was removed")
        need(not shortcuts[1].exists(), "isolated install created a Desktop shortcut without the desktopicon task")
        # The Start Menu entry is allowed (it is removed by the uninstaller below); it must point at the temp folder.
        shortcut_note = "Start Menu shortcut created" if shortcuts[0].exists() else "no shortcut created"

        # Update/repair over the same folder: the pre-existing own entry must survive and stay on the front-end.
        again_log = root / "install-again.log"
        again = subprocess.run(
            [str(setup), "/CURRENTUSER", "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/NOICONS", "/LANG=en",
             "/DIR=" + str(install_dir), "/LOG=" + str(again_log)],
            capture_output=True, text=True, errors="replace", timeout=180)
        need(again.returncode == 0, f"isolated reinstall/update failed: exit {again.returncode} {again.stderr}")
        again_text = again_log.read_text(encoding="utf-8", errors="replace") if again_log.is_file() else ""
        need(f"Uninstall entry points to {install_dir}\\IndicaSetup.exe" in again_text, "reinstall/update did not rewrite the own entry")
        need(f"Removed a duplicate uninstall entry of this folder: {OWN_KEY}" not in again_text,
             "reinstall/update deleted its own ARP entry as a duplicate through the HKCU32/HKCU64 alias")
        for view in views:
            values = read_entry(user, view, OWN_KEY)
            need(values is not None and values.get("UninstallString") == expected, "reinstall/update lost or broke the own entry")

        uninstaller = install_dir / "unins000.exe"
        need(uninstaller.is_file(), "isolated install wrote no unins000.exe")
        removed = subprocess.run([str(uninstaller), "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"],
                                 capture_output=True, text=True, errors="replace", timeout=120)
        need(removed.returncode == 0, f"isolated uninstall failed: exit {removed.returncode} {removed.stderr}")
        deadline = time.time() + 30
        while time.time() < deadline and (own_anywhere() or (install_dir / "Indica.exe").exists()):
            time.sleep(0.2)
        need(not own_anywhere(), "isolated uninstall left the Indica ARP own entry")
        need(not (install_dir / "Indica.exe").exists() and not (install_dir / "indica-files.json").exists(), "isolated uninstall left files")
        need(read_entry(user, winreg.KEY_WOW64_64KEY, FOREIGN_KEY) is not None, "isolated uninstall removed the foreign ARP entry")
        need(read_entry(user, winreg.KEY_WOW64_64KEY, OTHER_FOLDER_KEY) is not None, "isolated uninstall removed another Indica folder's ARP entry")
        need(not any(path.exists() for path in shortcuts), "isolated uninstall left an Indica shortcut")
        return f"isolated per-user install kept HKCU32/HKCU64 own entry + front-end UninstallString, removed duplicates, uninstalled clean ({shortcut_note})"
    finally:
        for path in shortcuts:
            try:
                if path.is_file():
                    path.unlink()
            except OSError:
                pass
        if seeded:
            for name in (DUPLICATE_KEY, FOREIGN_KEY, OTHER_FOLDER_KEY):
                for view in views:
                    try:
                        delete_entry(user, view, name)
                    except OSError:
                        pass
        for hive in (user, machine):
            for view in views:
                try:
                    values = read_entry(hive, view, OWN_KEY)
                    if values is not None:
                        where = str(values.get("InstallLocation") or values.get("UninstallString") or "")
                        if os.path.normcase(str(install_dir)) in os.path.normcase(where):
                            delete_entry(hive, view, OWN_KEY)
                except OSError:
                    pass
        shutil.rmtree(root, ignore_errors=True)


def main(argv=None):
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
        "Name: \"{autoprograms}\\Indica\"; Filename: \"{app}\\Indica.exe\"; WorkingDir: \"{app}\"; AppUserModelID: \"PoeticInsanity.Indica.Launcher\"",
        "Name: \"{autodesktop}\\Indica\"; Filename: \"{app}\\Indica.exe\"",
        "Name: \"{autodesktop}\\Indica\"; Filename: \"{app}\\Indica.exe\"; WorkingDir: \"{app}\"; AppUserModelID: \"PoeticInsanity.Indica.Launcher\"; Tasks: desktopicon",
        "Type: filesandordirs; Name: \"{app}\\.indica-*\"",
        "SetupMutex=IndicaSetup,Global\\IndicaSetup",
        "WizardBackColor=#F4F0FA",
        "WizardBackColorDynamicDark=#07040D",
        'Source: "{#SourceDir}\\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs',
    ]:
        need(token in iss, f"indica.iss is missing: {token}")
    need("game.ico" not in iss, "indica.iss must not use the game icon for launcher shortcuts or setup")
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
    alias_model_checks(iss)

    installer = load("indica_build_installer", INSTALLER / "build_installer.py")
    bundle = load("indica_build_bundle", INSTALLER / "build_bundle.py")
    for module, name in [(installer, "build_installer"), (bundle, "build_bundle")]:
        need(hasattr(module, "version_parts"), f"{name} version_parts")
        need(module.version_parts("0.3.0 RC.2") == ("0.3.0-rc.2", "0.3.0 RC.2", "0.3.0.0"), f"{name} RC display/semver/numeric")
        need(module.version_parts("0.3.0-rc.2") == ("0.3.0-rc.2", "0.3.0 RC.2", "0.3.0.0"), f"{name} semver input")
        need(module.version_parts("0.3.0") == ("0.3.0", "0.3.0", "0.3.0.0"), f"{name} release version")
        need(module.version_parts("0.4.0-alpha.1") == ("0.4.0-alpha.1", "0.4.0 Alpha 1", "0.4.0.0"), f"{name} alpha display/semver/numeric")
        try:
            module.version_parts("0.3.0.0")
            raise AssertionError(f"{name} accepted a four-part numeric version as input")
        except ValueError:
            pass
    build_installer = (INSTALLER / "build_installer.py").read_text(encoding="utf-8")
    need('str(HERE / "indica.iss")' in build_installer and "Indica-Setup-{semver}.exe" in build_installer, "build_installer Indica script/output")
    for required in ("Indica.exe", "coroq-desktop.exe", "coroq-cli.exe", "coroq-nvprofile.exe", "native/coroq-engine.exe",
                     "native/coroq-watch.exe", "native/engine-switches.txt", "native/manifest/pipelines-series-s.cqm",
                     "native/manifest/pipelines-series-x.cqm", "indica-files.json", "LICENSE.txt", "docs/f10-controls.md",
                     "docs/f10-controls.fr.md", "docs/f10-quick.md", "docs/f10-quick.fr.md", "docs/manual-migration.md",
                     "qol/manifest.json"):
        need(f'"{required}"' in build_installer, f"build_installer tree requirement {required}")
    need("check_qol_tree" in build_installer and "module.verify_tree" in build_installer,
         "build_installer must verify qol/ before running ISCC")
    need("check_151_tree" in build_installer and "TrueKeys" in build_installer,
         "build_installer must verify TrueKeys docs")
    build_bundle = (INSTALLER / "build_bundle.py").read_text(encoding="utf-8")
    for token in ['"IndicaSetup.exe"', "Indica-Setup-{semver}.exe", '"version": display', 'HERE / "build_installer.py"']:
        need(token in build_bundle, f"build_bundle.py is missing {token}")
    need("check_qol_tree(tree)" in build_bundle, "build_bundle.py must verify qol/ before building")
    need("CoroqSetup" not in build_bundle and "Coroq-Setup" not in build_bundle and "CoroqSetup" not in build_installer, "old setup names gone from build helpers")
    package_windows = (LAUNCHER / "scripts" / "package_windows.py").read_text(encoding="utf-8")
    need('CLI_DOC = "docs/cli.md"' in package_windows and "def check_coroq_161(" in package_windows,
         "package_windows.py must define CLI_DOC and validate the upstream 1.6.1 contracts")
    release_tree = (LAUNCHER / "scripts" / "release_tree.py").read_text(encoding="utf-8")
    need("native/manifest/pipelines-series-s.cqm" in release_tree and "native/engine-switches.txt" in release_tree,
         "release_tree.py must require the upstream 1.6.1 engine manifests")

    art = load("indica_check_art", HERE / "check_art.py")
    art.main()

    print("installer static checks: OK (indica.iss identity/version/ARP/markers, HKCU32/HKCU64 alias model, display/semver/numeric ordering, build helpers)")
    parser = argparse.ArgumentParser(description="Installer script checks")
    parser.add_argument("--live-arp", action="store_true", help="compile indica.iss and run an isolated per-user install/uninstall")
    options = parser.parse_args(argv)
    if options.live_arp:
        print("installer live ARP check:", live_arp_check())


if __name__ == "__main__":
    try:
        main()
    except AssertionError as error:
        print("installer static checks: FAIL -", error)
        sys.exit(1)
