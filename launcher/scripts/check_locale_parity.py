#!/usr/bin/env python3
# Copyright (C) 2026 the Coroq contributors and Indica contributors.
# SPDX-License-Identifier: GPL-3.0-or-later
"""Check the nine Classic Indica locale groups for parity and stale names.

Groups checked (all nine Classic languages: en, fr, es, de, it, pt-BR, ru, pl,
zh-CN; no other language is expected or added):

  engine   engine/crates/coroq-hle/src/settings/locales/<lang>.json
  menu     launcher/src/launcher/menu/menu-<lang>.json
  general  launcher/src/launcher/locales/<lang>.json
  agents   launcher/src/launcher/locales/agents-<lang>.json
  tools    launcher/src/launcher/locales/tools-<lang>.json
  ux       launcher/src/launcher/locales/ux-<lang>.json
  setup    launcher/src/setup/locales/setup-<lang>.json

For every group this verifies valid UTF-8 JSON objects, exact key parity
against the English source, matching {0}/{1}-style placeholder sets per key,
no stale visible Coroq Flow / CandyMovement / VISE strings, and that the F10
achievement keys are present and translated in every language.

It also checks the engine's IndicaFX texts (`settings/candyfx.json`) against
the launcher menu copies and checks `candyfx.*` / `menu.sw.*` locale keys
against the removed stale-key lists and, when the source tree is present,
against the rows in `candyfx.rs` and the switches/contract keys so orphaned
locale keys are reported.
"""
from __future__ import annotations

import json
import re
import sys
from pathlib import Path

LANGUAGES = ("en", "fr", "es", "de", "it", "pt-BR", "ru", "pl", "zh-CN")
STALE = (
    ("Coroq Flow", re.compile(r"Coroq Flow", re.IGNORECASE)),
    ("CandyMovement", re.compile(r"CandyMovement", re.IGNORECASE)),
    ("VISE", re.compile(r"\bVISE\b")),
)
PLACEHOLDER = re.compile(r"\{[0-9]+\}")
STALE_CANDYFX_KEYS = frozenset({
    "candyfx.water", "candyfx.water.help",
    "candyfx.glass", "candyfx.glass.help",
    "candyfx.paint", "candyfx.paint.help",
    "candyfx.paint_rough", "candyfx.paint_rough.help",
})
STALE_SWITCH_KEYS = frozenset({"menu.sw.rr_hit_water", "menu.sw.rr_hit_water.help"})
GENERIC_SWITCH_KEYS = frozenset({"auto", "mb"})
CANDYFX_STRUCTURAL_KEYS = frozenset({
    "menu.tab.candyfx", "candyfx.heading", "candyfx.no_room", "candyfx.unread",
})
STALE_GLASS_LABELS = frozenset({
    "Reflections and shadows", "Reflets et ombres", "Reflejos y sombras",
    "Spiegelungen und Schatten", "Riflessi e ombre", "Reflexos e sombras",
    "Отражения и тени", "Odbicia i cienie", "反射与阴影",
})
STALE_LAYOUT_KEYS = frozenset({"menu.keys.layout.pc", "menu.keys.layout.pc.help"})
GENERAL_REQUIRED_KEYS = (
    "adviceGameBuildMissing", "adviceWindows", "adviceWindows11",
    "crashOpenWindowsSettings", "crashRuleNvidiaBackground", "mfgNative2x",
    "os_gpu_upload_heap", "os_heap_from_address", "os_placeholder_memory",
    "warmupCrashedTwice", "windows11Missing", "xefgNoMfgModel", "xefgTryRoute",
)
NO_TRAILING_STOP_KEYS = ("achSettingsNoticesHint", "aboutCreditCoroqText", "aboutCreditCandyText")

ENGINE_ACHIEVEMENT_KEYS = (
    "notice.achievementUnlocked",
    "notice.achievementUnlockedNoName",
    "menu.tab.achievements",
    "menu.ach.localNote",
    "menu.ach.summary",
    "menu.ach.filter.all",
    "menu.ach.filter.inProgress",
    "menu.ach.filter.unlocked",
    "menu.ach.filter.locked",
    "menu.ach.filterName",
    "menu.ach.status.inProgress",
    "menu.ach.status.unlocked",
    "menu.ach.status.locked",
    "menu.ach.percent",
    "menu.ach.unlockedOn",
    "menu.ach.dateUnknown",
    "menu.ach.hiddenTitle",
    "menu.ach.hiddenDescription",
    "menu.ach.dataWarning",
    "menu.ach.noProgress",
    "menu.ach.filterEmpty",
    "menu.ach.loading",
    "menu.ach.unavailable",
    "menu.ach.invalid",
    "menu.ach.trophy",
    "menu.ach.trophyProgress",
    "menu.ach.profile",
    "menu.ach.defaultProfile",
    "menu.ach.progressName",
)
LAUNCHER_ACHIEVEMENT_KEYS = (
    "achTitle",
    "achLocalNote",
    "achSummary",
    "achEmptyTitle",
    "achEmptyBody",
    "achNoProgressNote",
    "achFilterAll",
    "achFilterInProgress",
    "achFilterCompleted",
    "achFilterLocked",
    "achFilterCount",
    "achFilterEmpty",
    "achFilterName",
    "achStatusInProgress",
    "achStatusCompleted",
    "achStatusLocked",
    "achPercent",
    "achUnlockedOn",
    "achDateUnknown",
    "achHiddenTitle",
    "achHiddenDescription",
    "achDataWarning",
    "achItemAutomation",
    "achProgressName",
    "achSettingsTitle",
    "achSettingsHint",
    "achSettingsNotices",
    "achSettingsNoticesHint",
)


def locale_root(root: Path) -> Path:
    root = Path(root).resolve()
    if (root / "engine").is_dir() or (root / "launcher").is_dir():
        return root
    if (root.parent / "engine").is_dir():
        return root.parent
    raise SystemExit(f"{root}: neither a Classic repository root nor a launcher folder")


def group_paths(root: Path):
    return {
        "engine": (root / "engine/crates/coroq-hle/src/settings/locales", "{lang}.json"),
        "menu": (root / "launcher/src/launcher/menu", "menu-{lang}.json"),
        "general": (root / "launcher/src/launcher/locales", "{lang}.json"),
        "agents": (root / "launcher/src/launcher/locales", "agents-{lang}.json"),
        "tools": (root / "launcher/src/launcher/locales", "tools-{lang}.json"),
        "ux": (root / "launcher/src/launcher/locales", "ux-{lang}.json"),
        "setup": (root / "launcher/src/setup/locales", "setup-{lang}.json"),
    }


def load_locale(path: Path, findings: list[str], label: str):
    if not path.is_file():
        findings.append(f"{label}: missing locale file")
        return None
    try:
        raw = path.read_bytes()
        text = raw.decode("utf-8")
    except UnicodeDecodeError as exc:
        findings.append(f"{label}: not valid UTF-8 ({exc})")
        return None
    try:
        doc = json.loads(text)
    except json.JSONDecodeError as exc:
        findings.append(f"{label}: not valid JSON ({exc})")
        return None
    if not isinstance(doc, dict):
        findings.append(f"{label}: top-level value is not an object")
        return None
    bad = [k for k, v in doc.items() if not isinstance(k, str) or not isinstance(v, str)]
    if bad:
        findings.append(f"{label}: {len(bad)} non-string key/value entries")
        return None
    for term, pattern in STALE:
        for key, value in doc.items():
            if pattern.search(key) or pattern.search(value):
                where = f"key {key!r}" if pattern.search(key) else f"value of {key!r}"
                findings.append(f"{label}: stale visible name {term!r} in {where}")
    return doc


def allowed_candyfx_keys(root: Path):
    """Keys the engine's candyfx.rs currently declares (None when source absent)."""
    path = root / "engine/crates/coroq-hle/src/candyfx.rs"
    if not path.is_file():
        return None
    text = path.read_text(encoding="utf-8")
    allowed = set(CANDYFX_STRUCTURAL_KEYS)
    rows = re.search(r"const\s+ROWS\b[^=]*=\s*\[(.*?)\n\];", text, re.S)
    if not rows:
        return None
    if any(old in rows.group(1) for old in ("candyfx.water", "candyfx.glass", "candyfx.paint", "candyfx.paint_rough")):
        return None  # older source layout: rely on the explicit stale-key list
    for row_id in re.findall(r'"(candyfx\.[a-z0-9_]+)"', rows.group(1)):
        allowed.add(row_id)
        allowed.add(row_id + ".help")
    part = re.search(r"enum\s+Part\s*\{(.*?)\}", text, re.S)
    if part:
        body = re.sub(r"//.*", "", part.group(1))
        for variant in re.findall(r"\b([A-Z][A-Za-z0-9_]*)\b", body):
            if variant == "Main":
                continue
            part_key = "candyfx.part." + variant.lower()
            allowed.add(part_key)
            allowed.add(part_key + ".help")
    return allowed


def allowed_switch_keys(root: Path):
    """Switch/contract keys the engine currently declares (None when source absent)."""
    switches = root / "engine/crates/coroq-hle/src/settings/switches.rs"
    contract = root / "engine/crates/coroq-hle/src/settings/graphics_contract.json"
    found_source = False
    allowed = set(GENERIC_SWITCH_KEYS)
    if switches.is_file():
        found_source = True
        text = switches.read_text(encoding="utf-8")
        consts = dict(re.findall(
            r'const\s+([A-Z_][A-Z0-9_]*)\s*:\s*&(?:\'static\s+)?str\s*=\s*"([^"]+)"\s*;', text
        ))
        allowed.update(re.findall(r'(?:opt_in|kept_on)\(\s*"([^"]+)"', text))
        allowed.update(re.findall(r'key:\s*"([^"]+)"', text))
        for name in re.findall(r"key:\s*([A-Z_][A-Z0-9_]*)", text):
            if name in consts:
                allowed.add(consts[name])
    integrated = False
    if contract.is_file():
        found_source = True
        try:
            doc = json.loads(contract.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError, UnicodeDecodeError):
            doc = None
        keys = doc.get("keys") if isinstance(doc, dict) else None
        if isinstance(keys, dict):
            allowed.update(keys)
            integrated = "middle_image" in keys  # current contract keys present
    if not found_source or not integrated:
        return None  # pre-integration tree: use explicit stale lists only
    return allowed


def key_policy_findings(label: str, doc: dict, findings: list[str], allowed_candy, allowed_switch):
    for key in doc:
        if key in STALE_CANDYFX_KEYS:
            findings.append(f"{label}: stale IndicaFX key {key!r}")
            continue
        if key in STALE_SWITCH_KEYS:
            findings.append(f"{label}: stale removed switch key {key!r}")
            continue
        if key in STALE_LAYOUT_KEYS:
            findings.append(f"{label}: stale removed key-layout key {key!r}")
            continue
        if key.startswith("candyfx.") and allowed_candy is not None and key not in allowed_candy:
            findings.append(f"{label}: orphaned IndicaFX key {key!r} (not declared in candyfx.rs)")
            continue
        if key.startswith("menu.sw.") and allowed_switch is not None:
            base = key[len("menu.sw."):].split(".", 1)[0]
            if base not in allowed_switch:
                findings.append(f"{label}: orphaned switch key {key!r} (no {base!r} in switches/contract)")


def check_candyfx_file(root: Path, findings: list[str], allowed_candy, allowed_switch, menu_docs: dict):
    path = root / "engine/crates/coroq-hle/src/settings/candyfx.json"
    if not path.is_file():
        findings.append("candyfx: missing engine candyfx.json")
        return
    try:
        doc = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError, UnicodeDecodeError) as exc:
        findings.append(f"candyfx: unreadable JSON ({exc})")
        return
    if not isinstance(doc, dict) or set(doc) != set(LANGUAGES):
        findings.append("candyfx: expected an object with the nine Classic languages")
        return
    for lang, entries in doc.items():
        label = f"candyfx/{lang}"
        if not isinstance(entries, dict) or any(not isinstance(k, str) or not isinstance(v, str) for k, v in entries.items()):
            findings.append(f"{label}: not a string map")
            continue
        key_policy_findings(label, entries, findings, allowed_candy, allowed_switch)
        glass = entries.get("candyfx.part.glass")
        if glass in STALE_GLASS_LABELS:
            findings.append(f"{label}: stale candyfx.part.glass label {glass!r}")
        if glass is None or not glass.strip():
            findings.append(f"{label}: missing candyfx.part.glass label")
        for term, pattern in STALE:
            for key, value in entries.items():
                if pattern.search(key) or pattern.search(value):
                    findings.append(f"{label}: stale visible name {term!r} in {key!r}")
        menu = menu_docs.get(lang)
        if menu is not None:
            menu_candy = {k: v for k, v in menu.items() if k.startswith("candyfx.") or k == "menu.tab.candyfx"}
            missing = sorted(set(entries) - set(menu_candy))
            extra = sorted(set(menu_candy) - set(entries))
            if missing:
                findings.append(f"{label}: {len(missing)} keys missing from launcher menu ({', '.join(missing[:8])})")
            if extra:
                findings.append(f"{label}: {len(extra)} extra keys in launcher menu ({', '.join(extra[:8])})")
            for key in sorted(set(entries) & set(menu_candy)):
                if entries[key] != menu_candy[key]:
                    findings.append(f"{label}: text differs between engine candyfx.json and launcher menu at {key!r}")
    source = doc["en"]
    for lang in LANGUAGES:
        if lang == "en" or not isinstance(doc[lang], dict):
            continue
        missing = sorted(set(source) - set(doc[lang]))
        extra = sorted(set(doc[lang]) - set(source))
        if missing:
            findings.append(f"candyfx/{lang}: {len(missing)} keys missing vs en ({', '.join(missing[:8])})")
        if extra:
            findings.append(f"candyfx/{lang}: {len(extra)} extra keys vs en ({', '.join(extra[:8])})")


def check_group(name: str, folder: Path, pattern: str, findings: list[str], required_achievements=(),
                allowed_candy=None, allowed_switch=None):
    docs = {}
    for lang in LANGUAGES:
        path = folder / pattern.format(lang=lang)
        label = f"{name}/{lang}"
        doc = load_locale(path, findings, label)
        if doc is not None:
            docs[lang] = doc
            key_policy_findings(label, doc, findings, allowed_candy, allowed_switch)
    if "en" not in docs:
        return docs
    source = docs["en"]
    source_keys = set(source)
    for lang in LANGUAGES:
        doc = docs.get(lang)
        if doc is None or lang == "en":
            continue
        label = f"{name}/{lang}"
        keys = set(doc)
        missing = sorted(source_keys - keys)
        extra = sorted(keys - source_keys)
        if missing:
            findings.append(f"{label}: {len(missing)} keys missing vs en ({', '.join(missing[:8])})")
        if extra:
            findings.append(f"{label}: {len(extra)} extra keys vs en ({', '.join(extra[:8])})")
        for key in sorted(source_keys & keys):
            want = sorted(PLACEHOLDER.findall(source[key]))
            got = sorted(PLACEHOLDER.findall(doc[key]))
            if want != got:
                findings.append(f"{label}: placeholder mismatch at {key!r}: en={want} {lang}={got}")
    for lang, doc in docs.items():
        if not required_achievements:
            continue
        missing = [key for key in required_achievements if key not in doc]
        if missing:
            findings.append(f"{name}/{lang}: missing F10 achievement keys ({', '.join(missing[:8])})")
        empty = [key for key in required_achievements if key in doc and not doc[key].strip()]
        if empty:
            findings.append(f"{name}/{lang}: empty F10 achievement values ({', '.join(empty[:8])})")
    if name == "general":
        for lang, doc in docs.items():
            missing = [key for key in GENERAL_REQUIRED_KEYS if key not in doc or not doc[key].strip()]
            if missing:
                findings.append(f"general/{lang}: missing restored base keys ({', '.join(missing)})")
            for key in NO_TRAILING_STOP_KEYS:
                value = doc.get(key, "").rstrip()
                if value.endswith((".", "。")):
                    findings.append(f"general/{lang}: {key} ends with a sentence stop")
            candy = doc.get("aboutCreditCandyText", "")
            if "CandyFX" not in candy or "CandyBody" not in candy:
                findings.append(f"general/{lang}: aboutCreditCandyText must credit CandyFX and CandyBody")
    return docs


def findings(root: Path) -> list[str]:
    root = locale_root(Path(root))
    found: list[str] = []
    allowed_candy = allowed_candyfx_keys(root)
    allowed_switch = allowed_switch_keys(root)
    groups = group_paths(root)
    menu_docs: dict = {}
    for name, (folder, pattern) in groups.items():
        achievements = ()
        if name == "engine":
            achievements = ENGINE_ACHIEVEMENT_KEYS
        elif name == "general":
            achievements = LAUNCHER_ACHIEVEMENT_KEYS
        docs = check_group(name, folder, pattern, found, achievements, allowed_candy, allowed_switch)
        if name == "menu":
            menu_docs = docs
    check_candyfx_file(root, found, allowed_candy, allowed_switch, menu_docs)
    return found


def main(argv) -> int:
    root = Path(argv[0]) if argv else Path(__file__).resolve().parents[2]
    found = findings(root)
    for line in found:
        print(line)
    print(f"check_locale_parity: {len(found)} finding(s) across 7 groups x {len(LANGUAGES)} languages")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
