# Copyright (C) 2026 the Coroq contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Build IndicaSetup.exe.

  python scripts/build_setup.py --out DIR --version X.Y.Z  (for example 0.4.0-rc.1)
      the light build, for the release tree: it uninstalls an installation ({app}\\IndicaSetup.exe)
  python scripts/build_setup.py --out DIR --version X.Y.Z --payload Indica-Setup-X.Y.Z.exe --payload-json payload.json
      the full build, the one download: the silent installer and its description embedded

The program is not signed here; signing is a separate step of the release.
"""
import argparse
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path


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


ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(Path(__file__).resolve().parent))


def build(out, version, payload=None, payload_json=None):
    version, display, numeric = version_parts(version)
    out = Path(out)
    out.mkdir(parents=True, exist_ok=True)
    if (payload is None) != (payload_json is None):
        raise SystemExit("--payload and --payload-json go together")
    framework = Path(os.environ["WINDIR"]) / "Microsoft.NET/Framework64/v4.0.30319"
    launcher = ROOT / "src/launcher"
    setup = ROOT / "src/setup"
    art = ROOT / "assets/launcher"
    icon = art / ("indica.ico" if (art / "indica.ico").exists() else "coroq.ico")
    work = out / "setup-build"
    work.mkdir(exist_ok=True)
    manifest = work / "setup.manifest"
    manifest.write_text((launcher / "app.manifest").read_text(encoding="utf-8")
                        .replace("@VERSION@.0", numeric).replace("@VERSION@", display).replace("Indica.Desktop", "Indica.Setup"), encoding="utf-8")
    attrs = work / "version.cs"
    attrs.write_text('[assembly:System.Runtime.Versioning.TargetFramework(".NETFramework,Version=v4.8")]\n'
                     '[assembly:System.Reflection.AssemblyVersion("' + numeric + '")]\n'
                     '[assembly:System.Reflection.AssemblyFileVersion("' + numeric + '")]\n'
                     '[assembly:System.Reflection.AssemblyInformationalVersion("' + display + '")]\n'
                     '[assembly:System.Reflection.AssemblyCompany("Indica contributors")]\n'
                     '[assembly:System.Reflection.AssemblyProduct("Indica")]\n'
                     '[assembly:System.Reflection.AssemblyTitle("Indica Setup")]\n'
                     '[assembly:System.Reflection.AssemblyCopyright("Copyright (C) 2026 the Coroq contributors and Indica contributors")]\n',
                     encoding="ascii")
    resources = [(p, p.name) for p in sorted((setup / "locales").glob("setup-*.json"))]
    resources += [(setup / "setup.xaml", "setup.xaml"), (icon, icon.name),
                  (ROOT / "LICENSE", "LICENSE.txt")]
    from build_desktop import check_shapes, check_tokens, check_us_english
    check_shapes(ROOT / "design/tokens.json", launcher, setup)
    check_us_english(setup / "locales/setup-en.json")
    shared = ROOT / "assets/launcher/fonts"
    fonts = [shared / name for name in ("ArchivoExpanded-ExtraBold.ttf", "ArchivoSemiExpanded-Bold.ttf", "IBMPlexSans-Regular.ttf",
                                        "IBMPlexSans-Medium.ttf", "IBMPlexSans-SemiBold.ttf", "IBMPlexMono-Regular.ttf",
                                        "IBMPlexMono-Medium.ttf", "IBMPlexMono-SemiBold.ttf")]
    wordmark = shared / "IndicaWordmark.ttf"
    if wordmark.is_file():
        fonts.insert(2, wordmark)
    missing = [p.name for p in fonts if not p.is_file()]
    if missing:
        raise SystemExit(f"{shared}: the Archivo, IBM Plex and optional Indica wordmark faces of Indica Setup are missing: {', '.join(missing)}")
    resources += [(p, p.name) for p in fonts]
    resources += [(check_tokens(ROOT / "design/tokens.json", setup / "setup.xaml"), "tokens.json")]
    if payload is not None:
        resources += [(Path(payload), "Indica.Payload.exe"), (Path(payload_json), "Indica.Payload.json")]
    sources = sorted(setup.glob("*.cs")) + [launcher / "Ui.cs", launcher / "Brand.cs", launcher / "FolderPicker.cs",
                                           launcher / "Theme.cs", launcher / "BrandLockup.cs", launcher / "Icons.cs", launcher / "IconPaths.cs",
                                           launcher / "CopyMetrics.cs", launcher / "Authenticode.cs", launcher / "ProfileFile.cs",
                                           launcher / "SharedUpdateFile.cs", launcher / "InterfaceLanguages.cs",
                                           launcher / "ProductNames.cs", launcher / "GlassWindow.cs", launcher / "SecondPress.cs", launcher / "Glass.cs",
                                           launcher / "ScrollFade.cs", launcher / "KitPassing.cs", launcher / "LoaderMark.cs", launcher / "WindowsEntry.cs",
                                           launcher / "ProfileRemoval.cs", launcher / "RecycleBin.cs", launcher / "TempFolder.cs", launcher / "SetupCopy.cs",
                                           launcher / "WindowFit.cs", launcher / "ProfileFolder.cs"]
    assemblies = ["System.Core", "System.Xml", "System.Web.Extensions", "System.Windows.Forms",
                  "WPF/PresentationCore", "WPF/PresentationFramework", "WPF/WindowsBase", "System.Xaml"]
    dest = out / "IndicaSetup.exe"
    target = ["/target:winexe"]
    subprocess.run([framework / "csc.exe", "/nologo", *target, "/platform:x64", "/optimize+",
                    "/utf8output", "/codepage:65001", "/win32manifest:" + str(manifest), "/win32icon:" + str(icon),
                    "/out:" + str(dest), *["/reference:" + str(framework / (a + ".dll")) for a in assemblies],
                    *["/resource:" + str(p) + "," + name for p, name in resources], attrs, *sources], check=True)
    shutil.rmtree(work, ignore_errors=True)
    return dest


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--out", required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--payload")
    parser.add_argument("--payload-json")
    a = parser.parse_args()
    if sys.platform != "win32":
        parser.error("Indica Setup is built on Windows")
    print(build(a.out, a.version, a.payload, a.payload_json))
