# Copyright (C) 2026 the Coroq contributors.
# SPDX-License-Identifier: GPL-3.0-or-later

import json
import re
import sys
from pathlib import Path

FORBIDDEN = (("the benchmark tool's name", re.compile("vi" + "rage", re.IGNORECASE)),)
FILES = ("RELEASE_NOTES.md", "changelog.json")
FOLDERS = (("docs", "*.md"), ("docs/skills", "*/*.md"), ("src/launcher/locales", "*.json"), ("src/launcher/menu", "*.json"))
FINAL_VERSION = "0.4.0-rc.1"
CHANGELOG_LANGUAGES = ("en", "fr", "es", "de", "it", "pt-BR", "ru", "pl", "zh-CN")
CURATED_PRESETS = ("Series S", "Series X", "PS5 Pro", "Ultra", "Ultrawide", "Ultrawide Max")
PRESET_DOCS = ("docs/f10-quick.md", "docs/f10-quick.fr.md", "docs/recommendations.md", "docs/recommendations.fr.md")
STALE_PRESET_LINE = re.compile(
    r"FPS first|FPS d['’]abord|RTX 5090|"
    r"^\|\s*\*\*(?:Performance|Balanced|Console|Quality|FPS first|FPS d['’]abord|Équilibré|Qualité)\*\*|"
    r"^## (?:What Balanced sets|Ce que règle Équilibré)$|"
    r"\*\*(?:From Balanced|Depuis Équilibré)|"
    r"(?:preset|préréglage) \*\*Performance\*\*"
)


def display_version(version):
    """Render the canonical semantic version as the display form (0.4.0-alpha.1 -> 0.4.0 Alpha 1)."""
    match = re.fullmatch(r"(\d+\.\d+\.\d+)-alpha\.(\d+)", version)
    if match:
        return f"{match.group(1)} Alpha {match.group(2)}"
    match = re.fullmatch(r"(\d+\.\d+\.\d+)-rc\.(\d+)", version)
    if match:
        return f"{match.group(1)} RC.{match.group(2)}"
    return version


def shipped_texts(root):
    root = Path(root)
    for name in FILES:
        if (root / name).is_file():
            yield root / name
    for folder, pattern in FOLDERS:
        yield from sorted((root / folder).glob(pattern))


CODE_LITERAL = re.compile(r'"(?:[^"\\\n]|\\.)*V[Ii]' + "rage" + r'(?![A-Za-z0-9_])(?:[^"\\\n]|\\.)*"')
DOC_NAME = re.compile(r"V[Ii]" + "rage" + r"(?![A-Za-z0-9_])")
SELF_TESTS = re.compile(r"(Checks|Demo)\.cs$|Checks\.cs$")
CREDIT = ("ProductNames.cs", re.compile(r'\s*internal const string BenchTool = "\w+", BenchToolPage = "https://[^"\s]+";'))


def code_findings(root):
    root = Path(root)
    found = []
    for path in sorted((root / "src/launcher").glob("*.cs")) + [root / "src/main.rs"]:
        if not path.is_file() or SELF_TESTS.search(path.name):
            continue
        for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            doc = path.suffix == ".rs" and line.lstrip().startswith("///")
            if line.lstrip().startswith("//") and not doc:
                continue
            if path.name == CREDIT[0] and CREDIT[1].fullmatch(line):
                continue
            if CODE_LITERAL.search(line) or (doc and DOC_NAME.search(line)):
                found.append(f"{path.relative_to(root).as_posix()}:{number}: the tool's name in a displayed or logged string")
    return found


def preset_findings(root):
    found = []
    root = Path(root)
    for relative in PRESET_DOCS:
        path = root / relative
        if not path.is_file():
            found.append(f"{relative}: the curated preset guide is missing")
            continue
        text = path.read_text(encoding="utf-8")
        for preset in CURATED_PRESETS:
            if f"**{preset}**" not in text:
                found.append(f"{relative}: the curated preset {preset} is missing")
        for number, line in enumerate(text.splitlines(), 1):
            if STALE_PRESET_LINE.search(line):
                found.append(f"{relative}:{number}: stale upstream preset text: {line.strip()[:120]}")
    return found


def version_findings(root):
    found = []
    notes = root / "RELEASE_NOTES.md"
    if notes.is_file():
        first = notes.read_text(encoding="utf-8").splitlines()[:1]
        expected = f"Indica {display_version(FINAL_VERSION)}"
        if first != [f"# {expected}"]:
            found.append(f"RELEASE_NOTES.md:1: the release notes must start with # {expected}")
    changelog = root / "changelog.json"
    if changelog.is_file():
        doc = json.loads(changelog.read_text(encoding="utf-8"))
        releases = doc.get("releases") or []
        if not releases or releases[0].get("version") != FINAL_VERSION:
            found.append(f"changelog.json: the first release must be {FINAL_VERSION}")
        else:
            first = releases[0]
            for section in ("notes", "highlights"):
                languages = first.get(section)
                if not isinstance(languages, dict):
                    found.append(f"changelog.json: {FINAL_VERSION} has no {section}")
                    continue
                missing = [lang for lang in CHANGELOG_LANGUAGES if lang not in languages]
                if missing:
                    found.append(f"changelog.json: {FINAL_VERSION} {section} lacks " + ", ".join(missing))
            if not (first.get("highlights") or {}).get("en", {}).get("title"):
                found.append(f"changelog.json: {FINAL_VERSION} has no English highlights title")
            if len(((first.get("highlights") or {}).get("en", {}) or {}).get("items") or []) < 3:
                found.append(f"changelog.json: {FINAL_VERSION} needs at least three English highlight items")
            known = ((first.get("notes") or {}).get("en", {}) or {}).get("known") or []
            if not known:
                found.append(f"changelog.json: {FINAL_VERSION} needs known-issues disclosure in English")
    return found


def locale_findings(root):
    import importlib.util
    spec = importlib.util.spec_from_file_location("check_locale_parity", Path(__file__).resolve().with_name("check_locale_parity.py"))
    if spec is None or spec.loader is None:
        return ["check_locale_parity.py is missing"]
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    project = Path(root).resolve()
    if (project / "src" / "launcher").is_dir() and (project / "engine").is_dir() is False:
        project = project.parent
    return module.findings(project)


def findings(root):
    found = code_findings(root) + preset_findings(root) + version_findings(root) + locale_findings(root)
    for path in shipped_texts(root):
        for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            for what, pattern in FORBIDDEN:
                if pattern.search(line):
                    found.append(f"{path.relative_to(root).as_posix()}:{number}: {what}")
    return found


def main(argv):
    root = Path(argv[0]) if argv else Path(__file__).resolve().parent.parent
    found = findings(root)
    for line in found:
        print(line)
    print(f"check_shipped_text: {len(found)} finding(s)")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
