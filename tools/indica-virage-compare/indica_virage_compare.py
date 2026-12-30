#!/usr/bin/env python3
"""Offline planner, guarded runner and synthetic-report validator for the
permanent pre-release VIrage stock-vs-Indica comparison.

The tool wraps the existing launcher command line (`coroq-cli bench`) instead of
implementing another benchmark runner.  Only the Python standard library is
used.  No network access is performed and no benchmark/game is started unless the
explicit `run --execute` subcommand is invoked on a machine and under an approved
PC-free window.
"""
from __future__ import annotations

import argparse
import datetime as _dt
import hashlib
import json
import os
import pathlib
import re
import subprocess
import sys
from typing import Any, Callable, Iterable, Sequence

TOOL_VERSION = "0.4.0-virage-compare-1"
SPEC_FORMAT = "indica-virage-comparison-spec"
PLAN_FORMAT = "indica-virage-comparison-plan"
MANIFEST_FORMAT = "indica-virage-run-manifest"
REPORT_FORMAT = "indica-virage-comparison-report"
FORMAT_VERSION = 1

BUILDS = ("stock", "indica")
BUILD_ID_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$")
HEX64_RE = re.compile(r"^[0-9a-f]{64}$")
HEX7_RE = re.compile(r"^[0-9a-f]{7,40}$")
SETTING_KEY_RE = re.compile(r"^[a-z][a-z0-9_]{0,63}$")

COUNTING_METHODS = {
    "engine_presents": {
        "pure": False,
        "frame_file": "presents.csv",
        "frame_source_prefix": "engine presents",
    },
    "hook": {
        "pure": True,
        "frame_file": "presents-hook.csv",
        "frame_source_prefix": "virage.dll",
    },
}
# The automation version supports the bundled fixed six-zone track route only.
# The built-in five-zone fallback (virage-reference-1) omits route settings and
# the picker-gated varied-weather-1 route requires extra UI feature state.
SUPPORTED_ROUTES = ("virage-reference",)

# Fields that describe each launcher build or run bookkeeping rather than the
# controlled benchmark conditions. They are recorded but never required equal
# across stock and Indica or across runs.
VOLATILE_SETTINGS = {
    "started_utc",
    "launcher",
    "engine",
    "shaders",
    "pipelines_total",
    "pipelines_prepared",
    "pipelines_waiting",
    "latency",
}
DERIVED_SETTINGS = {"console", "zones", "route", "pure", "warmup_pass"}
RESERVED_EXPECTED_SETTINGS = DERIVED_SETTINGS | VOLATILE_SETTINGS
REQUIRED_EXPECTED_SETTINGS = {
    "resolution",
    "upscaler",
    "upscaler_mode",
    "frame_generation",
    "frame_multiplier",
    "ray_tracing",
    "reflex",
    "frame_rate_cap",
}
REQUIRED_SAME_PC_FIELDS = ("gpu", "gpu_driver")
MAX_ZONES = 16
MAX_SETTINGS_KEYS = 64
ENV_STRIP_PREFIXES = ("COROQ_", "BENCHMARK_", "VIRAGE_", "COR_", "CORECLR_", "DOTNET_")
ENV_STRIP_EXACT = ("__COMPAT_LAYER",)


class CompareError(Exception):
    """A clear, structured failure with an exit code and optional details."""

    def __init__(self, code: str, message: str, *, details: Any = None, exit_code: int = 1):
        super().__init__(message)
        self.code = code
        self.message = message
        self.details = details
        self.exit_code = exit_code

    def as_dict(self) -> dict:
        out: dict[str, Any] = {"code": self.code, "message": self.message}
        if self.details is not None:
            out["details"] = self.details
        return out


def utc_now_text() -> str:
    return _dt.datetime.now(_dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: pathlib.Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def read_json_file(path: pathlib.Path, code: str, what: str) -> Any:
    try:
        raw = path.read_text(encoding="utf-8")
    except OSError as exc:
        raise CompareError(code, f"{what} cannot be read: {path}: {exc}", exit_code=1) from exc
    try:
        return json.loads(raw)
    except json.JSONDecodeError as exc:
        raise CompareError(code, f"{what} is not valid JSON: {path}: {exc}", exit_code=1) from exc


def write_json_file(path: pathlib.Path, doc: Any) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(doc, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")


def _is_int(value: Any) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def _check_text(value: Any, code: str, what: str, *, min_len: int = 1, max_len: int = 256) -> str:
    if not isinstance(value, str) or not value.strip():
        raise CompareError(code, f"{what} must be a non-empty string")
    if len(value) > max_len:
        raise CompareError(code, f"{what} is longer than {max_len} characters")
    if any(ord(ch) < 32 or ord(ch) == 127 for ch in value):
        raise CompareError(code, f"{what} must not contain control characters")
    return value


def _safe_relative(value: Any, code: str, what: str) -> str:
    text = _check_text(value, code, what, max_len=240)
    p = pathlib.PurePath(text)
    if p.is_absolute() or text.startswith(("/", "\\")):
        raise CompareError(code, f"{what} must be a relative path inside the build folder")
    if any(part in ("", ".", "..") for part in p.parts):
        raise CompareError(code, f"{what} must not contain '.', '..' or empty path components")
    return "/".join(p.parts)


def _profile_dir(value: Any, code: str, what: str) -> str:
    text = _check_text(value, code, what, max_len=1000)
    path = pathlib.Path(text)
    if not path.is_absolute():
        raise CompareError(code, f"{what} must be an absolute path")
    resolved = path.resolve()
    for env_name in ("APPDATA", "LOCALAPPDATA"):
        base = os.environ.get(env_name)
        if not base:
            continue
        real = (pathlib.Path(base) / "Indica").resolve()
        if resolved == real or real in resolved.parents:
            raise CompareError(code, f"{what} must be an isolated profile, not the user's real Indica folder")
    if not resolved.is_dir():
        raise CompareError(code, f"{what} must be an existing directory: {resolved}")
    return str(resolved)


def _parse_utc(value: Any, code: str, what: str) -> _dt.datetime:
    text = _check_text(value, code, what, max_len=80)
    normalized = text[:-1] + "+00:00" if text.endswith("Z") else text
    # .NET round-trip timestamps carry seven fractional digits; Python accepts
    # at most six consistently, so truncate any longer fraction before parsing.
    normalized = re.sub(r"(\.\d{6})\d+", r"\1", normalized)
    try:
        parsed = _dt.datetime.fromisoformat(normalized)
    except ValueError as exc:
        raise CompareError(code, f"{what} is not an ISO-8601 timestamp: {text}") from exc
    if parsed.tzinfo is None:
        raise CompareError(code, f"{what} must include a UTC offset or Z: {text}")
    return parsed.astimezone(_dt.timezone.utc)


def _is_primitive_setting(value: Any) -> bool:
    return value is None or isinstance(value, (str, bool, int, float))


def _normalize_zones(zones: Any) -> list[int]:
    if not isinstance(zones, list) or not zones:
        raise CompareError("spec_bad_zones", "conditions.zones must be a non-empty list of zone numbers")
    seen: set[int] = set()
    out: list[int] = []
    for item in zones:
        if not _is_int(item) or item < 1 or item > MAX_ZONES:
            raise CompareError("spec_bad_zones", f"conditions.zones entries must be integers from 1 to {MAX_ZONES}")
        if item in seen:
            raise CompareError("spec_bad_zones", f"conditions.zones contains duplicate zone {item}")
        seen.add(item)
        out.append(item)
    return sorted(out)


def _validate_expected_settings(expected: Any) -> dict[str, Any]:
    if not isinstance(expected, dict) or not expected:
        raise CompareError("spec_bad_settings", "conditions.expected_settings must be a non-empty object")
    if len(expected) > MAX_SETTINGS_KEYS:
        raise CompareError("spec_bad_settings", f"conditions.expected_settings has more than {MAX_SETTINGS_KEYS} keys")
    cleaned: dict[str, Any] = {}
    for key, value in expected.items():
        if not isinstance(key, str) or not SETTING_KEY_RE.match(key):
            raise CompareError("spec_bad_settings", f"settings key is not a simple lower-case name: {key!r}")
        if key in RESERVED_EXPECTED_SETTINGS:
            raise CompareError("spec_bad_settings", f"conditions.expected_settings must not set reserved key {key!r}")
        if not _is_primitive_setting(value):
            raise CompareError("spec_bad_settings", f"conditions.expected_settings[{key!r}] must be a JSON primitive")
        cleaned[key] = value
    missing = sorted(REQUIRED_EXPECTED_SETTINGS - set(cleaned))
    if missing:
        raise CompareError("spec_bad_settings", "conditions.expected_settings is missing required key(s): " + ", ".join(missing))
    for key in ("resolution", "upscaler", "frame_generation", "ray_tracing", "reflex"):
        _check_text(cleaned.get(key), "spec_bad_settings", f"conditions.expected_settings.{key}", max_len=120)
    upscaler = cleaned["upscaler"]
    if upscaler == "off":
        if cleaned.get("upscaler_mode") is not None:
            raise CompareError("spec_bad_settings", "upscaler_mode must be null when upscaler is off")
    elif not isinstance(cleaned.get("upscaler_mode"), str) or not cleaned.get("upscaler_mode"):
        raise CompareError("spec_bad_settings", "upscaler_mode must be a non-empty string when upscaler is on")
    fg = cleaned["frame_generation"]
    if fg == "off":
        if cleaned.get("frame_multiplier") is not None:
            raise CompareError("spec_bad_settings", "frame_multiplier must be null when frame_generation is off")
        if cleaned.get("frame_generator") is not None:
            raise CompareError("spec_bad_settings", "frame_generator must be null or omitted when frame_generation is off")
    else:
        mult = cleaned.get("frame_multiplier")
        if not _is_int(mult) or mult < 1 or mult > 16:
            raise CompareError("spec_bad_settings", "frame_multiplier must be an integer from 1 to 16 when frame_generation is on")
        gen = cleaned.get("frame_generator")
        if not isinstance(gen, str) or not gen.strip():
            raise CompareError("spec_bad_settings", "frame_generator is required when frame_generation is on")
        if fg.endswith("x") and fg[:-1].isdigit() and int(fg[:-1]) != mult:
            raise CompareError("spec_bad_settings", "frame_generation multiplier text and frame_multiplier disagree")
    if cleaned.get("frame_rate_cap") is not None and not _is_int(cleaned.get("frame_rate_cap")):
        raise CompareError("spec_bad_settings", "frame_rate_cap must be an integer or null")
    if not isinstance(cleaned.get("reflex"), str):
        raise CompareError("spec_bad_settings", "reflex must be a string")
    return cleaned


def normalize_spec(spec: Any) -> dict[str, Any]:
    if not isinstance(spec, dict):
        raise CompareError("spec_bad_format", "spec must be a JSON object")
    if spec.get("format") != SPEC_FORMAT:
        raise CompareError("spec_bad_format", f"spec format must be {SPEC_FORMAT!r}")
    if type(spec.get("version")) is not int or spec.get("version") != FORMAT_VERSION:
        raise CompareError("spec_bad_version", f"spec version must be {FORMAT_VERSION}")
    label = _check_text(spec.get("label", "virage-comparison"), "spec_bad_label", "label", max_len=160)

    builds_in = spec.get("builds")
    if not isinstance(builds_in, dict) or set(builds_in) != set(BUILDS):
        raise CompareError("spec_bad_builds", "builds must have exactly the keys 'stock' and 'indica'")
    builds: dict[str, Any] = {}
    for role in BUILDS:
        b = builds_in[role]
        if not isinstance(b, dict):
            raise CompareError("spec_bad_builds", f"builds.{role} must be an object")
        build_id = b.get("build_id")
        if not isinstance(build_id, str) or not BUILD_ID_RE.match(build_id):
            raise CompareError("spec_bad_builds", f"builds.{role}.build_id must be 1-128 printable ASCII characters without spaces")
        launcher_version = _check_text(b.get("launcher_version"), "spec_bad_builds", f"builds.{role}.launcher_version", max_len=80)
        install_dir = _check_text(b.get("install_dir"), "spec_bad_builds", f"builds.{role}.install_dir", max_len=1000)
        if not pathlib.Path(install_dir).is_absolute():
            raise CompareError("spec_bad_builds", f"builds.{role}.install_dir must be an absolute path")
        profile_dir = _profile_dir(b.get("profile_dir"), "spec_bad_builds", f"builds.{role}.profile_dir")
        cli = _safe_relative(b.get("cli", "coroq-cli.exe"), "spec_bad_builds", f"builds.{role}.cli")
        id_files_raw = b.get("identity_files", [])
        if not isinstance(id_files_raw, list):
            raise CompareError("spec_bad_builds", f"builds.{role}.identity_files must be a list")
        id_files = []
        for item in id_files_raw:
            rel = _safe_relative(item, "spec_bad_builds", f"builds.{role}.identity_files entry")
            if rel not in id_files:
                id_files.append(rel)
        builds[role] = {
            "build_id": build_id,
            "launcher_version": launcher_version,
            "install_dir": install_dir,
            "profile_dir": profile_dir,
            "cli": cli,
            "identity_files": id_files,
        }
    if builds["stock"]["build_id"] == builds["indica"]["build_id"]:
        raise CompareError("spec_same_build_id", "stock and indica must have different build IDs")
    if pathlib.Path(builds["stock"]["install_dir"]).resolve() == pathlib.Path(builds["indica"]["install_dir"]).resolve():
        raise CompareError("spec_same_build_dir", "stock and indica install_dir must be different builds")
    if builds["stock"]["profile_dir"] == builds["indica"]["profile_dir"]:
        raise CompareError("spec_same_profile_dir", "stock and indica profile_dir must be separate isolated profiles")

    c = spec.get("conditions")
    if not isinstance(c, dict):
        raise CompareError("spec_bad_conditions", "conditions must be an object")
    game = _check_text(c.get("game"), "spec_bad_conditions", "conditions.game", max_len=200)
    if game.lstrip().startswith("-"):
        raise CompareError("spec_bad_conditions", "conditions.game must not start with '-' (it is passed to coroq-cli as the game selector)")
    route = c.get("route")
    if route not in SUPPORTED_ROUTES:
        raise CompareError("spec_bad_conditions", "conditions.route must be the supported fixed track route 'virage-reference'; built-in fallback and picker-gated routes are not supported by this automation")
    zones = _normalize_zones(c.get("zones"))
    console = c.get("console")
    if console not in ("series-x", "series-s"):
        raise CompareError("spec_bad_conditions", "conditions.console must be 'series-x' or 'series-s'")
    warmup = c.get("warmup_pass")
    if warmup is not True:
        raise CompareError("spec_bad_conditions", "conditions.warmup_pass must be true: comparable warmed caches require the VIrage warm-up lap")
    counting = c.get("counting_method")
    if counting not in COUNTING_METHODS:
        raise CompareError("spec_bad_conditions", "conditions.counting_method must be 'engine_presents' or 'hook'")
    mods = c.get("mods")
    if mods != "off":
        raise CompareError("spec_bad_conditions", "conditions.mods must be 'off'")
    cache = _check_text(c.get("cache"), "spec_bad_conditions", "conditions.cache", max_len=500)
    load = _check_text(c.get("load"), "spec_bad_conditions", "conditions.load", max_len=500)
    start = c.get("start", "stock")
    if start not in BUILDS:
        raise CompareError("spec_bad_conditions", "conditions.start must be 'stock' or 'indica'")
    declared = _validate_expected_settings(c.get("expected_settings"))
    expected = dict(declared)
    expected.update({
        "console": console,
        "route": route,
        "pure": COUNTING_METHODS[counting]["pure"],
        "warmup_pass": True,
    })
    track_sha = c.get("track_sha256")
    if track_sha is not None:
        if not isinstance(track_sha, str) or not HEX64_RE.match(track_sha):
            raise CompareError("spec_bad_conditions", "conditions.track_sha256 must be 64 lower-case hex characters when provided")

    other = "indica" if start == "stock" else "stock"
    order = [start, other, start, other]
    return {
        "label": label,
        "builds": builds,
        "conditions": {
            "game": game,
            "route": route,
            "zones": zones,
            "console": console,
            "warmup_pass": True,
            "counting_method": counting,
            "mods": "off",
            "cache": cache,
            "load": load,
            "start": start,
            "expected_settings": expected,
            "declared_settings": declared,
            "track_sha256": track_sha,
        },
        "order": order,
    }


def _compute_build_identity(build: dict[str, Any]) -> dict[str, Any]:
    install = pathlib.Path(build["install_dir"])
    if not install.is_dir():
        raise CompareError("build_dir_missing", f"build install_dir does not exist: {install}")
    cli_rel = build["cli"]
    cli_path = install / pathlib.PurePath(cli_rel)
    if not cli_path.is_file():
        raise CompareError("build_cli_missing", f"coroq-cli executable not found for build {build['build_id']}: {cli_path}")
    files: dict[str, Any] = {}
    cli_info = {"bytes": cli_path.stat().st_size, "sha256": sha256_file(cli_path)}
    for rel in build.get("identity_files", []):
        p = install / pathlib.PurePath(rel)
        if not p.is_file():
            raise CompareError("build_identity_file_missing", f"build identity file not found: {p}")
        files[rel] = {"bytes": p.stat().st_size, "sha256": sha256_file(p)}
    return {"cli": cli_info, "files": files}


def build_plan(spec_data: Any, *, now: str | None = None) -> dict[str, Any]:
    spec = normalize_spec(spec_data)
    c = spec["conditions"]
    builds_out: dict[str, Any] = {}
    for role in BUILDS:
        b = spec["builds"][role]
        identity = _compute_build_identity(b)
        install = pathlib.Path(b["install_dir"])
        cli_abs = str((install / pathlib.PurePath(b["cli"])).resolve())
        builds_out[role] = {
            "build_id": b["build_id"],
            "launcher_version": b["launcher_version"],
            "install_dir": str(install),
            "profile_dir": b["profile_dir"],
            "cli": b["cli"],
            "cli_abs": cli_abs,
            "identity_files": list(b["identity_files"]),
            "identity": identity,
        }
    zones_arg = ",".join(str(z) for z in c["zones"])
    runs = []
    for slot, role in enumerate(spec["order"], start=1):
        cli_abs = builds_out[role]["cli_abs"]
        bench_cmd = [cli_abs, "bench", c["game"], "--zones", zones_arg, "--warm", "--console", c["console"], "--json"]
        preflight_cmd = [cli_abs, "mods", "list", "--json"]
        runs.append({
            "slot": slot,
            "build": role,
            "build_id": builds_out[role]["build_id"],
            "command": bench_cmd,
            "env": {"COROQ_BENCH_ROUTE": c["route"]},
            "profile_dir": builds_out[role]["profile_dir"],
            "isolation_env": {
                "COROQ_PROFILE_DIR": builds_out[role]["profile_dir"],
                "COROQ_LAUNCHER_UPDATES": "0",
                "COROQ_LAUNCHER_NVPROFILE": "0",
            },
            "preflight_command": preflight_cmd,
        })
    return {
        "format": PLAN_FORMAT,
        "version": FORMAT_VERSION,
        "tool_version": TOOL_VERSION,
        "generated_utc": now or utc_now_text(),
        "label": spec["label"],
        "order": spec["order"],
        "builds": builds_out,
        "conditions": {
            "game": c["game"],
            "route": c["route"],
            "zones": c["zones"],
            "console": c["console"],
            "warmup_pass": True,
            "counting_method": c["counting_method"],
            "mods": "off",
            "cache": c["cache"],
            "load": c["load"],
            "start": c["start"],
            "declared_settings": c["declared_settings"],
            "expected_settings": c["expected_settings"],
            "track_sha256": c["track_sha256"],
        },
        "runs": runs,
        "policy": {
            "measured_runs_per_build": 2,
            "total_measured_runs": 4,
            "alternating_order": True,
            "auto_repeats": False,
            "inconsistency_or_regression_requires_explicit_review": True,
        },
    }


def validate_plan(plan: Any) -> dict[str, Any]:
    if not isinstance(plan, dict) or plan.get("format") != PLAN_FORMAT or type(plan.get("version")) is not int or plan.get("version") != FORMAT_VERSION:
        raise CompareError("invalid_plan", f"plan must be format {PLAN_FORMAT!r} version {FORMAT_VERSION}")
    if plan.get("label") is not None and not isinstance(plan.get("label"), str):
        raise CompareError("invalid_plan", "plan label must be a string")
    builds = plan.get("builds")
    if not isinstance(builds, dict) or set(builds) != set(BUILDS):
        raise CompareError("invalid_plan", "plan builds must contain stock and indica")
    for role in BUILDS:
        b = builds[role]
        if not isinstance(b, dict):
            raise CompareError("invalid_plan", f"plan build {role} is not an object")
        if not isinstance(b.get("build_id"), str) or not BUILD_ID_RE.match(b["build_id"]):
            raise CompareError("invalid_plan", f"plan build {role} build_id is invalid")
        if not isinstance(b.get("launcher_version"), str) or not b["launcher_version"]:
            raise CompareError("invalid_plan", f"plan build {role} launcher_version is invalid")
        for key in ("install_dir", "cli_abs"):
            if not isinstance(b.get(key), str) or not b[key]:
                raise CompareError("invalid_plan", f"plan build {role} {key} is invalid")
        profile_dir = b.get("profile_dir")
        if not isinstance(profile_dir, str) or not pathlib.Path(profile_dir).is_absolute():
            raise CompareError("invalid_plan", f"plan build {role} profile_dir is invalid")
        identity = b.get("identity")
        if not isinstance(identity, dict) or not isinstance(identity.get("cli"), dict):
            raise CompareError("invalid_plan", f"plan build {role} identity missing")
        files = identity.get("files")
        if not isinstance(files, dict):
            raise CompareError("invalid_plan", f"plan build {role} identity.files missing")
        for label, item in [("cli", identity.get("cli"))] + list(files.items()):
            if not isinstance(item, dict) or not _is_int(item.get("bytes")) or item["bytes"] < 0 or not isinstance(item.get("sha256"), str) or not HEX64_RE.match(item["sha256"]):
                raise CompareError("invalid_plan", f"plan build {role} identity {label} is invalid")
    if builds["stock"]["build_id"] == builds["indica"]["build_id"]:
        raise CompareError("invalid_plan", "plan stock and indica build IDs are identical")
    if pathlib.Path(builds["stock"]["profile_dir"]).resolve() == pathlib.Path(builds["indica"]["profile_dir"]).resolve():
        raise CompareError("invalid_plan", "plan stock and indica profile_dir must be separate isolated profiles")
    order = plan.get("order")
    if not isinstance(order, list) or len(order) != 4 or order.count("stock") != 2 or order.count("indica") != 2:
        raise CompareError("invalid_plan", "plan order must contain exactly two stock and two indica runs")
    for i in range(1, 4):
        if order[i] == order[i - 1]:
            raise CompareError("invalid_plan", "plan order is not alternating")
    c = plan.get("conditions")
    if not isinstance(c, dict) or not isinstance(c.get("expected_settings"), dict):
        raise CompareError("invalid_plan", "plan conditions/expected_settings missing")
    if not isinstance(c.get("game"), str) or not c["game"] or any(ord(ch) < 32 or ord(ch) == 127 for ch in c["game"]) or c["game"].lstrip().startswith("-"):
        raise CompareError("invalid_plan", "plan conditions.game invalid")
    if c.get("route") not in SUPPORTED_ROUTES:
        raise CompareError("invalid_plan", "plan conditions.route is not the supported fixed route")
    zones = c.get("zones")
    if not isinstance(zones, list) or not zones or any(not _is_int(z) or z < 1 or z > MAX_ZONES for z in zones):
        raise CompareError("invalid_plan", "plan conditions.zones invalid")
    if zones != sorted(set(zones)):
        raise CompareError("invalid_plan", "plan conditions.zones must be sorted and unique")
    if c.get("console") not in ("series-x", "series-s"):
        raise CompareError("invalid_plan", "plan conditions.console invalid")
    if c.get("warmup_pass") is not True or c.get("mods") != "off":
        raise CompareError("invalid_plan", "plan conditions must require warm-up pass and mods off")
    if c.get("counting_method") not in COUNTING_METHODS:
        raise CompareError("invalid_plan", "plan counting_method invalid")
    if c.get("start") not in BUILDS or order[0] != c.get("start"):
        raise CompareError("invalid_plan", "plan conditions.start does not match order")
    if not isinstance(c.get("cache"), str) or not c["cache"] or not isinstance(c.get("load"), str) or not c["load"]:
        raise CompareError("invalid_plan", "plan conditions cache/load records missing")
    if c.get("track_sha256") is not None and (not isinstance(c.get("track_sha256"), str) or not HEX64_RE.match(c["track_sha256"])):
        raise CompareError("invalid_plan", "plan conditions.track_sha256 invalid")
    declared = c.get("declared_settings")
    if not isinstance(declared, dict):
        raise CompareError("invalid_plan", "plan conditions.declared_settings missing")
    try:
        declared_clean = _validate_expected_settings(declared)
    except CompareError as exc:
        raise CompareError("invalid_plan", "plan conditions.declared_settings invalid: " + exc.message) from exc
    derived_expected = dict(declared_clean)
    derived_expected.update({
        "console": c["console"],
        "route": c["route"],
        "pure": COUNTING_METHODS[c["counting_method"]]["pure"],
        "warmup_pass": True,
    })
    if c.get("expected_settings") != derived_expected:
        raise CompareError("invalid_plan", "plan conditions.expected_settings does not match declared_settings plus derived console/route/pure/warmup_pass")
    runs = plan.get("runs")
    if not isinstance(runs, list) or len(runs) != 4:
        raise CompareError("invalid_plan", "plan must contain exactly four run slots")
    zones_arg = ",".join(str(z) for z in zones)
    for i, run in enumerate(runs, start=1):
        if not isinstance(run, dict) or run.get("slot") != i or run.get("build") != order[i - 1]:
            raise CompareError("invalid_plan", f"plan run slot {i} is inconsistent with order")
        if run.get("build_id") != builds[run["build"]].get("build_id"):
            raise CompareError("invalid_plan", f"plan run slot {i} build_id does not match build")
        cli_abs = builds[run["build"]].get("cli_abs")
        expected_preflight = [cli_abs, "mods", "list", "--json"]
        expected_command = [cli_abs, "bench", c["game"], "--zones", zones_arg, "--warm", "--console", c["console"], "--json"]
        expected_env = {"COROQ_BENCH_ROUTE": c["route"]}
        if run.get("preflight_command") != expected_preflight:
            raise CompareError("invalid_plan", f"plan run slot {i} preflight_command is not the canonical mods list command")
        if run.get("command") != expected_command:
            raise CompareError("invalid_plan", f"plan run slot {i} command is not the canonical bench command for the conditions")
        if run.get("env") != expected_env:
            raise CompareError("invalid_plan", f"plan run slot {i} env must contain only the canonical route override")
        expected_profile = str(pathlib.Path(builds[run["build"]]["profile_dir"]).resolve())
        expected_isolation = {
            "COROQ_PROFILE_DIR": expected_profile,
            "COROQ_LAUNCHER_UPDATES": "0",
            "COROQ_LAUNCHER_NVPROFILE": "0",
        }
        if run.get("profile_dir") != expected_profile or run.get("isolation_env") != expected_isolation:
            raise CompareError("invalid_plan", f"plan run slot {i} profile isolation fields are not canonical for its build")
    return plan


def verify_build_identity(plan: dict[str, Any], role: str) -> None:
    b = plan["builds"][role]
    install = pathlib.Path(b["install_dir"])
    cli_path = pathlib.Path(b["cli_abs"])
    if not cli_path.is_file():
        raise CompareError("build_changed", f"build {role} cli no longer exists: {cli_path}")
    recorded_cli = b["identity"].get("cli", {})
    if cli_path.stat().st_size != recorded_cli.get("bytes") or sha256_file(cli_path) != recorded_cli.get("sha256"):
        raise CompareError("build_changed", f"build {role} coroq-cli hash/size changed since plan was generated")
    for rel, info in b["identity"].get("files", {}).items():
        p = install / pathlib.PurePath(rel)
        if not p.is_file() or p.stat().st_size != info.get("bytes") or sha256_file(p) != info.get("sha256"):
            raise CompareError("build_changed", f"build {role} identity file changed or missing since plan: {rel}")
    profile = pathlib.Path(b["profile_dir"])
    if not profile.is_dir():
        raise CompareError("profile_dir_missing", f"build {role} isolated profile folder is missing: {profile}")


def parse_json_lines(text: str, what: str) -> list[dict]:
    objs: list[dict] = []
    for lineno, line in enumerate(text.splitlines(), start=1):
        s = line.strip()
        if not s:
            continue
        try:
            obj = json.loads(s)
        except json.JSONDecodeError as exc:
            raise CompareError("bad_jsonl", f"{what} line {lineno} is not JSON: {exc}") from exc
        if not isinstance(obj, dict):
            raise CompareError("bad_jsonl", f"{what} line {lineno} is not a JSON object")
        objs.append(obj)
    return objs


def parse_mods_enabled(text: str) -> int:
    objs = parse_json_lines(text, "coroq-cli mods list --json output")
    results = [o for o in objs if o.get("event") == "result" and o.get("command") == "mods"]
    if len(results) != 1:
        raise CompareError("mods_list_result_missing", "mods list output must contain exactly one result event with command 'mods'")
    enabled = results[0].get("enabled")
    if not _is_int(enabled) or enabled < 0:
        raise CompareError("mods_list_result_invalid", "mods list result has no valid non-negative integer 'enabled' field")
    return enabled


def _clean_env(base: Iterable[tuple[str, str]] | None = None) -> dict[str, str]:
    source = dict(os.environ if base is None else base)
    out: dict[str, str] = {}
    for key, value in source.items():
        up = key.upper()
        if up in ENV_STRIP_EXACT or any(up.startswith(p) for p in ENV_STRIP_PREFIXES):
            continue
        out[key] = value
    return out


def _default_runner(command: list[str], env: dict[str, str], timeout_s: int):
    try:
        cp = subprocess.run(command, env=env, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=timeout_s)
        return cp.returncode, cp.stdout, cp.stderr, False
    except subprocess.TimeoutExpired as exc:
        stdout = exc.stdout if isinstance(exc.stdout, str) else (exc.stdout or b"").decode("utf-8", "replace")
        stderr = exc.stderr if isinstance(exc.stderr, str) else (exc.stderr or b"").decode("utf-8", "replace")
        return None, stdout, stderr, True


Runner = Callable[[list[str], dict[str, str], int], tuple[int | None, str, str, bool]]


MAX_CLI_OUTPUT_BYTES = 8 * 1024 * 1024


def _write_text(path: pathlib.Path, text: str) -> bool:
    """Write at most MAX_CLI_OUTPUT_BYTES of UTF-8; return True if truncated."""
    raw = text.encode("utf-8", "replace")
    truncated = len(raw) > MAX_CLI_OUTPUT_BYTES
    if truncated:
        raw = raw[:MAX_CLI_OUTPUT_BYTES]
    path.write_bytes(raw)
    return truncated


def execute_plan(
    plan: dict[str, Any],
    plan_path: pathlib.Path,
    work_dir: pathlib.Path,
    *,
    timeout_s: int = 3600,
    runner: Runner = _default_runner,
    base_env: Iterable[tuple[str, str]] | None = None,
) -> dict[str, Any]:
    validate_plan(plan)
    if timeout_s < 30 or timeout_s > 14400:
        raise CompareError("bad_timeout", "timeout must be from 30 to 14400 seconds", exit_code=2)
    work_dir = pathlib.Path(work_dir)
    if work_dir.exists():
        if not work_dir.is_dir():
            raise CompareError("work_dir_bad", f"work dir is not a directory: {work_dir}")
        if any(work_dir.iterdir()):
            raise CompareError("work_dir_not_empty", f"work dir must be empty or absent: {work_dir}")
    else:
        work_dir.mkdir(parents=True, exist_ok=True)
    manifest_path = work_dir / "run-manifest.json"
    if manifest_path.exists():
        raise CompareError("manifest_exists", f"manifest already exists: {manifest_path}")
    plan_sha = sha256_file(plan_path)
    manifest_runs: list[dict[str, Any]] = []
    for run in plan["runs"]:
        slot = run["slot"]
        role = run["build"]
        verify_build_identity(plan, role)
        env = _clean_env(base_env)
        env.update({str(k): str(v) for k, v in run["isolation_env"].items()})
        env.update({str(k): str(v) for k, v in run["env"].items()})
        preflight_log = work_dir / f"slot-{slot}-mods-list.jsonl"
        preflight_err = work_dir / f"slot-{slot}-mods-list.stderr.log"
        rc, out, err, timed = runner(run["preflight_command"], env, min(timeout_s, 120))
        preflight_big = _write_text(preflight_log, out)
        err_big = _write_text(preflight_err, err)
        if preflight_big or err_big:
            raise CompareError("cli_output_too_large", f"slot {slot}: mods list output exceeded {MAX_CLI_OUTPUT_BYTES} bytes; logs truncated; no repeat was started")
        if timed:
            raise CompareError("mods_preflight_timeout", f"slot {slot}: mods list timed out")
        if rc != 0:
            raise CompareError("mods_preflight_failed", f"slot {slot}: coroq-cli mods list exited {rc}; see {preflight_err.name}")
        try:
            enabled = parse_mods_enabled(out)
        except CompareError as exc:
            raise CompareError("mods_preflight_unreadable", f"slot {slot}: {exc.message}; see {preflight_log.name}") from exc
        if enabled != 0:
            raise CompareError("mods_not_off", f"slot {slot}: {enabled} mod(s) enabled in launcher preflight; disable mods before measuring")
        bench_out = work_dir / f"slot-{slot}-bench.stdout.jsonl"
        bench_err = work_dir / f"slot-{slot}-bench.stderr.log"
        rc, out, err, timed = runner(run["command"], env, timeout_s)
        bench_out_big = _write_text(bench_out, out)
        bench_err_big = _write_text(bench_err, err)
        if bench_out_big or bench_err_big:
            raise CompareError("cli_output_too_large", f"slot {slot} ({role}): benchmark output exceeded {MAX_CLI_OUTPUT_BYTES} bytes; logs truncated; no repeat was started")
        if timed:
            raise CompareError("bench_timeout", f"slot {slot} ({role}): benchmark command timed out after {timeout_s} s; no repeat was started")
        if rc != 0:
            raise CompareError("bench_failed", f"slot {slot} ({role}): coroq-cli bench exited {rc}; see {bench_err.name}")
        try:
            objs = parse_json_lines(out, f"slot {slot} coroq-cli bench --json output")
        except CompareError as exc:
            raise CompareError("bench_output_invalid", f"slot {slot} ({role}): {exc.message}") from exc
        results = [o for o in objs if o.get("event") == "result" and o.get("command") == "bench" and o.get("mode") == "run"]
        if len(results) != 1:
            raise CompareError("bench_result_missing", f"slot {slot} ({role}): command output lacks one bench run result event")
        res = results[0]
        if res.get("status") != "complete" or res.get("failure") is not None:
            raise CompareError("bench_incomplete", f"slot {slot} ({role}): run status is {res.get('status')!r} failure {res.get('failure')!r}")
        folder_text = res.get("folder")
        if not isinstance(folder_text, str) or not folder_text:
            raise CompareError("bench_folder_missing", f"slot {slot} ({role}): bench result has no raw run folder")
        folder = pathlib.Path(folder_text)
        if not folder.is_absolute():
            folder = pathlib.Path.cwd() / folder
        folder = folder.resolve()
        results_file = folder / "results.json"
        if not results_file.is_file():
            raise CompareError("bench_results_missing", f"slot {slot} ({role}): raw results.json not found at {results_file}")
        started = None
        try:
            raw = json.loads(results_file.read_text(encoding="utf-8"))
            s = raw.get("settings") if isinstance(raw, dict) else None
            started = s.get("started_utc") if isinstance(s, dict) else None
        except Exception:
            started = None
        manifest_runs.append({
            "slot": slot,
            "build": role,
            "build_id": run["build_id"],
            "profile_dir": run["profile_dir"],
            "isolation_env": dict(run["isolation_env"]),
            "folder": str(folder),
            "mods_list": preflight_log.name,
            "mods_list_sha256": sha256_file(preflight_log),
            "bench_stdout": bench_out.name,
            "bench_stderr": bench_err.name,
            "cli_exit": rc,
            "started_utc": started,
            "results_sha256": sha256_file(results_file),
        })
    manifest = {
        "format": MANIFEST_FORMAT,
        "version": FORMAT_VERSION,
        "tool_version": TOOL_VERSION,
        "created_utc": utc_now_text(),
        "plan_sha256": plan_sha,
        "runs": manifest_runs,
    }
    write_json_file(manifest_path, manifest)
    return manifest


def _err(errors: list[dict], code: str, message: str, **ctx: Any) -> None:
    item = {"code": code, "message": message}
    item.update({k: v for k, v in ctx.items() if v is not None})
    errors.append(item)


def _canonical_settings(settings: Any) -> dict[str, Any]:
    if not isinstance(settings, dict):
        return {}
    out: dict[str, Any] = {}
    for key, value in settings.items():
        if key in VOLATILE_SETTINGS:
            continue
        out[key] = value
    return out


def _compare_expected_settings(actual: dict[str, Any], expected: dict[str, Any]) -> list[tuple[str, Any, Any]]:
    mismatches: list[tuple[str, Any, Any]] = []
    for key, want in expected.items():
        have = actual.get(key)
        if have != want:
            mismatches.append((key, want, have))
    return mismatches


def _validate_run_artifacts(
    *,
    slot_ctx: str,
    build_role: str,
    plan: dict[str, Any],
    run_entry: dict[str, Any],
    manifest_dir: pathlib.Path,
    errors: list[dict],
) -> dict[str, Any] | None:
    plan_build = plan["builds"][build_role]
    plan_cond = plan["conditions"]
    manifest_entry = run_entry["manifest"]
    if manifest_entry.get("build_id") != plan_build["build_id"]:
        _err(errors, "build_id_mismatch", f"{slot_ctx}: manifest build_id {manifest_entry.get('build_id')!r} does not match plan build_id", slot=run_entry["slot"])
    folder_text = manifest_entry.get("folder")
    if not isinstance(folder_text, str) or not folder_text:
        _err(errors, "run_folder_missing", f"{slot_ctx}: manifest has no raw run folder", slot=run_entry["slot"])
        return None
    folder_path = pathlib.Path(folder_text)
    if not folder_path.is_absolute():
        folder_path = manifest_dir / folder_path
    if not folder_path.is_dir():
        _err(errors, "run_folder_missing", f"{slot_ctx}: raw run folder does not exist: {folder_path}", slot=run_entry["slot"])
        return None

    results_path = folder_path / "results.json"
    settings_path = folder_path / "bench-settings.json"
    plan_path = folder_path / "bench-plan.json"
    marks_path = folder_path / "cli-marks.json"
    prep_path = folder_path / "bench-prep.json"
    if not results_path.is_file():
        _err(errors, "results_missing", f"{slot_ctx}: results.json missing", slot=run_entry["slot"])
        return None
    actual_results_sha = sha256_file(results_path)
    declared_sha = manifest_entry.get("results_sha256")
    if not isinstance(declared_sha, str) or not HEX64_RE.match(declared_sha):
        _err(errors, "manifest_results_sha_missing", f"{slot_ctx}: manifest lacks results_sha256", slot=run_entry["slot"])
    elif declared_sha != actual_results_sha:
        _err(errors, "results_sha_mismatch", f"{slot_ctx}: raw results.json hash differs from manifest", slot=run_entry["slot"])

    raw: Any = None
    raw_parsed = False
    try:
        raw = json.loads(results_path.read_text(encoding="utf-8"))
        raw_parsed = True
    except Exception as exc:
        _err(errors, "results_unreadable", f"{slot_ctx}: results.json cannot be parsed: {exc}", slot=run_entry["slot"])
    if not raw_parsed:
        return None
    if not isinstance(raw, dict):
        _err(errors, "results_invalid", f"{slot_ctx}: results.json is not a JSON object", slot=run_entry["slot"])
        return None

    if raw.get("format") != "coroq-virage-results" or raw.get("version") != 2:
        _err(errors, "results_format", f"{slot_ctx}: results.json is not coroq-virage-results version 2", slot=run_entry["slot"])
    if raw.get("status") != "complete":
        _err(errors, "run_not_complete", f"{slot_ctx}: run status is {raw.get('status')!r}, not complete", slot=run_entry["slot"])
    if raw.get("failure") is not None:
        _err(errors, "run_failed", f"{slot_ctx}: run has failure {raw.get('failure')!r}", slot=run_entry["slot"])
    if raw.get("launcher") != plan_build["launcher_version"]:
        _err(errors, "launcher_version_mismatch", f"{slot_ctx}: results launcher {raw.get('launcher')!r} != plan {plan_build['launcher_version']!r}", slot=run_entry["slot"])
    if raw.get("route") != plan_cond["route"]:
        _err(errors, "route_mismatch", f"{slot_ctx}: results route {raw.get('route')!r} != plan {plan_cond['route']!r}", slot=run_entry["slot"])
    if not isinstance(raw.get("track"), str) or not raw.get("track"):
        _err(errors, "track_invalid", f"{slot_ctx}: results track is missing", slot=run_entry["slot"])
    raw_origin = raw.get("origin")
    if not isinstance(raw_origin, dict) or raw_origin.get("kind") != "cli" or raw_origin.get("automated") is not True:
        _err(errors, "origin_invalid", f"{slot_ctx}: results origin must record a CLI automated run", slot=run_entry["slot"])
    for field, pattern in (("virage_commit", HEX7_RE), ("virage_dll_sha256", HEX64_RE), ("track_sha256", HEX64_RE)):
        val = raw.get(field)
        if not isinstance(val, str) or not pattern.match(val):
            _err(errors, f"{field}_invalid", f"{slot_ctx}: results {field} is missing or malformed", slot=run_entry["slot"])
    track_expected = plan_cond.get("track_sha256")
    if track_expected and raw.get("track_sha256") != track_expected:
        _err(errors, "track_sha_mismatch", f"{slot_ctx}: results track_sha256 differs from plan", slot=run_entry["slot"])

    counting = plan_cond["counting_method"]
    counting_info = COUNTING_METHODS[counting]
    frame_source = raw.get("frame_source")
    if not isinstance(frame_source, str) or not frame_source.startswith(counting_info["frame_source_prefix"]):
        _err(errors, "counting_method_mismatch", f"{slot_ctx}: frame_source {frame_source!r} does not match counting method {counting!r}", slot=run_entry["slot"])
    if raw.get("frame_file") != counting_info["frame_file"]:
        _err(errors, "counting_file_mismatch", f"{slot_ctx}: frame_file {raw.get('frame_file')!r} != {counting_info['frame_file']!r}", slot=run_entry["slot"])
    if raw.get("warmup_pass") is not True:
        _err(errors, "warmup_missing", f"{slot_ctx}: warm-up pass was not recorded", slot=run_entry["slot"])
    if raw.get("contaminated") is not False:
        _err(errors, "contaminated", f"{slot_ctx}: run marked contaminated or contamination unverified", slot=run_entry["slot"])
    if raw.get("quiet") is not True:
        _err(errors, "competing_load_unverified", f"{slot_ctx}: quiet is {raw.get('quiet')!r}; competing load not ruled out", slot=run_entry["slot"])

    summary = raw.get("summary")
    fps: float | None = None
    if not isinstance(summary, dict):
        _err(errors, "summary_missing", f"{slot_ctx}: results summary missing", slot=run_entry["slot"])
    else:
        fps_val = summary.get("fps_mean")
        if isinstance(fps_val, bool) or not isinstance(fps_val, (int, float)) or not (fps_val > 0) or fps_val != fps_val or fps_val == float("inf"):
            _err(errors, "fps_invalid", f"{slot_ctx}: summary.fps_mean is not a finite positive number: {fps_val!r}", slot=run_entry["slot"])
        else:
            fps = float(fps_val)
        samples = summary.get("samples")
        if samples is not None and (not _is_int(samples) or samples <= 0):
            _err(errors, "samples_invalid", f"{slot_ctx}: summary.samples is not a positive integer", slot=run_entry["slot"])

    settings = raw.get("settings")
    if not isinstance(settings, dict) or not settings:
        _err(errors, "settings_missing", f"{slot_ctx}: results settings missing", slot=run_entry["slot"])
        settings = {}
    bench_settings: Any = None
    if not settings_path.is_file():
        _err(errors, "bench_settings_missing", f"{slot_ctx}: bench-settings.json missing", slot=run_entry["slot"])
    else:
        settings_parsed = False
        try:
            bench_settings = json.loads(settings_path.read_text(encoding="utf-8"))
            settings_parsed = True
        except Exception as exc:
            _err(errors, "bench_settings_unreadable", f"{slot_ctx}: bench-settings.json cannot be parsed: {exc}", slot=run_entry["slot"])
        if settings_parsed:
            if not isinstance(bench_settings, dict):
                _err(errors, "bench_settings_invalid", f"{slot_ctx}: bench-settings.json is not a JSON object", slot=run_entry["slot"])
            elif bench_settings != settings:
                _err(errors, "settings_copy_mismatch", f"{slot_ctx}: results settings differ from bench-settings.json", slot=run_entry["slot"])

    if settings.get("started_utc") is None:
        _err(errors, "started_utc_missing", f"{slot_ctx}: settings.started_utc missing", slot=run_entry["slot"])
    else:
        try:
            _parse_utc(settings.get("started_utc"), "started_utc_invalid", f"{slot_ctx}: settings.started_utc")
        except CompareError as exc:
            _err(errors, exc.code, exc.message, slot=run_entry["slot"])
    if settings.get("shaders") != "ready":
        _err(errors, "shaders_not_ready", f"{slot_ctx}: settings.shaders is {settings.get('shaders')!r}, not 'ready'", slot=run_entry["slot"])
    if settings.get("pipelines_waiting") != 0:
        _err(errors, "pipelines_waiting", f"{slot_ctx}: settings.pipelines_waiting is {settings.get('pipelines_waiting')!r}, not 0", slot=run_entry["slot"])
    if settings.get("pure") is not counting_info["pure"]:
        _err(errors, "pure_mismatch", f"{slot_ctx}: settings.pure {settings.get('pure')!r} does not match counting method {counting!r}", slot=run_entry["slot"])

    # bench-plan.json is needed both for route-zone validation below and for the
    # full pass/warm-up check after the settings checks.
    route_zone_count: int | None = None
    if plan_path.is_file():
        try:
            bp_pre = json.loads(plan_path.read_text(encoding="utf-8"))
            route_pre = bp_pre.get("route") if isinstance(bp_pre, dict) else None
            parts_pre = route_pre.get("parts") if isinstance(route_pre, dict) else None
            if isinstance(parts_pre, list):
                route_zone_count = len(parts_pre)
        except Exception:
            route_zone_count = None

    canonical = _canonical_settings(settings)
    expected_zones_text = ",".join(str(z) for z in plan_cond["zones"])
    actual_zones_value = settings.get("zones")
    if actual_zones_value is None:
        if route_zone_count is None:
            _err(errors, "zones_unverified", f"{slot_ctx}: settings.zones is absent and route zone count cannot be verified", slot=run_entry["slot"])
        else:
            full_zones_text = ",".join(str(i) for i in range(1, route_zone_count + 1))
            canonical["zones"] = full_zones_text
            if full_zones_text != expected_zones_text:
                _err(errors, "setting_mismatch", f"{slot_ctx}: settings.zones is absent (all {route_zone_count} route zones), expected {expected_zones_text}", slot=run_entry["slot"], key="zones")
    elif not isinstance(actual_zones_value, str) or actual_zones_value != expected_zones_text:
        _err(errors, "setting_mismatch", f"{slot_ctx}: setting zones is {actual_zones_value!r}, expected {expected_zones_text!r}", slot=run_entry["slot"], key="zones")
    if isinstance(plan_cond.get("expected_settings"), dict):
        for key, want, have in _compare_expected_settings(canonical, plan_cond["expected_settings"]):
            _err(errors, "setting_mismatch", f"{slot_ctx}: setting {key} is {have!r}, expected {want!r}", slot=run_entry["slot"], key=key)
    for key in REQUIRED_SAME_PC_FIELDS:
        val = canonical.get(key)
        if not isinstance(val, str) or not val.strip():
            _err(errors, "same_pc_unverified", f"{slot_ctx}: settings.{key} is missing; same-PC condition cannot be verified", slot=run_entry["slot"])

    zones = raw.get("zones")
    if not isinstance(zones, list):
        _err(errors, "zones_missing", f"{slot_ctx}: results zones list missing", slot=run_entry["slot"])
    else:
        for zone in plan_cond["zones"]:
            idx = zone - 1
            z = zones[idx] if idx < len(zones) else None
            zfps = z.get("fps_mean") if isinstance(z, dict) else None
            if isinstance(zfps, bool) or not isinstance(zfps, (int, float)) or not (zfps > 0) or zfps != zfps or zfps == float("inf"):
                _err(errors, "zone_missing", f"{slot_ctx}: measured zone {zone} has no finite positive fps_mean", slot=run_entry["slot"])

    # bench-plan.json: route, warm-up pass and measured passes exactly once.
    if not plan_path.is_file():
        _err(errors, "bench_plan_missing", f"{slot_ctx}: bench-plan.json missing", slot=run_entry["slot"])
    else:
        bp: Any = None
        bp_parsed = False
        try:
            bp = json.loads(plan_path.read_text(encoding="utf-8"))
            bp_parsed = True
        except Exception as exc:
            _err(errors, "bench_plan_unreadable", f"{slot_ctx}: bench-plan.json cannot be parsed: {exc}", slot=run_entry["slot"])
        if bp_parsed and not isinstance(bp, dict):
            _err(errors, "bench_plan_format", f"{slot_ctx}: bench-plan.json is not a JSON object", slot=run_entry["slot"])
        elif isinstance(bp, dict):
            if bp.get("format") != "coroq-virage-plan" or bp.get("version") != 1:
                _err(errors, "bench_plan_format", f"{slot_ctx}: bench-plan.json is not coroq-virage-plan version 1", slot=run_entry["slot"])
            if bp.get("rounds") != 1:
                _err(errors, "bench_plan_rounds", f"{slot_ctx}: bench-plan.json rounds is {bp.get('rounds')!r}, expected 1", slot=run_entry["slot"])
            route_obj = bp.get("route")
            if not isinstance(route_obj, dict) or route_obj.get("name") != plan_cond["route"]:
                _err(errors, "bench_plan_route", f"{slot_ctx}: bench-plan route does not match {plan_cond['route']!r}", slot=run_entry["slot"])
            parts = route_obj.get("parts") if isinstance(route_obj, dict) else None
            if not isinstance(parts, list) or len(parts) < max(plan_cond["zones"]):
                _err(errors, "bench_plan_route_zones", f"{slot_ctx}: bench-plan route parts do not cover requested zones", slot=run_entry["slot"])
            if isinstance(parts, list) and isinstance(zones, list) and len(zones) != len(parts):
                _err(errors, "zones_count_mismatch", f"{slot_ctx}: results zones count {len(zones)} != bench-plan route parts {len(parts)}", slot=run_entry["slot"])
            passes = bp.get("passes")
            if not isinstance(passes, list):
                _err(errors, "bench_plan_passes", f"{slot_ctx}: bench-plan passes missing", slot=run_entry["slot"])
            else:
                expected_passes = []
                for z in plan_cond["zones"]:
                    expected_passes.append((z, True, 0))
                    expected_passes.append((z, False, 1))
                seen_passes = []
                for p in passes:
                    if isinstance(p, dict):
                        seen_passes.append((p.get("zone"), p.get("warmup"), p.get("round")))
                if sorted(seen_passes, key=lambda x: (str(x))) != sorted(expected_passes, key=lambda x: (str(x))):
                    _err(errors, "bench_plan_passes", f"{slot_ctx}: bench-plan passes do not contain exactly one warm-up and one measured pass per zone", slot=run_entry["slot"])

    # cli-marks.json: only automation CLI runs, no busy/overrides/throwaway marks.
    if not marks_path.is_file():
        _err(errors, "marks_missing", f"{slot_ctx}: cli-marks.json missing", slot=run_entry["slot"])
    else:
        marks: Any = None
        marks_parsed = False
        try:
            marks = json.loads(marks_path.read_text(encoding="utf-8"))
            marks_parsed = True
        except Exception as exc:
            _err(errors, "marks_unreadable", f"{slot_ctx}: cli-marks.json cannot be parsed: {exc}", slot=run_entry["slot"])
        if marks_parsed and not isinstance(marks, dict):
            _err(errors, "marks_invalid", f"{slot_ctx}: cli-marks.json is not a JSON object", slot=run_entry["slot"])
        elif isinstance(marks, dict):
            if marks.get("origin") != "cli":
                _err(errors, "mark_origin", f"{slot_ctx}: cli-marks origin is {marks.get('origin')!r}, expected 'cli'", slot=run_entry["slot"])
            if marks.get("automated") is not True:
                _err(errors, "mark_not_automated", f"{slot_ctx}: cli-marks automated is not true", slot=run_entry["slot"])
            if marks.get("sendable") is not False:
                _err(errors, "mark_sendable", f"{slot_ctx}: cli-marks sendable is not false", slot=run_entry["slot"])
            for key in ("throwaway", "driver_busy", "pc_busy", "env_overrides", "prep_incomplete"):
                if marks.get(key) is True:
                    _err(errors, f"mark_{key}", f"{slot_ctx}: cli-marks has disallowed mark {key}=true", slot=run_entry["slot"])

    if prep_path.exists():
        _err(errors, "prep_incomplete", f"{slot_ctx}: bench-prep.json exists (preparation incomplete)", slot=run_entry["slot"])

    # Preflight mods evidence must show zero enabled user mods.
    mods_rel = manifest_entry.get("mods_list")
    mods_enabled: int | None = None
    if not isinstance(mods_rel, str) or not mods_rel:
        _err(errors, "mods_evidence_missing", f"{slot_ctx}: manifest lacks mods_list preflight evidence", slot=run_entry["slot"])
    else:
        mods_path = pathlib.Path(mods_rel)
        if not mods_path.is_absolute():
            mods_path = manifest_dir / mods_path
        if not mods_path.is_file():
            _err(errors, "mods_evidence_missing", f"{slot_ctx}: mods preflight file missing: {mods_path}", slot=run_entry["slot"])
        else:
            declared_mods_sha = manifest_entry.get("mods_list_sha256")
            actual_mods_sha = sha256_file(mods_path)
            if not isinstance(declared_mods_sha, str) or not HEX64_RE.match(declared_mods_sha):
                _err(errors, "manifest_mods_sha_missing", f"{slot_ctx}: manifest lacks a valid 64-hex mods_list_sha256", slot=run_entry["slot"])
            elif declared_mods_sha != actual_mods_sha:
                _err(errors, "mods_evidence_sha_mismatch", f"{slot_ctx}: mods preflight file hash differs from manifest", slot=run_entry["slot"])
            try:
                mods_text = mods_path.read_text(encoding="utf-8")
                mods_enabled = parse_mods_enabled(mods_text)
                if mods_enabled != 0:
                    _err(errors, "mods_not_off", f"{slot_ctx}: {mods_enabled} mod(s) enabled in preflight evidence", slot=run_entry["slot"])
            except (OSError, CompareError) as exc:
                code = exc.code if isinstance(exc, CompareError) else "mods_evidence_unreadable"
                msg = exc.message if isinstance(exc, CompareError) else str(exc)
                _err(errors, code, f"{slot_ctx}: mods preflight evidence invalid: {msg}", slot=run_entry["slot"])

    return {
        "folder": folder_path,
        "raw": raw,
        "settings": settings,
        "canonical": canonical,
        "fps": fps,
        "samples": summary.get("samples") if isinstance(summary, dict) else None,
        "low1": summary.get("low_1pct_fps") if isinstance(summary, dict) else None,
        "started_utc": settings.get("started_utc"),
        "track_sha256": raw.get("track_sha256"),
        "track": raw.get("track"),
        "virage_commit": raw.get("virage_commit"),
        "virage_dll_sha256": raw.get("virage_dll_sha256"),
        "mods_enabled": mods_enabled,
        "results_sha256": actual_results_sha,
    }


def generate_report(plan_path: pathlib.Path, manifest_path: pathlib.Path) -> dict[str, Any]:
    plan_path = pathlib.Path(plan_path)
    manifest_path = pathlib.Path(manifest_path)
    errors: list[dict] = []
    plan = read_json_file(plan_path, "plan_unreadable", "plan")
    try:
        validate_plan(plan)
    except CompareError as exc:
        raise CompareError("invalid_plan", exc.message, details=[exc.as_dict()]) from exc
    manifest = read_json_file(manifest_path, "manifest_unreadable", "manifest")
    if not isinstance(manifest, dict):
        raise CompareError("invalid_manifest", "manifest must be a JSON object")
    if manifest.get("format") != MANIFEST_FORMAT or manifest.get("version") != FORMAT_VERSION:
        _err(errors, "manifest_format", f"manifest must be {MANIFEST_FORMAT!r} version {FORMAT_VERSION}")
    actual_plan_sha = sha256_file(plan_path)
    if manifest.get("plan_sha256") != actual_plan_sha:
        _err(errors, "plan_hash_mismatch", "manifest plan_sha256 does not match the plan file")
    manifest_runs = manifest.get("runs")
    if not isinstance(manifest_runs, list):
        _err(errors, "manifest_runs_missing", "manifest runs must be a list")
        manifest_runs = []
    if len(manifest_runs) != 4:
        _err(errors, "manifest_run_count", f"manifest must contain exactly 4 measured runs; found {len(manifest_runs)}")
    by_slot: dict[int, dict] = {}
    for i, entry in enumerate(manifest_runs, start=1):
        if not isinstance(entry, dict):
            _err(errors, "manifest_entry_invalid", f"manifest run entry {i} is not an object")
            continue
        slot = entry.get("slot")
        if not _is_int(slot) or slot < 1 or slot > 4:
            _err(errors, "manifest_bad_slot", f"manifest run entry {i} has invalid slot {slot!r}")
            continue
        if slot in by_slot:
            _err(errors, "manifest_duplicate_slot", f"manifest contains duplicate slot {slot}")
            continue
        by_slot[slot] = entry

    if plan.get("conditions", {}).get("start") not in BUILDS:
        _err(errors, "plan_start_invalid", "plan conditions.start is invalid")
    elif plan.get("order") and plan["order"][0] != plan["conditions"]["start"]:
        _err(errors, "plan_order_invalid", "plan order does not start with conditions.start")

    normalized: dict[int, dict[str, Any]] = {}
    manifest_dir = manifest_path.parent
    for run in plan["runs"]:
        slot = run["slot"]
        role = run["build"]
        entry = by_slot.get(slot)
        slot_ctx = f"slot {slot} ({role})"
        if entry is None:
            _err(errors, "manifest_slot_missing", f"{slot_ctx}: manifest has no run for this slot", slot=slot)
            continue
        if entry.get("build") != role:
            _err(errors, "manifest_build_order", f"{slot_ctx}: manifest says build {entry.get('build')!r}; expected {role!r} for this slot", slot=slot)
        label = f"slot-{slot}-{role}"
        data = _validate_run_artifacts(
            slot_ctx=slot_ctx, build_role=role, plan=plan,
            run_entry={"slot": slot, "manifest": entry, "label": label},
            manifest_dir=manifest_dir, errors=errors,
        )
        if data is not None:
            normalized[slot] = data

    # Cross-run verification only when all four entries are structurally available.
    if len(normalized) == 4:
        timestamps: list[_dt.datetime | None] = []
        for slot in range(1, 5):
            started = normalized[slot].get("started_utc")
            try:
                timestamps.append(_parse_utc(started, "started_utc_invalid", f"slot {slot} settings.started_utc"))
            except CompareError as exc:
                _err(errors, exc.code, exc.message, slot=slot)
                timestamps.append(None)
        if all(t is not None for t in timestamps):
            for i in range(1, 4):
                if not (timestamps[i - 1] < timestamps[i]):  # type: ignore[operator]
                    _err(errors, "run_order", "raw run start timestamps are not strictly increasing in planned slot order (alternating order not verified)")
                    break

        base_slot = 1
        base_canon = normalized[base_slot]["canonical"]
        for slot in range(2, 5):
            other = normalized[slot]["canonical"]
            keys = sorted(set(base_canon) | set(other))
            for key in keys:
                if base_canon.get(key) != other.get(key):
                    _err(errors, "settings_inconsistent", f"slot {base_slot} and slot {slot} differ in controlled setting {key!r}", slot=slot, key=key)

        for field in ("track", "track_sha256", "virage_commit", "virage_dll_sha256"):
            vals = {slot: normalized[slot].get(field) for slot in range(1, 5)}
            if len(set(vals.values())) != 1:
                _err(errors, f"{field}_inconsistent", f"runs disagree on {field}: {vals}")

        if plan["builds"]["stock"]["build_id"] == plan["builds"]["indica"]["build_id"]:
            _err(errors, "build_id_same", "stock and indica build IDs are identical")

    if errors:
        raise CompareError("report_invalid", f"comparison artifacts are invalid ({len(errors)} error(s))", details=errors)

    # Build the report from the validated, normalized artifacts.
    condition = plan["conditions"]
    runs_out: list[dict[str, Any]] = []
    for slot in range(1, 5):
        data = normalized[slot]
        role = plan["runs"][slot - 1]["build"]
        raw = data["raw"]
        runs_out.append({
            "slot": slot,
            "build": role,
            "build_id": plan["builds"][role]["build_id"],
            "run_folder": str(data["folder"]),
            "started_utc": data["started_utc"],
            "fps_mean": data["fps"],
            "samples": data["samples"],
            "low_1pct_fps": data["low1"],
            "quiet": raw.get("quiet"),
            "contaminated": raw.get("contaminated"),
            "mods_enabled": data["mods_enabled"],
            "results_sha256": data["results_sha256"],
            "mods_list": by_slot[slot].get("mods_list"),
            "mods_list_sha256": by_slot[slot].get("mods_list_sha256"),
            "bench_stdout": by_slot[slot].get("bench_stdout"),
            "bench_stderr": by_slot[slot].get("bench_stderr"),
        })
    fps_by_build: dict[str, list[float]] = {"stock": [], "indica": []}
    for r in runs_out:
        fps_by_build[r["build"]].append(float(r["fps_mean"]))
    summary_builds: dict[str, Any] = {}
    for role in BUILDS:
        vals = fps_by_build[role]
        mean = sum(vals) / len(vals)
        summary_builds[role] = {
            "runs_fps": vals,
            "run_count": len(vals),
            "mean_fps": round(mean, 6),
            "min_fps": min(vals),
            "max_fps": max(vals),
            "spread_pct": round((max(vals) - min(vals)) / mean * 100.0, 6),
        }
    stock_mean = sum(fps_by_build["stock"]) / 2.0
    indica_mean = sum(fps_by_build["indica"]) / 2.0
    delta_fps = indica_mean - stock_mean
    delta_pct = (delta_fps / stock_mean * 100.0) if stock_mean > 0 else 0.0
    all_indica_above = min(fps_by_build["indica"]) > max(fps_by_build["stock"])
    all_indica_below = max(fps_by_build["indica"]) < min(fps_by_build["stock"])
    if all_indica_above:
        ordering = "consistent_indica_above_stock"
    elif all_indica_below:
        ordering = "consistent_indica_below_stock"
    else:
        ordering = "inconsistent_ranges_overlap"
    inconsistent = ordering == "inconsistent_ranges_overlap"
    regression = delta_fps < 0
    flags: list[str] = []
    if inconsistent:
        flags.append("inconsistent_results")
    if regression:
        flags.append("possible_regression_vs_stock")
    requires_review = bool(flags)

    first_settings = normalized[1]["settings"]
    controlled = normalized[1]["canonical"]
    report = {
        "format": REPORT_FORMAT,
        "version": FORMAT_VERSION,
        "tool_version": TOOL_VERSION,
        "generated_utc": utc_now_text(),
        "status": "VALID",
        "label": plan.get("label"),
        "plan_sha256": sha256_file(plan_path),
        "manifest_sha256": sha256_file(manifest_path),
        "builds": {
            role: {
                "build_id": plan["builds"][role]["build_id"],
                "launcher_version": plan["builds"][role]["launcher_version"],
                "identity": plan["builds"][role]["identity"],
                "install_dir": plan["builds"][role]["install_dir"],
                "profile_dir": plan["builds"][role]["profile_dir"],
            } for role in BUILDS
        },
        "conditions": {
            "game": condition["game"],
            "route": condition["route"],
            "zones": condition["zones"],
            "console": condition["console"],
            "warmup_pass": condition["warmup_pass"],
            "counting_method": condition["counting_method"],
            "order": plan["order"],
            "mods": "off (preflight coroq-cli mods list enabled=0 per run; coroq-cli bench sets user mods, script hooks and QoL add-ons aside for the run)",
            "cache": condition["cache"],
            "load": condition["load"],
            "expected_settings": condition["expected_settings"],
            "observed_controlled_settings": controlled,
            "observed_full_settings": first_settings,
            "same_pc": {k: controlled[k] for k in REQUIRED_SAME_PC_FIELDS},
            "track_sha256": normalized[1]["track_sha256"],
            "virage_commit": normalized[1]["virage_commit"],
            "virage_dll_sha256": normalized[1]["virage_dll_sha256"],
        },
        "evidence_root": str(manifest_path.parent),
        "runs": runs_out,
        "summary": {
            "stock": summary_builds["stock"],
            "indica": summary_builds["indica"],
            "delta_fps_indica_minus_stock": round(delta_fps, 6),
            "delta_pct_vs_stock": round(delta_pct, 4),
            "ordering": ordering,
            "inconsistent": inconsistent,
            "possible_regression_vs_stock": regression,
            "review_flags": flags,
            "requires_explicit_review": requires_review,
            "auto_repeats": False,
            "repeat_policy": "No automatic repeats. Any repeat needs an explicit recorded decision and reason; inconsistent/regressing results are flagged and held for explicit review before user testing.",
        },
    }
    return report


def format_report_text(report: dict[str, Any]) -> str:
    s = report["summary"]
    lines = [
        f"VIrage comparison report: {report.get('label') or ''}",
        f"status: {report['status']}; requires_explicit_review={str(s['requires_explicit_review']).lower()}",
    ]
    if s["review_flags"]:
        lines.append("review flags: " + ", ".join(s["review_flags"]))
    lines.append("builds:")
    for role in BUILDS:
        b = report["builds"][role]
        lines.append(f"  {role}: build_id={b['build_id']} launcher={b['launcher_version']} cli_sha256={b['identity']['cli']['sha256']}")
    c = report["conditions"]
    lines.append(
        "conditions: route={route} zones={zones} console={console} warmup_pass={warm} counting={counting} mods=off FG={fg} resolution={res} order={order}".format(
            route=c["route"], zones=",".join(str(z) for z in c["zones"]), console=c["console"],
            warm="true" if c["warmup_pass"] else "false", counting=c["counting_method"],
            fg=c["observed_controlled_settings"].get("frame_generation"),
            res=c["observed_controlled_settings"].get("resolution"),
            order=",".join(c["order"]),
        )
    )
    lines.append(f"cache condition: {c['cache']}")
    lines.append(f"load condition: {c['load']}")
    lines.append("runs:")
    for r in report["runs"]:
        lines.append(
            f"  [{r['slot']}] {r['build']} started={r['started_utc']} fps_mean={float(r['fps_mean']):.3f} mods_enabled={r['mods_enabled']} folder={r['run_folder']}"
        )
    lines.append("result:")
    for role in BUILDS:
        b = s[role]
        vals = " / ".join(f"{v:.3f}" for v in b["runs_fps"])
        lines.append(f"  {role}: runs [{vals}] mean={b['mean_fps']:.3f} fps spread={b['spread_pct']:.2f}%")
    lines.append(f"  indica vs stock: {s['delta_pct_vs_stock']:+.2f}% ({s['delta_fps_indica_minus_stock']:+.3f} fps); ordering={s['ordering']}")
    lines.append(
        "disposition: " + ("HOLD_FOR_EXPLICIT_REVIEW" if s["requires_explicit_review"] else "READY_FOR_EXPLICIT_REVIEW")
        + "; no automatic repeats; no automatic pass/fail threshold."
    )
    return "\n".join(lines)


def format_plan_text(plan: dict[str, Any]) -> str:
    lines = [f"VIrage comparison plan: {plan.get('label') or ''}", f"generated: {plan['generated_utc']}"]
    for role in BUILDS:
        b = plan["builds"][role]
        lines.append(f"build {role}: build_id={b['build_id']} launcher={b['launcher_version']} cli={b['cli_abs']} cli_sha256={b['identity']['cli']['sha256']}")
    c = plan["conditions"]
    lines.append(
        f"conditions: route={c['route']} zones={','.join(str(z) for z in c['zones'])} console={c['console']} warmup_pass=true "
        f"counting={c['counting_method']} mods=off start={c['start']} order={','.join(plan['order'])}"
    )
    lines.append(f"cache: {c['cache']}")
    lines.append(f"load: {c['load']}")
    for run in plan["runs"]:
        lines.append(f"slot {run['slot']} [{run['build']}] preflight: {' '.join(run['preflight_command'])}")
        lines.append(f"slot {run['slot']} [{run['build']}] command: {' '.join(run['command'])} (env {json.dumps(run['env'], sort_keys=True)})")
    lines.append("policy: 2 measured runs per build, 4 total, strict alternating order, no automatic repeats; dry-run creates no files and starts no processes")
    return "\n".join(lines)


def format_errors_text(err: CompareError) -> str:
    lines = [f"error[{err.code}]: {err.message}"]
    details = err.details
    if isinstance(details, list):
        for item in details:
            if isinstance(item, dict):
                extra = f" (slot={item.get('slot')})" if "slot" in item else ""
                lines.append(f"  - [{item.get('code', 'error')}] {item.get('message', '')}{extra}")
            else:
                lines.append(f"  - {item}")
    elif details is not None:
        lines.append(f"  details: {json.dumps(details, ensure_ascii=False)}")
    return "\n".join(lines)


def _load_spec(path: pathlib.Path) -> Any:
    return read_json_file(path, "spec_unreadable", "spec")


def _cmd_plan(args: argparse.Namespace) -> int:
    spec = _load_spec(pathlib.Path(args.spec))
    plan = build_plan(spec)
    if args.out:
        write_json_file(pathlib.Path(args.out), plan)
    if args.json:
        print(json.dumps(plan, ensure_ascii=False, indent=2))
    else:
        print(format_plan_text(plan))
    return 0


def _cmd_run(args: argparse.Namespace) -> int:
    plan_path = pathlib.Path(args.plan)
    plan = validate_plan(read_json_file(plan_path, "plan_unreadable", "plan"))
    if not args.execute:
        if args.work_dir:
            raise CompareError("dry_run_work_dir", "--work-dir is only used with --execute; dry-run writes nothing", exit_code=2)
        if args.json:
            print(json.dumps({"mode": "dry_run", "executed": False, "plan": plan}, ensure_ascii=False, indent=2))
        else:
            print("DRY RUN: 0 commands executed; no files written.")
            print(format_plan_text(plan))
        return 0
    if not args.work_dir:
        raise CompareError("work_dir_required", "--execute requires --work-dir for logs and run-manifest.json", exit_code=2)
    manifest = execute_plan(plan, plan_path, pathlib.Path(args.work_dir), timeout_s=args.timeout_s)
    if args.json:
        print(json.dumps(manifest, ensure_ascii=False, indent=2))
    else:
        print(f"Executed 4 measured runs; manifest: {pathlib.Path(args.work_dir) / 'run-manifest.json'}")
    return 0


def _cmd_report(args: argparse.Namespace) -> int:
    report = generate_report(pathlib.Path(args.plan), pathlib.Path(args.manifest))
    if args.json_out:
        write_json_file(pathlib.Path(args.json_out), report)
    if args.text_out:
        out = pathlib.Path(args.text_out)
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(format_report_text(report) + "\n", encoding="utf-8", newline="\n")
    if args.json:
        print(json.dumps(report, ensure_ascii=False, indent=2))
    else:
        print(format_report_text(report))
    return 0


def main(argv: Sequence[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="VIrage stock-vs-Indica comparison planner, guarded runner and report validator")
    sub = ap.add_subparsers(dest="command", required=True)

    p = sub.add_parser("plan", help="validate an offline spec and write a dry-run plan; starts nothing")
    p.add_argument("--spec", required=True)
    p.add_argument("--out", help="write the plan JSON here (optional)")
    p.add_argument("--json", action="store_true")

    p = sub.add_parser("run", help="dry-run a plan by default; --execute runs the four guarded coroq-cli commands")
    p.add_argument("--plan", required=True)
    p.add_argument("--execute", action="store_true", help="explicitly run the four commands (requires an approved PC-free window)")
    p.add_argument("--work-dir", help="empty/absent evidence folder for logs and run-manifest.json (only with --execute)")
    p.add_argument("--timeout-s", type=int, default=3600, help="per-benchmark timeout in seconds (30-14400; default 3600)")
    p.add_argument("--json", action="store_true")

    p = sub.add_parser("report", help="validate four raw runs and compute means/delta/review flags")
    p.add_argument("--plan", required=True)
    p.add_argument("--manifest", required=True)
    p.add_argument("--json", action="store_true")
    p.add_argument("--json-out")
    p.add_argument("--text-out")

    args = ap.parse_args(argv)
    try:
        if args.command == "plan":
            return _cmd_plan(args)
        if args.command == "run":
            return _cmd_run(args)
        if args.command == "report":
            return _cmd_report(args)
        raise CompareError("bad_command", "unknown command", exit_code=2)
    except CompareError as exc:
        print(format_errors_text(exc), file=sys.stderr)
        return exc.exit_code
    except OSError as exc:
        print(f"error[io_error]: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
