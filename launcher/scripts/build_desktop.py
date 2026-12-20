# Copyright (C) 2026 the Coroq contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
import json
import os
import re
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

def check_shapes(tokens, *folders):
    data = json.loads(tokens.read_text(encoding="utf-8"))
    shape = data["shape"]
    scale = {k: v for k, v in shape["scale"].items() if k != "since"}
    roles = {k: v for k, v in shape["role"].items() if k != "since"}
    for role, step in roles.items():
        if step not in scale:
            raise SystemExit(f"design/tokens.json: shape.role.{role} names {step}, not a step of shape.scale")
    allowed = {0.0, *(float(v) for v in scale.values())}
    number = re.compile(r"^-?\d+(?:\.\d+)?$")
    owners = {"Theme.cs", "Glass.cs"}
    raw = re.compile(r"DrawRoundedRectangle|new\s+Rectangle\s*\{[^}]*Radius[XY]|<Rectangle\b[^>]*Radius[XY]|RectangleGeometry\s*\{[^}]*Radius[XY]")
    named = re.compile(r"(?:Theme\.(?:Round|Radius|Plate)\(\s*\"|\{\{r:|Kit\.Role\"\s+Value=\"|new\s+(?:Plate|Glass)\s*\{[^}]*?\bRole\s*=\s*\"|<k:(?:Plate|Glass)\b[^>]*?\bRole=\")([A-Za-z]+)")
    def literal_ok(text):
        return all(number.match(part.strip()) and float(part.strip()) in allowed for part in text.split(","))
    def arguments(code, start):
        depth, at, parts, begin = 0, start, [], start
        while at < len(code):
            c = code[at]
            if c in "([{":
                depth += 1
            elif c in ")]}":
                if depth == 0:
                    parts.append(code[begin:at])
                    return parts
                depth -= 1
            elif c == "," and depth == 0:
                parts.append(code[begin:at])
                begin = at + 1
            at += 1
        return parts
    for folder in folders:
        for path in sorted([*folder.glob("*.cs"), *folder.glob("*.xaml")]):
            code = "\n".join("" if line.lstrip().startswith("//") else line for line in path.read_text(encoding="utf-8").splitlines())
            def fail(at, what):
                line = code.count("\n", 0, at) + 1
                raise SystemExit(f"{path.name}:{line}: {what}; radii come from the scale of design/tokens.json (shape.scale, shape.role)")
            for found in named.finditer(code):
                if found.group(1) not in roles:
                    fail(found.start(), f"the radius role \"{found.group(1)}\" is not in shape.role")
            for found in re.finditer(r"CornerRadius\s*=\s*\"([^\"]*)\"", code):
                value = found.group(1)
                if (value.startswith("{") and not value.startswith("{{")) or re.fullmatch(r"\{\{r:[A-Za-z]+\}\}", value) or literal_ok(value):
                    continue
                fail(found.start(), f"CornerRadius=\"{value}\"")
            if path.name in owners:
                continue
            for found in re.finditer(r"new\s+CornerRadius\s*\(", code):
                text = ",".join(arguments(code, found.end()))
                if not literal_ok(text):
                    fail(found.start(), f"new CornerRadius({text[:40]})")
            for found in re.finditer(r"\bCornerRadius\s*=\s*(?!\")", code):
                if not re.match(r"Theme\.Round\w*\(|new\s+CornerRadius\(", code[found.end():]):
                    fail(found.start(), f"CornerRadius = {code[found.end():found.end() + 40]}")
            for found in re.finditer(r"new\s+RectangleGeometry\s*\(", code):
                if len(arguments(code, found.end())) > 1:
                    fail(found.start(), "a RectangleGeometry with radii")
            found = raw.search(code)
            if found:
                fail(found.start(), f"a rounded rectangle drawn outside Theme.cs and Glass.cs ({found.group(0)[:40]})")


def check_us_english(*files):
    british = re.compile(r"\b(licences?|colours?|behaviours?|favour\w*|honour\w*|neighbour\w*|centr(?:es?|ed|ing)|metres?|litres?|theatres?"
                         r"|fibres?|cancell(?:ed|ing)|travell(?:ed|ing)|labell(?:ed|ing)|modell(?:ed|ing)|signall(?:ed|ing)|grey(?:ed|s)?"
                         r"|catalogue|dialogue|programme|artefacts?|analys(?:e|ed|es|ing)|[a-z]+is(?:e|ed|es|ing|ation|ations))\b", re.I)
    us_ise = {"advise", "advertise", "anise", "arise", "bruise", "chastise", "comprise", "compromise", "concise", "cruise", "demise",
              "despise", "devise", "disguise", "enterprise", "excise", "exercise", "expertise", "franchise", "guise", "improvise",
              "merchandise", "noise", "paradise", "poise", "praise", "precise", "premise", "promise", "raise", "revise", "rise",
              "supervise", "surmise", "surprise", "televise", "wise", "otherwise", "likewise", "clockwise"}
    def base(word):
        return re.sub(r"(ation|ations|ing|ed|es|e)$", "e", word.lower())
    for path in files:
        def walk(node, key=""):
            if isinstance(node, dict):
                for k, v in node.items():
                    walk(v, k)
            elif isinstance(node, list):
                for v in node:
                    walk(v, key)
            elif isinstance(node, str):
                for found in british.finditer(node):
                    word = found.group(0)
                    if word.lower() in us_ise or base(word) in us_ise:
                        continue
                    raise SystemExit(f"{Path(path).name}: {key}: \"{word}\" is a British spelling; the English texts use US spelling")
        walk(json.loads(Path(path).read_text(encoding="utf-8")))


def check_tokens(tokens, *templates):
    data = json.loads(tokens.read_text(encoding="utf-8"))
    if data.get("format") not in ("coroq-design-tokens", "coroq-design-tokens", "kelvaroq-design-tokens"):
        raise SystemExit(str(tokens) + ": not a coroq-design-tokens file")
    for template in templates:
        for path in sorted(set(re.findall(r"\{\{(?:ms:)?([A-Za-z0-9.]+)\}\}", template.read_text(encoding="utf-8")))):
            node = data
            for part in path.split("."):
                if not isinstance(node, dict) or part not in node:
                    raise SystemExit(template.name + ": {{" + path + "}} is not in design/tokens.json")
                node = node[part]
    return tokens


def check_texts(files):
    for path in files:
        for key, value in json.loads(path.read_text(encoding="utf-8")).items():
            if not isinstance(value, str):
                raise SystemExit(f"{path.name}: {key} is not a string")
            if re.search(r"[\x00-\x09\x0b-\x1f]", value):
                raise SystemExit(f"{path.name}: {key} holds a control character")


def csc(framework, rsp, args):
    lines = [subprocess.list2cmdline([str(a)]) for a in args]
    text = "\n".join(lines) + "\n"
    rsp.write_bytes(text.encode("ascii") if text.isascii() else text.encode("utf-8-sig"))
    subprocess.run([framework / "csc.exe", "@" + str(rsp)], check=True)


def build(out, version):
    src = Path(__file__).resolve().parents[1] / "src/launcher"
    framework = Path(os.environ["WINDIR"]) / "Microsoft.NET/Framework64/v4.0.30319"
    sdk = Path(os.environ["ProgramFiles(x86)"]) / "Windows Kits/10/bin"
    compilers = sorted(sdk.glob("10.*/x64/rc.exe"), key=lambda p: tuple(map(int, p.parents[1].name.split("."))))
    rc = shutil.which("rc.exe") or compilers[-1]
    core, _, pre = version.partition("-test.")
    numeric = core + "." + (pre if pre else "0")
    nums = ",".join(numeric.split("."))
    manifest = out / "app.manifest"
    manifest.write_text((src / "app.manifest").read_text().replace("@VERSION@.0", numeric), encoding="utf-8")
    icon = src.parents[1] / "assets/launcher/coroq.ico"
    native = out / "native.manifest"
    shutil.copyfile(src / "native.manifest", native)
    for name in ("launcher", "cli"):
        resource = (src / (name + ".rc")).read_text().replace("@NUMS@", nums).replace("@VERSION@", version)
        resource = resource.replace("@ICON@", str(icon).replace("\\", "\\\\")).replace("@MANIFEST@", str(native).replace("\\", "\\\\"))
        (out / (name + ".rc")).write_text(resource, encoding="ascii")
        subprocess.run([rc, "/nologo", "/fo", out / (name + ".res"), out / (name + ".rc")], check=True)
    dest = out.parents[2] / "coroq-desktop.exe"
    assemblies = ["System.Core", "System.Numerics", "System.Xml.Linq", "System.Web.Extensions", "System.IO.Compression",
                  "System.Windows.Forms", "WPF/PresentationCore", "WPF/PresentationFramework", "WPF/WindowsBase", "System.Xaml", "System.Management",
                  "System.Security", "System.Net.Http"]
    attrs = out / "version.cs"
    attrs.write_text('[assembly:System.Runtime.Versioning.TargetFramework(".NETFramework,Version=v4.8")]\n'
                     '[assembly:System.Reflection.AssemblyVersion("' + numeric + '")]\n'
                     '[assembly:System.Reflection.AssemblyInformationalVersion("' + version + '")]\n'
                     '[assembly:System.Reflection.AssemblyCompany("Coroq")]\n'
                     '[assembly:System.Reflection.AssemblyProduct("Coroq")]\n', encoding="ascii")
    codes = ("en", "fr", "es", "de", "it", "pt-BR", "ru", "pl", "zh-CN")
    locales = [src / "locales" / (code + ".json") for code in codes]
    locales += [src / "menu" / ("menu-" + code + ".json") for code in codes]
    locales += [src / "locales" / ("ux-" + code + ".json") for code in codes]
    locales += [src / "locales" / ("agents-" + code + ".json") for code in codes]
    locales += [src / "locales" / ("tools-" + code + ".json") for code in codes]
    art = src.parents[1] / "assets/launcher"
    check_texts(locales)
    resources = locales + [src / "controls.xaml", art / "coroq.ico"]
    fxc = shutil.which("fxc.exe") or sorted(sdk.glob("10.*/x64/fxc.exe"), key=lambda p: tuple(map(int, p.parents[1].name.split("."))))[-1]
    shader = out / "glass.ps"
    subprocess.run([fxc, "/nologo", "/T", "ps_2_0", "/E", "main", "/O3", "/Fo", shader, src / "glass.fx"], check=True, stdout=subprocess.DEVNULL)
    resources.append(shader)
    resources += sorted((art / "fonts").glob("*.ttf"))
    resources.append(src / "brand-marks.json")
    resources.append(src / "contract" / "graphics-contract.json")
    resources.append(src / "contract" / "error-codes.json")
    resources.append(src / "contract" / "vram-model.json")
    resources.append(src / "menu" / "regeneration.json")
    resources += sorted((src / "testdata").glob("case-*"))
    tokens = check_tokens(src.parents[1] / "design/tokens.json", src / "controls.xaml")
    check_shapes(src.parents[1] / "design/tokens.json", src)
    check_us_english(src / "locales/en.json", src / "locales/ux-en.json", src / "locales/agents-en.json", src / "locales/tools-en.json", src / "menu/menu-en.json",
                     src.parent / "setup/locales/setup-en.json")
    resources.append(tokens)
    sources = [*src.parent.rglob("*.rs"), *src.glob("*.cs")]
    switches = {key for path in sources for key in re.findall(
        rb"\bCOROQ_[A-Z][A-Z0-9_]+\b", path.read_bytes()
    ) if not any(word in key for word in (b"TOKEN", b"PASSWORD", b"SECRET", b"TEST_KEY"))}
    catalog = out / "diagnostic-switches.txt"
    catalog.write_bytes(b"\n".join(sorted(switches)))
    resources.append(catalog)
    tester, tester_sources = [], []
    if os.environ.get("COROQ_TESTER_BUILD") == "1":
        build_key = os.environ.get("COROQ_BUILD_PUBLIC", "")
        if not re.fullmatch("[0-9a-f]{3968}", build_key) or any(
                not any(bytes.fromhex(build_key[a:b])) for a, b in ((0, 64), (64, 3968))):
            raise SystemExit("A dedicated tester-build key is required")
        secrets = out / "tester-secrets.cs"
        secrets.write_text("namespace Coroq { internal static class TesterSecrets { internal const string BuildKey = "
                           + json.dumps(build_key) + "; } }\n", encoding="ascii")
        tester, tester_sources = ["/define:TESTER;COROQ_PC_BIND"], [secrets]
    symbols = os.environ.get("COROQ_RELEASE_PDB") == "1"
    debug = ["/debug:pdbonly"] if symbols else []
    csc(framework, out / "coroq-desktop.rsp",
        ["/nologo", "/target:winexe", "/platform:x64", "/optimize+", *debug, *tester,
         "/utf8output", "/codepage:65001", "/win32manifest:" + str(manifest), "/win32icon:" + str(icon),
         "/out:" + str(out / dest.name), *["/reference:" + str(framework / (a + ".dll")) for a in assemblies],
         *["/resource:" + str(p) + "," + p.name for p in resources],
         attrs, *tester_sources, *sorted(src.glob("*.cs"))])
    tool = out / "coroq-nvprofile.exe"
    csc(framework, out / "coroq-nvprofile.rsp",
        ["/nologo", "/target:exe", "/platform:x64", "/optimize+", *debug,
         "/utf8output", "/codepage:65001", "/win32manifest:" + str(native), "/win32icon:" + str(icon), "/out:" + str(tool),
         "/reference:" + str(framework / "System.Core.dll"),
         attrs, src / "NvProfile.cs", src.parent / "nvprofile" / "Program.cs"])
    for image in (out / dest.name, tool):
        if symbols:
            pdb = image.with_suffix(".pdb")
            data = image.read_bytes()
            path = str(pdb.resolve()).encode("utf-8") + b"\0"
            offset = data.lower().find(path.lower())
            if offset < 24 or data[offset-24:offset-20] != b"RSDS":
                raise ValueError(f"unexpected CodeView path in {image.name}")
            data = data[:offset] + pdb.name.encode("ascii").ljust(len(path), b"\0") + data[offset+len(path):]
            image.write_bytes(data)
            shutil.copyfile(pdb, dest.with_name(pdb.name))
        shutil.copyfile(image, dest.with_name(image.name))

if __name__ == "__main__":
    build(Path(sys.argv[1]), sys.argv[2])
