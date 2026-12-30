# Copyright (C) 2026 the Coroq contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

ACHIEVEMENT_SOUND_ENV = "INDICA_ACHIEVEMENT_SOUND_PATH"
ACHIEVEMENT_SOUND_SIZE = 20826
ACHIEVEMENT_SOUND_SHA256 = "fc91ac82495869b191e70a3bf555f7f5b44ef63704da0bae4106414bb1f40bae"
ACHIEVEMENT_SOUND_RESOURCE = "indica-achievement-unlock.mp3"


def achievement_sound():
    """The exact user-supplied private MP3 compiled into the launcher resource."""
    raw = os.environ.get(ACHIEVEMENT_SOUND_ENV)
    if not raw:
        raise SystemExit(f"{ACHIEVEMENT_SOUND_ENV} must name the supplied 20,826-byte achievement sound MP3")
    path = Path(raw)
    if not path.is_file():
        raise SystemExit(f"{ACHIEVEMENT_SOUND_ENV} is not a file: {path}")
    data = path.read_bytes()
    digest = hashlib.sha256(data).hexdigest()
    if len(data) != ACHIEVEMENT_SOUND_SIZE or digest != ACHIEVEMENT_SOUND_SHA256:
        raise SystemExit(
            f"{ACHIEVEMENT_SOUND_ENV} is not the supplied achievement sound "
            f"({len(data)} bytes, SHA-256 {digest})"
        )
    return path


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
              "supervise", "surmise", "surprise", "televise", "wise", "otherwise", "likewise", "clockwise",
              "vise"}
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
    if data.get("format") != "coroq-design-tokens":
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


SOURCES = Path(__file__).resolve().parents[1] / "src/launcher"
PROGRAM = {"ReadyChecks.cs", "ShellChecks.cs"}


def split_sources(src):
    code = sorted(src.glob("*.cs"))
    tests = [path for path in code if path.name == "ShellSelfTest.cs" or "Checks" in path.stem and path.name not in PROGRAM]
    return [path for path in code if path not in tests], tests, sorted((src / "testdata").glob("case-*"))


def metadata(image):
    data = image.read_bytes()
    root = data.index(b"BSJB\x01\x00\x01\x00")
    number = lambda at, size: int.from_bytes(data[at:at + size], "little")
    at = root + 16 + number(root + 12, 4)
    streams, count, at = {}, number(at + 2, 2), at + 4
    for _ in range(count):
        end = data.index(b"\0", at + 8)
        start = root + number(at, 4)
        streams[data[at + 8:end].decode("ascii")] = data[start:start + number(at + 4, 4)]
        at = end + 4 - (end - root) % 4
    texts, heap, at = set(), streams["#US"], 1
    while at < len(heap):
        width, mask = (1, 0x7F) if heap[at] < 0x80 else (2, 0x3FFF) if heap[at] < 0xC0 else (4, 0x1FFFFFFF)
        size = int.from_bytes(heap[at:at + width], "big") & mask
        texts.add(heap[at + width:at + width + max(size - 1, 0)].decode("utf-16-le", "replace"))
        at += width + size
    return streams["#Strings"].decode("utf-8").split("\0"), texts


def literals(sources):
    escapes = {"n": "\n", "r": "\r", "t": "\t", "0": "\0", "a": "\a", "b": "\b", "f": "\f", "v": "\v"}
    found = set()
    for code in sources:
        for verbatim, plain in re.findall(r"""'(?:[^'\\\n]|\\.[^'\n]*)'|@"((?:[^"]|"")*)"|"((?:[^"\\\n]|\\.)*)\"""", code):
            found.add(verbatim.replace('""', '"') if verbatim else re.sub(
                r"\\(?:u([0-9A-Fa-f]{4})|x([0-9A-Fa-f]{1,4})|(.))", lambda m: chr(int(m[1] or m[2], 16)) if m[1] or m[2] else escapes.get(m[3], m[3]), plain))
    return found


def check_shipped(image, src=SOURCES):
    program, tests, data = split_sources(src)
    ours, theirs = ([path.read_text(encoding="utf-8-sig") for path in paths] for paths in (program, tests))
    for path, code in zip(program, ours):
        own = re.search(r"\b(?:static (?:async )?void|class) (\w+Checks)\b", code)
        if own and path.name not in PROGRAM:
            raise SystemExit(f"{path.name}: {own[1]} is a self-test: put it in {own[1]}.cs, which the program players get leaves out")
    names, texts = metadata(image)
    declared = re.compile(r"^\s*(?:(?:internal|private|public|protected|static|sealed|partial|async|override|readonly|const|event)\s+)+(?:[\w<>\[\],.?]+\s+)+?(\w+)\s*(?:<\w+>\s*)?[({=;,]", re.M)
    known = {word for code in ours for word in re.findall(r"\w+", code)}
    left = {name for code in theirs for name in declared.findall(code) if "Check" in name} - known
    found = sorted({path.name for path in data} & set(names)) + sorted(left & set(re.findall(r"\w+", " ".join(names))))
    parts = {text for text in literals(ours) if len(text) > 1 or text and not text.isalnum()}
    longest = max(map(len, parts))
    def joined(text):
        ends = {0}
        for at in range(len(text)):
            if at in ends:
                ends.update(end for end in range(at + 1, min(len(text), at + longest) + 1) if text[at:end] in parts)
        return len(text) in ends
    found += sorted(repr(text[:60]) for text in texts & literals(theirs) - parts if len(text) > 7 and not joined(text))
    if found:
        raise SystemExit(f"{image.name}: the shipped program holds {len(found)} names or texts of its self-tests: " + ", ".join(found[:12]))
    print(f"{image.name}: {len(names)} names, {len(texts)} texts, none of the self-tests ({len(left)} names)")


def build(out, version, local_bench=False):
    version, display, numeric = version_parts(version)
    src = SOURCES
    program, tests, data = split_sources(src)
    framework = Path(os.environ["WINDIR"]) / "Microsoft.NET/Framework64/v4.0.30319"
    sdk = Path(os.environ["ProgramFiles(x86)"]) / "Windows Kits/10/bin"
    compilers = sorted(sdk.glob("10.*/x64/rc.exe"), key=lambda p: tuple(map(int, p.parents[1].name.split("."))))
    rc = shutil.which("rc.exe") or compilers[-1]
    nums = ",".join(numeric.split("."))
    manifest = out / "app.manifest"
    manifest.write_text((src / "app.manifest").read_text().replace("@VERSION@.0", numeric), encoding="utf-8")
    art = src.parents[1] / "assets/launcher"
    icon = art / ("indica.ico" if (art / "indica.ico").exists() else "coroq.ico")
    native = out / "native.manifest"
    shutil.copyfile(src / "native.manifest", native)
    for name in ("launcher", "cli"):
        resource = (src / (name + ".rc")).read_text().replace("@NUMS@", nums).replace("@VERSION@", display)
        resource = resource.replace("@ICON@", str(icon).replace("\\", "\\\\")).replace("@MANIFEST@", str(native).replace("\\", "\\\\"))
        (out / (name + ".rc")).write_text(resource, encoding="ascii")
        subprocess.run([rc, "/nologo", "/fo", out / (name + ".res"), out / (name + ".rc")], check=True)
    dest = out.parents[2]
    assemblies = ["System.Core", "System.Numerics", "System.Xml.Linq", "System.Web.Extensions", "System.IO.Compression",
                  "System.Drawing", "System.Windows.Forms", "WPF/PresentationCore", "WPF/PresentationFramework", "WPF/WindowsBase", "WPF/UIAutomationProvider",
                  "WPF/UIAutomationTypes", "System.Xaml", "System.Management", "System.Security", "System.Net.Http"]
    attrs = out / "version.cs"
    attrs.write_text('[assembly:System.Runtime.Versioning.TargetFramework(".NETFramework,Version=v4.8")]\n'
                     '[assembly:System.Reflection.AssemblyVersion("' + numeric + '")]\n'
                     '[assembly:System.Reflection.AssemblyFileVersion("' + numeric + '")]\n'
                     '[assembly:System.Reflection.AssemblyInformationalVersion("' + version + '")]\n'
                     '[assembly:System.Reflection.AssemblyCompany("Indica contributors")]\n'
                     '[assembly:System.Reflection.AssemblyProduct("Indica")]\n', encoding="ascii")
    codes = ("en", "fr", "es", "de", "it", "pt-BR", "ru", "pl", "zh-CN")
    locales = [src / "locales" / (code + ".json") for code in codes]
    locales += [src / "menu" / ("menu-" + code + ".json") for code in codes]
    locales += [src / "locales" / ("ux-" + code + ".json") for code in codes]
    locales += [src / "locales" / ("agents-" + code + ".json") for code in codes]
    locales += [src / "locales" / ("tools-" + code + ".json") for code in codes]
    check_texts(locales)
    game_icon = art / "game.ico"
    if not game_icon.is_file():
        raise SystemExit(f"{game_icon}: the game shortcut icon is missing (run scripts/make_game_icon.py)")
    sound = achievement_sound()
    resources = locales + [src / "controls.xaml", icon, game_icon, sound]
    brand = src.parents[1] / "assets/brand"
    for lockup in ("indica-lockup-dark.svg", "indica-lockup-light.svg"):
        if (brand / lockup).is_file():
            resources.append(brand / lockup)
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
    tokens = check_tokens(src.parents[1] / "design/tokens.json", src / "controls.xaml")
    check_shapes(src.parents[1] / "design/tokens.json", src)
    check_us_english(src / "locales/en.json", src / "locales/ux-en.json", src / "locales/agents-en.json", src / "locales/tools-en.json", src / "menu/menu-en.json",
                     src.parent / "setup/locales/setup-en.json")
    resources.append(tokens)
    sources = [*src.parent.rglob("*.rs"), *src.glob("*.cs")]
    switches = {key for path in sources for key in re.findall(
        rb"\bCOROQ_[A-Z][A-Z0-9_]+\b", path.read_bytes()
    ) if not any(word in key for word in (b"TOKEN", b"PASSWORD", b"SECRET"))}
    catalog = out / "diagnostic-switches.txt"
    catalog.write_bytes(b"\n".join(sorted(switches)))
    resources.append(catalog)
    symbols = os.environ.get("COROQ_RELEASE_PDB") == "1"
    debug = ["/debug:pdbonly"] if symbols else []
    def desktop(name, code, files, *quiet, entry_target=("/target:winexe",)):
        def resource_name(path):
            try:
                same = os.path.normcase(str(path.resolve())) == os.path.normcase(str(sound.resolve()))
            except OSError:
                same = False
            return ACHIEVEMENT_SOUND_RESOURCE if same else path.name

        csc(framework, out / (name + ".rsp"),
            ["/nologo", *entry_target, "/platform:x64", "/optimize+", *debug, *quiet,
             "/utf8output", "/codepage:65001", "/win32manifest:" + str(manifest), "/win32icon:" + str(icon),
             "/out:" + str(out / (name + ".exe")), *["/reference:" + str(framework / (a + ".dll")) for a in assemblies],
             *["/resource:" + str(p) + "," + resource_name(p) for p in files], attrs, *code])
        return out / (name + ".exe")
    if local_bench:
        bench_exe = desktop("coroq-desktop", sorted(program + tests), resources + data,
                            "/define:COROQ_DESKTOP_TESTS",
                            entry_target=("/target:exe", "/define:LOCAL_BENCH", "/main:Coroq.LocalBenchmark"))
        bench = dest / "bench-local"
        bench.mkdir(exist_ok=True)
        shutil.copyfile(bench_exe, bench / bench_exe.name)
        return
    shipped = desktop("coroq-desktop", program, resources, "/nowarn:0649")
    check_shipped(shipped)
    tested = desktop("coroq-desktop-tests", sorted(program + tests), resources + data, "/define:COROQ_DESKTOP_TESTS")
    tool = out / "coroq-nvprofile.exe"
    csc(framework, out / "coroq-nvprofile.rsp",
        ["/nologo", "/target:exe", "/platform:x64", "/optimize+", *debug,
         "/utf8output", "/codepage:65001", "/win32manifest:" + str(native), "/win32icon:" + str(icon), "/out:" + str(tool),
         "/reference:" + str(framework / "System.Core.dll"),
         attrs, src / "NvProfile.cs", src.parent / "nvprofile" / "Program.cs"])
    for image in (shipped, tested, tool):
        if symbols:
            pdb = image.with_suffix(".pdb")
            data = image.read_bytes()
            path = str(pdb.resolve()).encode("utf-8") + b"\0"
            offset = data.lower().find(path.lower())
            if offset < 24 or data[offset-24:offset-20] != b"RSDS":
                raise ValueError(f"unexpected CodeView path in {image.name}")
            data = data[:offset] + pdb.name.encode("ascii").ljust(len(path), b"\0") + data[offset+len(path):]
            image.write_bytes(data)
            shutil.copyfile(pdb, dest / pdb.name)
        shutil.copyfile(image, dest / image.name)

if __name__ == "__main__":
    if len(sys.argv) >= 3 and sys.argv[1] == "--check":
        check_shipped(Path(sys.argv[2]))
    else:
        if len(sys.argv) < 3 or sys.argv[3:] not in ([], ["--local-bench"]):
            raise SystemExit("expected OUT VERSION [--local-bench] or --check IMAGE")
        build(Path(sys.argv[1]), sys.argv[2], sys.argv[3:] == ["--local-bench"])
