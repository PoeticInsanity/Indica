# Copyright (C) 2026 the Coroq contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Build CoroqSetup.exe.

  python scripts/build_setup.py --out DIR --version X.Y.Z
      the light build, for the release tree: it uninstalls an installation ({app}\\CoroqSetup.exe)
  python scripts/build_setup.py --out DIR --version X.Y.Z --payload Coroq-Setup-X.Y.Z.exe --payload-json payload.json
      the full build, the one download: the silent installer and its description embedded

The program is not signed here; signing is a separate step of the release.
"""
import argparse
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path


def legacy_environment():
    for prefix in ("COROQ_", "KELVAROQ_"):
        for key in sorted(k for k in os.environ if k.upper().startswith(prefix) and len(k) > len(prefix)):
            name = "COROQ_" + key[len(prefix):]
            if name in os.environ:
                print(f"env: {name} and {key} are both set; {name} is used", file=sys.stderr)
            else:
                os.environ[name] = os.environ[key]
                print(f"env: {key} is read under its old name; use {name}. The old name stops working in 1.4", file=sys.stderr)
            del os.environ[key]


legacy_environment()

ROOT = Path(__file__).resolve().parents[1]


def build(out, version, payload=None, payload_json=None):
    out = Path(out)
    out.mkdir(parents=True, exist_ok=True)
    if (payload is None) != (payload_json is None):
        raise SystemExit("--payload and --payload-json go together")
    framework = Path(os.environ["WINDIR"]) / "Microsoft.NET/Framework64/v4.0.30319"
    launcher = ROOT / "src/launcher"
    setup = ROOT / "src/setup"
    art = ROOT / "assets/launcher"
    icon = art / "coroq.ico"
    work = out / "setup-build"
    work.mkdir(exist_ok=True)
    core, _, pre = version.partition("-test.")
    numeric = core + "." + (pre if pre else "0")
    manifest = work / "setup.manifest"
    manifest.write_text((launcher / "app.manifest").read_text(encoding="utf-8")
                        .replace("@VERSION@.0", numeric).replace("@VERSION@", core).replace("Coroq.Desktop", "Coroq.Setup"), encoding="utf-8")
    attrs = work / "version.cs"
    attrs.write_text('[assembly:System.Runtime.Versioning.TargetFramework(".NETFramework,Version=v4.8")]\n'
                     '[assembly:System.Reflection.AssemblyVersion("' + numeric + '")]\n'
                     '[assembly:System.Reflection.AssemblyFileVersion("' + numeric + '")]\n'
                     '[assembly:System.Reflection.AssemblyInformationalVersion("' + version + '")]\n'
                     '[assembly:System.Reflection.AssemblyCompany("Coroq")]\n'
                     '[assembly:System.Reflection.AssemblyProduct("Coroq")]\n'
                     '[assembly:System.Reflection.AssemblyTitle("Coroq Setup")]\n'
                     '[assembly:System.Reflection.AssemblyCopyright("Copyright (C) 2026 the Coroq contributors")]\n',
                     encoding="ascii")
    resources = [(p, p.name) for p in sorted((setup / "locales").glob("setup-*.json"))]
    resources += [(setup / "setup.xaml", "setup.xaml"), (icon, "coroq.ico"),
                  (ROOT / "LICENSE", "LICENSE.txt")]
    from build_desktop import check_shapes, check_tokens, check_us_english
    check_shapes(ROOT / "design/tokens.json", launcher, setup)
    check_us_english(setup / "locales/setup-en.json")
    shared = ROOT / "assets/launcher/fonts"
    fonts = [shared / name for name in ("ArchivoExpanded-ExtraBold.ttf", "ArchivoSemiExpanded-Bold.ttf", "IBMPlexSans-Regular.ttf",
                                        "IBMPlexSans-Medium.ttf", "IBMPlexSans-SemiBold.ttf", "IBMPlexMono-Regular.ttf",
                                        "IBMPlexMono-Medium.ttf", "IBMPlexMono-SemiBold.ttf")]
    missing = [p.name for p in fonts if not p.is_file()]
    if missing:
        raise SystemExit(f"{shared}: the Archivo and IBM Plex faces of Coroq Setup are missing: {', '.join(missing)}")
    resources += [(p, p.name) for p in fonts]
    resources += [(check_tokens(ROOT / "design/tokens.json", setup / "setup.xaml"), "tokens.json")]
    if payload is not None:
        resources += [(Path(payload), "Coroq.Payload.exe"), (Path(payload_json), "Coroq.Payload.json")]
    sources = sorted(setup.glob("*.cs")) + [launcher / "Ui.cs", launcher / "Brand.cs", launcher / "FolderPicker.cs",
                                           launcher / "Theme.cs", launcher / "Icons.cs", launcher / "IconPaths.cs",
                                           launcher / "CopyMetrics.cs", launcher / "Authenticode.cs", launcher / "ProfileFile.cs",
                                           launcher / "SharedUpdateFile.cs", launcher / "InterfaceLanguages.cs",
                                           launcher / "LegacyNames.cs", launcher / "GlassWindow.cs", launcher / "Glass.cs",
                                           launcher / "ScrollFade.cs", launcher / "LoaderMark.cs"]
    assemblies = ["System.Core", "System.Xml", "System.Web.Extensions", "System.Windows.Forms",
                  "WPF/PresentationCore", "WPF/PresentationFramework", "WPF/WindowsBase", "System.Xaml"]
    binding = []
    if payload is not None and os.environ.get("COROQ_TESTER_BUILD") == "1":
        binding = ["/define:COROQ_PC_BIND"]
        sources.append(launcher / "TesterField.cs")
    else:
        locales = work / "locales"
        locales.mkdir(exist_ok=True)
        for i, (path, name) in enumerate(resources):
            if name.startswith("setup-") and name.endswith(".json"):
                words = json.loads(path.read_text(encoding="utf-8-sig"))
                for key in ("failLedger", "failPersonalization"):
                    words.pop(key, None)
                resources[i] = (locales / name, name)
                resources[i][0].write_text(json.dumps(words, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    dest = out / "CoroqSetup.exe"
    target = ["/target:winexe"]
    subprocess.run([framework / "csc.exe", "/nologo", *target, "/platform:x64", "/optimize+", *binding,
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
        parser.error("Coroq Setup is built on Windows")
    print(build(a.out, a.version, a.payload, a.payload_json))
