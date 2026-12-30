#!/usr/bin/env python3
"""Synthetic tests for tools/indica-virage-compare.

All fixtures are disposable temporary files. No benchmark, game, launcher window,
engine, real profile, real save, network or live build is touched or executed.
"""
from __future__ import annotations

import contextlib
import copy
import datetime as dt
import importlib.util
import io
import json
import os
import pathlib
import tempfile
import unittest
from unittest import mock

HERE = pathlib.Path(__file__).resolve().parent
SCRIPT = HERE / "indica_virage_compare.py"
_spec = importlib.util.spec_from_file_location("indica_virage_compare", SCRIPT)
mod = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(mod)

ZONES = [1, 2, 3, 4, 5, 6]
ROUTE = "virage-reference"
TRACK_SHA = "a" * 64
VIRAGE_SHA = "b" * 64
VIRAGE_COMMIT = "18d6a998f0f6"


def write_text(path: pathlib.Path, text: str) -> pathlib.Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8", newline="\n")
    return path


def write_json(path: pathlib.Path, doc) -> pathlib.Path:
    return write_text(path, json.dumps(doc, ensure_ascii=False, indent=2) + "\n")


def read_json(path: pathlib.Path):
    return json.loads(path.read_text(encoding="utf-8"))


def stamp(slot: int, *, hour: int = 10, minute: int = 0) -> str:
    # Seven fractional digits as written by .NET's round-trip "o" format.
    t = dt.datetime(2026, 12, 26, hour, minute, 0, tzinfo=dt.timezone.utc) + dt.timedelta(minutes=slot - 1)
    return t.strftime("%Y-%m-%dT%H:%M:%S") + ".1234567Z"


class Fixture:
    """Synthetic file builders; root is supplied by ComparisonFixture.setUp."""

    def make_builds(self):
        dirs = {}
        for role, version in (("stock", "1.5.1"), ("indica", "0.4.0-test")):
            d = self.root / f"build-{role}"
            write_text(d / "coroq-cli.exe", f"synthetic-{role}-cli-{version}\n")
            write_text(d / "native/benchmark/virage/virage.dll", f"synthetic-virage-{role}\n")
            write_text(d / "coroq-files.json", json.dumps({"role": role, "version": version}) + "\n")
            (self.root / f"profile-{role}").mkdir(parents=True, exist_ok=True)
            dirs[role] = d
        return dirs

    def make_spec(self, builds=None, **condition_overrides):
        builds = builds or self.make_builds()
        cond = {
            "game": "Grand Theft Auto VI",
            "route": ROUTE,
            "zones": list(ZONES),
            "console": "series-x",
            "warmup_pass": True,
            "counting_method": "engine_presents",
            "mods": "off",
            "cache": "prepared shaders; one warm-up lap per run; comparable caches on the same PC",
            "load": "no competing load; quiet=true for every run",
            "start": "stock",
            "expected_settings": {
                "resolution": "2560x1440",
                "upscaler": "dlss",
                "upscaler_mode": "quality",
                "frame_generation": "2x",
                "frame_multiplier": 2,
                "frame_generator": "dlss",
                "ray_tracing": "default",
                "reflex": "on",
                "frame_rate_cap": None,
            },
        }
        for key, value in condition_overrides.items():
            cond[key] = value
        return {
            "format": "indica-virage-comparison-spec",
            "version": 1,
            "label": "synthetic controlled comparison",
            "builds": {
                "stock": {
                    "build_id": "stock-build-20261226",
                    "launcher_version": "1.5.1",
                    "install_dir": str(builds["stock"]),
                    "profile_dir": str(self.root / "profile-stock"),
                    "cli": "coroq-cli.exe",
                    "identity_files": ["native/benchmark/virage/virage.dll", "coroq-files.json"],
                },
                "indica": {
                    "build_id": "indica-build-20261226",
                    "launcher_version": "0.4.0-test",
                    "install_dir": str(builds["indica"]),
                    "profile_dir": str(self.root / "profile-indica"),
                    "cli": "coroq-cli.exe",
                    "identity_files": ["native/benchmark/virage/virage.dll", "coroq-files.json"],
                },
            },
            "conditions": cond,
        }

    def settings_for(self, *, slot: int, role: str, launcher_version: str, pure: bool = False) -> dict:
        s = {
            "started_utc": stamp(slot),
            "launcher": launcher_version,
            "engine": f"engine-{role}-commit",
            "console": "series-x",
            "resolution": "2560x1440",
            "upscaler": "dlss",
            "upscaler_mode": "quality",
            "frame_generation": "2x",
            "frame_multiplier": 2,
            "frame_generator": "dlss",
            "ray_tracing": "default",
            "reflex": "on",
            "frame_rate_cap": None,
            "pure": pure,
            "warmup_pass": True,
            "gpu": "Synthetic GPU 16GB",
            "gpu_driver": "1.2.3.4",
            "shaders": "ready",
            "pipelines_total": 123,
            "pipelines_prepared": 123,
            "pipelines_waiting": 0,
            "route": ROUTE,
            "zones": ",".join(str(z) for z in ZONES),
        }
        return s

    def results_for(self, settings: dict, fps: float, *, counting: str = "engine_presents") -> dict:
        if counting == "hook":
            frame_source = "virage.dll DXGI Present/Present1 vtable, dominant swap chain (frame generation's pictures not told apart)"
            frame_file = "presents-hook.csv"
        else:
            frame_source = "engine presents (generated frames left out of frame times)"
            frame_file = "presents.csv"
        summary = {
            "samples": 1200,
            "fps_mean": fps,
            "frametime_p50_ms": 1000.0 / fps,
            "frametime_p95_ms": 1000.0 / fps * 1.05,
            "frametime_p99_ms": 1000.0 / fps * 1.1,
            "displayed_fps": fps if settings.get("frame_generation") == "off" else fps * 2.0,
            "generated_fps": 0.0 if settings.get("frame_generation") == "off" else fps,
            "frames_over_100ms": 0,
            "worst_frame_ms": 1000.0 / fps * 1.2,
            "low_1pct_fps": fps * 0.9,
            "driver_background_cores": 0.0,
            "background_cpu_percent": 0.0,
        }
        zones = [{"samples": 200, "fps_mean": fps + (i - 2) * 0.1} for i in range(len(ZONES))]
        return {
            "format": "coroq-virage-results",
            "version": 2,
            "frame_source": frame_source,
            "frame_file": frame_file,
            "track": ROUTE,
            "route": ROUTE,
            "track_sha256": TRACK_SHA,
            "virage_commit": VIRAGE_COMMIT,
            "virage_dll_sha256": VIRAGE_SHA,
            "launcher": settings["launcher"],
            "status": "complete",
            "failure": None,
            "warmup_pass": True,
            "quiet": True,
            "contaminated": False,
            "settings": settings,
            "timing": {"duration_seconds": 500.0},
            "summary": summary,
            "fps_mean_of_zones": fps,
            "zones": zones,
            "origin": {"kind": "cli", "automated": True},
        }

    def bench_plan(self, *, route: str = ROUTE, missing_warmup: bool = False, rounds: int = 1, zones=ZONES) -> dict:
        passes = []
        for z in zones:
            if not missing_warmup:
                passes.append({"zone": z, "warmup": True, "round": 0})
            passes.append({"zone": z, "warmup": False, "round": 1})
        return {
            "format": "coroq-virage-plan",
            "version": 1,
            "rounds": rounds,
            "route": {
                "name": route,
                "track": route,
                "parts": [{"part": f"zone-{i}", "seconds": 60, "start": "0 0 0"} for i in range(1, len(ZONES) + 1)],
            },
            "passes": passes,
        }

    def write_run_folder(self, folder: pathlib.Path, settings: dict, fps: float, *, counting: str = "engine_presents",
                         bench_plan: dict | None = None, marks: dict | None = None) -> pathlib.Path:
        folder.mkdir(parents=True, exist_ok=True)
        write_json(folder / "bench-settings.json", settings)
        write_json(folder / "results.json", self.results_for(settings, fps, counting=counting))
        write_json(folder / "bench-plan.json", bench_plan or self.bench_plan())
        write_json(folder / "cli-marks.json", marks or {"origin": "cli", "automated": True, "job_id": None, "sendable": False})
        return folder

    def mods_text(self, enabled: int = 0) -> str:
        return json.dumps({"event": "result", "schema": 1, "command": "mods", "mods": enabled, "enabled": enabled, "own_lists": []}) + "\n"


class ComparisonFixture(Fixture, unittest.TestCase):
    def setUp(self):
        self.td = tempfile.TemporaryDirectory(prefix="indica-virage-")
        self.root = pathlib.Path(self.td.name)
        self.addCleanup(self.td.cleanup)

    def build(self, *, spec=None, fps=None, start=None, counting="engine_presents", mutate_spec=None, plan_now=None):
        spec = spec or self.make_spec(**({"start": start} if start else {}))
        if mutate_spec:
            mutate_spec(spec)
        plan = mod.build_plan(spec, now=plan_now or "2026-12-26T12:00:00Z")
        plan_path = self.root / "evidence" / "plan.json"
        write_json(plan_path, plan)
        fps = fps or {"stock": [50.0, 49.0], "indica": [55.0, 54.0]}
        counts = {"stock": 0, "indica": 0}
        evidence = plan_path.parent
        entries = []
        folders = {}
        for slot, role in enumerate(plan["order"], start=1):
            idx = counts[role]
            counts[role] += 1
            version = plan["builds"][role]["launcher_version"]
            settings = self.settings_for(slot=slot, role=role, launcher_version=version, pure=(counting == "hook"))
            folder = evidence / f"slot-{slot}"
            self.write_run_folder(folder, settings, fps[role][idx], counting=counting)
            folders[slot] = folder
            mods_path = evidence / "mods" / f"slot-{slot}.jsonl"
            write_text(mods_path, self.mods_text(0))
            entries.append({
                "slot": slot,
                "build": role,
                "build_id": plan["builds"][role]["build_id"],
                "folder": folder.relative_to(evidence).as_posix(),
                "mods_list": mods_path.relative_to(evidence).as_posix(),
                "mods_list_sha256": mod.sha256_file(mods_path),
                "bench_stdout": f"slot-{slot}-bench.stdout.jsonl",
                "bench_stderr": f"slot-{slot}-bench.stderr.log",
                "cli_exit": 0,
                "started_utc": settings["started_utc"],
                "results_sha256": mod.sha256_file(folder / "results.json"),
            })
        manifest = {
            "format": "indica-virage-run-manifest",
            "version": 1,
            "tool_version": mod.TOOL_VERSION,
            "created_utc": "2026-12-26T12:05:00Z",
            "plan_sha256": mod.sha256_file(plan_path),
            "runs": entries,
        }
        manifest_path = evidence / "run-manifest.json"
        write_json(manifest_path, manifest)
        return {
            "spec": spec, "plan": plan, "plan_path": plan_path,
            "manifest": manifest, "manifest_path": manifest_path,
            "evidence": evidence, "folders": folders, "fps": fps, "counting": counting,
        }

    def save_manifest(self, ctx):
        write_json(ctx["manifest_path"], ctx["manifest"])

    def refresh_hashes(self, ctx, slot: int):
        entry = ctx["manifest"]["runs"][slot - 1]
        folder = self.evidence_path(ctx, entry["folder"])
        mods_path = self.evidence_path(ctx, entry["mods_list"])
        entry["results_sha256"] = mod.sha256_file(folder / "results.json")
        entry["mods_list_sha256"] = mod.sha256_file(mods_path)

    @staticmethod
    def evidence_path(ctx, rel: str) -> pathlib.Path:
        p = pathlib.Path(rel)
        return p if p.is_absolute() else ctx["manifest_path"].parent / p

    def mutate_run(self, ctx, slot: int, *, results_fn=None, bench_settings_fn=None, plan_fn=None,
                   marks_fn=None, mods_fn=None, refresh=True):
        entry = ctx["manifest"]["runs"][slot - 1]
        folder = self.evidence_path(ctx, entry["folder"])
        if results_fn:
            res = read_json(folder / "results.json")
            new = results_fn(res)
            if new is not None:
                res = new
            write_json(folder / "results.json", res)
        if bench_settings_fn:
            s = read_json(folder / "bench-settings.json")
            new = bench_settings_fn(s)
            if new is not None:
                s = new
            write_json(folder / "bench-settings.json", s)
        if plan_fn:
            p = read_json(folder / "bench-plan.json")
            new = plan_fn(p)
            if new is not None:
                p = new
            write_json(folder / "bench-plan.json", p)
        if marks_fn:
            m = read_json(folder / "cli-marks.json")
            new = marks_fn(m)
            if new is not None:
                m = new
            write_json(folder / "cli-marks.json", m)
        if mods_fn:
            mods_path = self.evidence_path(ctx, entry["mods_list"])
            old = mods_path.read_text(encoding="utf-8")
            new = mods_fn(old)
            mods_path.write_text(new, encoding="utf-8", newline="\n")
        if refresh:
            self.refresh_hashes(ctx, slot)
            self.save_manifest(ctx)


class PlanTests(ComparisonFixture, unittest.TestCase):
    def test_plan_alternates_and_builds_four_commands(self):
        spec = self.make_spec()
        plan = mod.build_plan(spec, now="2026-12-26T12:00:00Z")
        self.assertEqual(plan["format"], mod.PLAN_FORMAT)
        self.assertEqual(plan["version"], 1)
        self.assertEqual(plan["order"], ["stock", "indica", "stock", "indica"])
        self.assertEqual(len(plan["runs"]), 4)
        self.assertEqual([r["build"] for r in plan["runs"]], ["stock", "indica", "stock", "indica"])
        self.assertFalse(plan["policy"]["auto_repeats"])
        for role in ("stock", "indica"):
            b = plan["builds"][role]
            self.assertEqual(b["build_id"], spec["builds"][role]["build_id"])
            self.assertEqual(b["identity"]["cli"]["sha256"], mod.sha256_file(pathlib.Path(b["cli_abs"])))
            self.assertEqual(b["identity"]["files"]["coroq-files.json"]["sha256"], mod.sha256_file(pathlib.Path(b["install_dir"]) / "coroq-files.json"))
        for run in plan["runs"]:
            cmd = run["command"]
            self.assertEqual(cmd[1:3], ["bench", "Grand Theft Auto VI"])
            self.assertEqual(cmd[cmd.index("--zones") + 1], "1,2,3,4,5,6")
            self.assertIn("--warm", cmd)
            self.assertEqual(cmd[cmd.index("--console") + 1], "series-x")
            self.assertIn("--json", cmd)
            self.assertEqual(run["env"], {"COROQ_BENCH_ROUTE": ROUTE})
            self.assertEqual(run["preflight_command"][1:], ["mods", "list", "--json"])
            self.assertEqual(cmd[0], plan["builds"][run["build"]]["cli_abs"])
        self.assertEqual(plan["conditions"]["expected_settings"]["pure"], False)
        self.assertEqual(plan["conditions"]["expected_settings"]["warmup_pass"], True)
        self.assertEqual(plan["conditions"]["expected_settings"]["console"], "series-x")
        self.assertEqual(plan["conditions"]["expected_settings"]["route"], ROUTE)
        self.assertEqual(plan["conditions"]["zones"], ZONES)
        self.assertNotIn("zones", plan["conditions"]["expected_settings"])

    def test_plan_start_indica_still_strictly_alternates(self):
        spec = self.make_spec(start="indica")
        plan = mod.build_plan(spec)
        self.assertEqual(plan["order"], ["indica", "stock", "indica", "stock"])
        self.assertEqual(plan["runs"][0]["build"], "indica")
        self.assertIn("build-indica", plan["runs"][0]["command"][0])
        self.assertIn("build-stock", plan["runs"][1]["command"][0])

    def test_plan_cli_and_dry_run_write(self):
        spec_path = write_json(self.root / "spec.json", self.make_spec())
        out_path = self.root / "out" / "plan.json"
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf), contextlib.redirect_stderr(io.StringIO()):
            rc = mod.main(["plan", "--spec", str(spec_path), "--out", str(out_path)])
        self.assertEqual(rc, 0)
        self.assertIn("VIrage comparison plan", buf.getvalue())
        plan = read_json(out_path)
        self.assertEqual(plan["order"], ["stock", "indica", "stock", "indica"])
        dry = io.StringIO()
        with contextlib.redirect_stdout(dry), contextlib.redirect_stderr(io.StringIO()):
            rc = mod.main(["run", "--plan", str(out_path)])
        self.assertEqual(rc, 0)
        self.assertIn("DRY RUN: 0 commands executed", dry.getvalue())
        self.assertIn("slot 1 [stock] command", dry.getvalue())
        err = io.StringIO()
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(err):
            rc = mod.main(["run", "--plan", str(out_path), "--execute"])
        self.assertEqual(rc, 2)
        self.assertIn("work_dir_required", err.getvalue())

    def test_spec_validation_errors(self):
        base = self.make_spec()
        build_dirs = {r: pathlib.Path(base["builds"][r]["install_dir"]) for r in ("stock", "indica")}

        def expect(code, mutate):
            s = copy.deepcopy(base)
            mutate(s)
            with self.assertRaises(mod.CompareError) as cm:
                mod.build_plan(s)
            self.assertEqual(cm.exception.code, code, cm.exception.message)

        expect("spec_bad_format", lambda s: s.update(format="other"))
        expect("spec_bad_version", lambda s: s.update(version=2))
        expect("spec_bad_version", lambda s: s.update(version=True))
        expect("spec_bad_builds", lambda s: s.update(builds={"stock": s["builds"]["stock"]}))
        expect("spec_same_build_id", lambda s: s["builds"]["indica"].update(build_id=s["builds"]["stock"]["build_id"]))
        expect("spec_same_build_dir", lambda s: s["builds"]["indica"].update(install_dir=s["builds"]["stock"]["install_dir"]))
        expect("spec_bad_builds", lambda s: s["builds"]["stock"].update(build_id="bad id with spaces"))
        expect("spec_bad_builds", lambda s: s["builds"]["stock"].update(cli="../escape.exe"))
        expect("spec_bad_builds", lambda s: s["builds"]["stock"].update(profile_dir="relative/profile"))
        expect("spec_bad_builds", lambda s: s["builds"]["stock"].update(profile_dir=str(self.root / "missing-profile")))
        expect("spec_same_profile_dir", lambda s: s["builds"]["indica"].update(profile_dir=s["builds"]["stock"]["profile_dir"]))
        expect("spec_bad_conditions", lambda s: s["conditions"].update(warmup_pass=False))
        expect("spec_bad_conditions", lambda s: s["conditions"].update(counting_method="average"))
        expect("spec_bad_conditions", lambda s: s["conditions"].update(mods="on"))
        expect("spec_bad_conditions", lambda s: s["conditions"].update(console="switch"))
        expect("spec_bad_conditions", lambda s: s["conditions"].update(route="Bad Route"))
        for unsupported in ("virage-reference-1", "varied-weather-1", "atlantic"):
            expect("spec_bad_conditions", lambda s, r=unsupported: s["conditions"].update(route=r))
        expect("spec_bad_conditions", lambda s: s["conditions"].update(game="-1"))
        expect("spec_bad_zones", lambda s: s["conditions"].update(zones=[1, 1]))
        expect("spec_bad_zones", lambda s: s["conditions"].update(zones=[0, 1]))
        expect("spec_bad_zones", lambda s: s["conditions"].update(zones=[1, 17]))
        expect("spec_bad_zones", lambda s: s["conditions"].update(zones=[]))
        expect("spec_bad_conditions", lambda s: s["conditions"].update(start="other"))
        expect("spec_bad_settings", lambda s: s["conditions"]["expected_settings"].pop("resolution"))
        expect("spec_bad_settings", lambda s: s["conditions"]["expected_settings"].update({"console": "series-x"}))
        expect("spec_bad_settings", lambda s: s["conditions"]["expected_settings"].update(frame_generation="off"))
        expect("spec_bad_settings", lambda s: s["conditions"]["expected_settings"].update(upscaler="off"))
        expect("spec_bad_settings", lambda s: s["conditions"]["expected_settings"].update(frame_multiplier="2x"))
        expect("spec_bad_settings", lambda s: s["conditions"]["expected_settings"].update(frame_rate_cap="60"))
        expect("spec_bad_label", lambda s: s.update(label=""))
        expect("spec_bad_label", lambda s: s.update(label="bad\nlabel"))

        # The real user's Indica folders are never accepted as isolated profiles.
        real_appdata = self.root / "real-appdata"
        real_indica = real_appdata / "Indica"
        real_indica.mkdir(parents=True, exist_ok=True)
        with mock.patch.dict(os.environ, {"APPDATA": str(real_appdata)}):
            s = copy.deepcopy(base)
            s["builds"]["stock"]["profile_dir"] = str(real_indica)
            with self.assertRaises(mod.CompareError) as cm:
                mod.build_plan(s)
            self.assertEqual(cm.exception.code, "spec_bad_builds")

        # Build filesystem validation happens when building the plan.
        s = copy.deepcopy(base)
        s["builds"]["stock"]["install_dir"] = str(self.root / "missing-build")
        with self.assertRaises(mod.CompareError) as cm:
            mod.build_plan(s)
        self.assertEqual(cm.exception.code, "build_dir_missing")
        s = copy.deepcopy(base)
        s["builds"]["stock"]["cli"] = "missing-cli.exe"
        with self.assertRaises(mod.CompareError) as cm:
            mod.build_plan(s)
        self.assertEqual(cm.exception.code, "build_cli_missing")
        s = copy.deepcopy(base)
        s["builds"]["stock"]["identity_files"] = ["missing.bin"]
        with self.assertRaises(mod.CompareError) as cm:
            mod.build_plan(s)
        self.assertEqual(cm.exception.code, "build_identity_file_missing")

        # FG off accepts null generator/multiplier; upscaler off accepts null mode.
        s = copy.deepcopy(base)
        s["conditions"]["expected_settings"].update(frame_generation="off", frame_multiplier=None, frame_generator=None)
        p = mod.build_plan(s)
        self.assertEqual(p["conditions"]["expected_settings"]["frame_generation"], "off")
        s = copy.deepcopy(base)
        s["conditions"]["expected_settings"].update(upscaler="off", upscaler_mode=None)
        p = mod.build_plan(s)
        self.assertEqual(p["conditions"]["expected_settings"]["upscaler"], "off")

    def test_validate_plan_rejects_tampered_fields(self):
        valid = mod.build_plan(self.make_spec())
        cases = [
            ("command game", lambda p: p["runs"][0]["command"].__setitem__(2, "Other Game")),
            ("command extra flag", lambda p: p["runs"][0]["command"].append("--profile")),
            ("command zones", lambda p: p["runs"][0]["command"].__setitem__(p["runs"][0]["command"].index("--zones") + 1, "1,2")),
            ("preflight wrong", lambda p: p["runs"][0].__setitem__("preflight_command", [p["runs"][0]["preflight_command"][0], "bench", "--json"])),
            ("env extra key", lambda p: p["runs"][0]["env"].__setitem__("COROQ_MODS", "user.dll")),
            ("env route wrong", lambda p: p["runs"][0]["env"].__setitem__("COROQ_BENCH_ROUTE", "atlantic")),
            ("run profile_dir wrong", lambda p: p["runs"][0].__setitem__("profile_dir", p["builds"]["indica"]["profile_dir"])),
            ("run isolation profile wrong", lambda p: p["runs"][0]["isolation_env"].__setitem__("COROQ_PROFILE_DIR", p["builds"]["indica"]["profile_dir"])),
            ("run isolation updates wrong", lambda p: p["runs"][0]["isolation_env"].__setitem__("COROQ_LAUNCHER_UPDATES", "1")),
            ("plan same profile_dir", lambda p: p["builds"]["indica"].__setitem__("profile_dir", p["builds"]["stock"]["profile_dir"])),
            ("plan relative profile_dir", lambda p: p["builds"]["stock"].__setitem__("profile_dir", "relative/profile")),
            ("expected missing resolution", lambda p: p["conditions"]["expected_settings"].pop("resolution")),
            ("expected altered pure", lambda p: p["conditions"]["expected_settings"].__setitem__("pure", True)),
            ("expected missing derived console", lambda p: p["conditions"]["expected_settings"].pop("console")),
            ("declared mismatch", lambda p: p["conditions"]["declared_settings"].__setitem__("resolution", "1920x1080")),
            ("declared reserved key", lambda p: p["conditions"]["declared_settings"].__setitem__("console", "series-s")),
            ("conditions route unsupported", lambda p: p["conditions"].__setitem__("route", "virage-reference-1")),
            ("zones unsorted", lambda p: p["conditions"].__setitem__("zones", [2, 1, 3, 4, 5, 6])),
            ("zones duplicate", lambda p: p["conditions"].__setitem__("zones", [1, 1, 2, 3, 4, 5, 6])),
        ]
        for label, mutate in cases:
            with self.subTest(label=label):
                p = copy.deepcopy(valid)
                mutate(p)
                with self.assertRaises(mod.CompareError) as cm:
                    mod.validate_plan(p)
                self.assertEqual(cm.exception.code, "invalid_plan", f"{label}: {cm.exception.message}")

    def test_cli_reports_structured_error(self):
        spec_path = self.root / "bad-spec.json"
        write_text(spec_path, "{not json")
        err = io.StringIO()
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(err):
            rc = mod.main(["plan", "--spec", str(spec_path)])
        self.assertEqual(rc, 1)
        self.assertIn("error[spec_unreadable]", err.getvalue())


class ReportTests(ComparisonFixture, unittest.TestCase):
    def report_error_codes(self, ctx):
        with self.assertRaises(mod.CompareError) as cm:
            mod.generate_report(ctx["plan_path"], ctx["manifest_path"])
        exc = cm.exception
        self.assertEqual(exc.code, "report_invalid", exc.message)
        self.assertIsInstance(exc.details, list)
        return [e["code"] for e in exc.details], exc.details

    def assert_invalid(self, ctx, expected_code):
        codes, details = self.report_error_codes(ctx)
        self.assertIn(expected_code, codes, f"expected {expected_code} in {details}")
        return codes, details

    def test_valid_consistent_indica_above(self):
        ctx = self.build()
        report = mod.generate_report(ctx["plan_path"], ctx["manifest_path"])
        self.assertEqual(report["format"], mod.REPORT_FORMAT)
        self.assertEqual(report["status"], "VALID")
        self.assertEqual([r["fps_mean"] for r in report["runs"]], [50.0, 55.0, 49.0, 54.0])
        self.assertEqual([r["build"] for r in report["runs"]], ["stock", "indica", "stock", "indica"])
        s = report["summary"]
        self.assertAlmostEqual(s["stock"]["mean_fps"], 49.5, places=6)
        self.assertAlmostEqual(s["indica"]["mean_fps"], 54.5, places=6)
        self.assertAlmostEqual(s["delta_fps_indica_minus_stock"], 5.0, places=6)
        self.assertAlmostEqual(s["delta_pct_vs_stock"], 10.1010, places=4)
        self.assertEqual(s["ordering"], "consistent_indica_above_stock")
        self.assertFalse(s["inconsistent"])
        self.assertFalse(s["possible_regression_vs_stock"])
        self.assertEqual(s["review_flags"], [])
        self.assertFalse(s["requires_explicit_review"])
        self.assertFalse(s["auto_repeats"])
        self.assertEqual(report["conditions"]["mods"][:3], "off")
        self.assertEqual(report["builds"]["stock"]["build_id"], "stock-build-20261226")
        self.assertEqual(report["builds"]["indica"]["build_id"], "indica-build-20261226")
        text = mod.format_report_text(report)
        for needle in ("runs [50.000 / 49.000]", "runs [55.000 / 54.000]", "mean=49.500", "mean=54.500", "+10.10%", "READY_FOR_EXPLICIT_REVIEW"):
            self.assertIn(needle, text)

    def test_valid_consistent_regression_is_flagged(self):
        ctx = self.build(fps={"stock": [60.0, 61.0], "indica": [58.0, 57.0]})
        report = mod.generate_report(ctx["plan_path"], ctx["manifest_path"])
        s = report["summary"]
        self.assertAlmostEqual(s["stock"]["mean_fps"], 60.5, places=6)
        self.assertAlmostEqual(s["indica"]["mean_fps"], 57.5, places=6)
        self.assertAlmostEqual(s["delta_pct_vs_stock"], -4.9587, places=4)
        self.assertEqual(s["ordering"], "consistent_indica_below_stock")
        self.assertFalse(s["inconsistent"])
        self.assertTrue(s["possible_regression_vs_stock"])
        self.assertEqual(s["review_flags"], ["possible_regression_vs_stock"])
        self.assertTrue(s["requires_explicit_review"])
        self.assertIn("HOLD_FOR_EXPLICIT_REVIEW", mod.format_report_text(report))

    def test_inconsistent_overlap_is_flagged_not_hidden(self):
        ctx = self.build(fps={"stock": [50.0, 48.0], "indica": [52.0, 47.0]})
        report = mod.generate_report(ctx["plan_path"], ctx["manifest_path"])
        s = report["summary"]
        self.assertAlmostEqual(s["stock"]["mean_fps"], 49.0, places=6)
        self.assertAlmostEqual(s["indica"]["mean_fps"], 49.5, places=6)
        self.assertAlmostEqual(s["delta_pct_vs_stock"], 1.0204, places=4)
        self.assertEqual(s["ordering"], "inconsistent_ranges_overlap")
        self.assertTrue(s["inconsistent"])
        self.assertFalse(s["possible_regression_vs_stock"])
        self.assertEqual(s["review_flags"], ["inconsistent_results"])
        self.assertTrue(s["requires_explicit_review"])
        self.assertIn("inconsistent_results", mod.format_report_text(report))

    def test_inconsistent_and_regression_flags_both(self):
        ctx = self.build(fps={"stock": [60.0, 61.0], "indica": [62.0, 55.0]})
        report = mod.generate_report(ctx["plan_path"], ctx["manifest_path"])
        s = report["summary"]
        self.assertTrue(s["inconsistent"])
        self.assertTrue(s["possible_regression_vs_stock"])
        self.assertEqual(s["review_flags"], ["inconsistent_results", "possible_regression_vs_stock"])

    def test_absent_zones_means_full_route(self):
        ctx = self.build()
        # Real CLI bench omits bench-settings.zones when every route zone is run.
        for slot in range(1, 5):
            self.mutate_run(
                ctx, slot,
                results_fn=lambda r: r["settings"].pop("zones") and None,
                bench_settings_fn=lambda s: s.pop("zones") and None,
            )
        self.save_manifest(ctx)
        report = mod.generate_report(ctx["plan_path"], ctx["manifest_path"])
        self.assertEqual(report["conditions"]["observed_controlled_settings"]["zones"], "1,2,3,4,5,6")

    def test_start_indica_report_order_and_timestamps(self):
        ctx = self.build(start="indica", fps={"stock": [50.0, 49.0], "indica": [55.0, 54.0]})
        report = mod.generate_report(ctx["plan_path"], ctx["manifest_path"])
        self.assertEqual([r["build"] for r in report["runs"]], ["indica", "stock", "indica", "stock"])
        self.assertEqual(report["conditions"]["order"], ["indica", "stock", "indica", "stock"])
        self.assertAlmostEqual(report["summary"]["indica"]["mean_fps"], 54.5, places=6)

    def test_hook_counting_method_accepts_matching_runs(self):
        builds = self.make_builds()
        spec = self.make_spec(builds=builds, counting_method="hook")
        plan = mod.build_plan(spec)
        plan_path = self.root / "hook" / "plan.json"
        write_json(plan_path, plan)
        entries = []
        counts = {"stock": 0, "indica": 0}
        for slot, role in enumerate(plan["order"], start=1):
            idx = counts[role]
            counts[role] += 1
            settings = self.settings_for(slot=slot, role=role, launcher_version=plan["builds"][role]["launcher_version"], pure=True)
            folder = plan_path.parent / f"slot-{slot}"
            self.write_run_folder(folder, settings, 40.0 + slot, counting="hook")
            mods_path = plan_path.parent / "mods" / f"slot-{slot}.jsonl"
            write_text(mods_path, self.mods_text(0))
            entries.append({
                "slot": slot, "build": role, "build_id": plan["builds"][role]["build_id"],
                "folder": folder.name, "mods_list": f"mods/slot-{slot}.jsonl",
                "mods_list_sha256": mod.sha256_file(mods_path),
                "results_sha256": mod.sha256_file(folder / "results.json"),
            })
        manifest_path = plan_path.parent / "manifest.json"
        write_json(manifest_path, {"format": mod.MANIFEST_FORMAT, "version": 1, "plan_sha256": mod.sha256_file(plan_path), "runs": entries})
        report = mod.generate_report(plan_path, manifest_path)
        self.assertEqual(report["conditions"]["counting_method"], "hook")
        self.assertEqual(report["summary"]["stock"]["runs_fps"], [41.0, 43.0])
        self.assertEqual(report["summary"]["indica"]["runs_fps"], [42.0, 44.0])

    def test_plan_hash_mismatch(self):
        ctx = self.build()
        ctx["manifest"]["plan_sha256"] = "0" * 64
        self.save_manifest(ctx)
        self.assert_invalid(ctx, "plan_hash_mismatch")

    def test_manifest_format_and_count_and_duplicates(self):
        ctx = self.build()
        ctx["manifest"]["format"] = "wrong"
        self.save_manifest(ctx)
        self.assert_invalid(ctx, "manifest_format")

        ctx = self.build()
        extra = copy.deepcopy(ctx["manifest"]["runs"][0])
        extra["slot"] = 5
        ctx["manifest"]["runs"].append(extra)
        self.save_manifest(ctx)
        codes, _ = self.assert_invalid(ctx, "manifest_run_count")
        self.assertIn("manifest_bad_slot", codes)

        ctx = self.build()
        ctx["manifest"]["runs"][1]["slot"] = 1
        self.save_manifest(ctx)
        self.assert_invalid(ctx, "manifest_duplicate_slot")

    def test_result_invalid_variants(self):
        cases = [
            ("run_not_complete", lambda c: self.mutate_run(c, 1, results_fn=lambda r: r.update(status="failed"))),
            ("run_failed", lambda c: self.mutate_run(c, 1, results_fn=lambda r: r.update(failure={"kind": "crashed"}))),
            ("route_mismatch", lambda c: self.mutate_run(c, 1, results_fn=lambda r: r.update(route="atlantic"))),
            ("origin_invalid", lambda c: self.mutate_run(c, 1, results_fn=lambda r: r.update(origin={"kind": "window", "automated": False}))),
            ("track_invalid", lambda c: self.mutate_run(c, 1, results_fn=lambda r: r.pop("track") and None)),
            ("zones_count_mismatch", lambda c: self.mutate_run(c, 1, results_fn=lambda r: r["zones"].pop() and None)),
            ("results_format", lambda c: self.mutate_run(c, 1, results_fn=lambda r: r.update(format="other"))),
            ("launcher_version_mismatch", lambda c: self.mutate_run(c, 1, results_fn=lambda r: r.update(launcher="9.9.9"))),
            ("competing_load_unverified", lambda c: self.mutate_run(c, 1, results_fn=lambda r: r.update(quiet=False))),
            ("contaminated", lambda c: self.mutate_run(c, 1, results_fn=lambda r: r.update(contaminated=True))),
            ("warmup_missing", lambda c: self.mutate_run(c, 1, results_fn=lambda r: r.update(warmup_pass=False))),
            ("fps_invalid", lambda c: self.mutate_run(c, 1, results_fn=lambda r: r["summary"].update(fps_mean="fast"))),
            ("samples_invalid", lambda c: self.mutate_run(c, 1, results_fn=lambda r: r["summary"].update(samples=0))),
            ("zone_missing", lambda c: self.mutate_run(c, 1, results_fn=lambda r: r["zones"].__setitem__(0, None))),
            ("counting_method_mismatch", lambda c: self.mutate_run(c, 1, results_fn=lambda r: r.update(frame_source="virage.dll other"))),
            ("counting_file_mismatch", lambda c: self.mutate_run(c, 1, results_fn=lambda r: r.update(frame_file="presents-hook.csv"))),
            ("pure_mismatch", lambda c: self.mutate_run(c, 1, results_fn=lambda r: r["settings"].update(pure=True), bench_settings_fn=lambda s: s.update(pure=True))),
            ("shaders_not_ready", lambda c: self.mutate_run(c, 1, results_fn=lambda r: r["settings"].update(shaders="needed"), bench_settings_fn=lambda s: s.update(shaders="needed"))),
            ("pipelines_waiting", lambda c: self.mutate_run(c, 1, results_fn=lambda r: r["settings"].update(pipelines_waiting=2), bench_settings_fn=lambda s: s.update(pipelines_waiting=2))),
            ("settings_copy_mismatch", lambda c: self.mutate_run(c, 1, bench_settings_fn=lambda s: s.update(resolution="1920x1080"))),
            ("setting_mismatch", lambda c: self.mutate_run(c, 1, results_fn=lambda r: r["settings"].update(resolution="1920x1080"), bench_settings_fn=lambda s: s.update(resolution="1920x1080"))),
            ("settings_inconsistent", lambda c: self.mutate_run(c, 1, results_fn=lambda r: r["settings"].update(ray_tracing="off"), bench_settings_fn=lambda s: s.update(ray_tracing="off"))),
            ("same_pc_unverified", lambda c: self.mutate_run(c, 1, results_fn=lambda r: r["settings"].pop("gpu") and None, bench_settings_fn=lambda s: s.pop("gpu") and None)),
            ("started_utc_invalid", lambda c: self.mutate_run(c, 1, results_fn=lambda r: r["settings"].update(started_utc="not-a-time"), bench_settings_fn=lambda s: s.update(started_utc="not-a-time"))),
            ("track_sha256_invalid", lambda c: self.mutate_run(c, 1, results_fn=lambda r: r.update(track_sha256="short"))),
            ("bench_plan_passes", lambda c: self.mutate_run(c, 1, plan_fn=lambda p: p["passes"].pop(0))),
            ("bench_plan_route", lambda c: self.mutate_run(c, 1, plan_fn=lambda p: p["route"].update(name="atlantic"))),
            ("bench_plan_rounds", lambda c: self.mutate_run(c, 1, plan_fn=lambda p: p.update(rounds=2))),
            ("mark_origin", lambda c: self.mutate_run(c, 1, marks_fn=lambda m: m.update(origin="agent"))),
            ("mark_not_automated", lambda c: self.mutate_run(c, 1, marks_fn=lambda m: m.update(automated=False))),
            ("mark_sendable", lambda c: self.mutate_run(c, 1, marks_fn=lambda m: m.update(sendable=True))),
            ("mark_driver_busy", lambda c: self.mutate_run(c, 1, marks_fn=lambda m: m.update(driver_busy=True))),
            ("mark_pc_busy", lambda c: self.mutate_run(c, 1, marks_fn=lambda m: m.update(pc_busy=True))),
            ("mark_env_overrides", lambda c: self.mutate_run(c, 1, marks_fn=lambda m: m.update(env_overrides=True))),
            ("mark_prep_incomplete", lambda c: self.mutate_run(c, 1, marks_fn=lambda m: m.update(prep_incomplete=True))),
            ("prep_incomplete", lambda c: write_json(c["folders"][1] / "bench-prep.json", {"format": "coroq-bench-prep", "version": 1, "preparation_incomplete": True})),
            ("mods_not_off", lambda c: self.mutate_run(c, 1, mods_fn=lambda _: self.mods_text(1))),
            ("mods_evidence_missing", lambda c: (c["manifest"]["runs"][0].pop("mods_list"), self.save_manifest(c))),
            ("mods_evidence_missing", lambda c: (self.evidence_path(c, c["manifest"]["runs"][0]["mods_list"]).unlink(), self.save_manifest(c))),
            ("mods_evidence_sha_mismatch", lambda c: (c["manifest"]["runs"][0].update(mods_list_sha256="0" * 64), self.save_manifest(c))),
            ("results_sha_mismatch", lambda c: (c["manifest"]["runs"][0].update(results_sha256="0" * 64), self.save_manifest(c))),
            ("build_id_mismatch", lambda c: (c["manifest"]["runs"][0].update(build_id="other-build"), self.save_manifest(c))),
            ("manifest_build_order", lambda c: (c["manifest"]["runs"][0].update(build="indica"), c["manifest"]["runs"][1].update(build="stock"), self.save_manifest(c))),
            ("results_unreadable", lambda c: write_text(c["folders"][1] / "results.json", "{broken")),
            ("bench_settings_missing", lambda c: (c["folders"][1] / "bench-settings.json").unlink()),
            ("bench_plan_missing", lambda c: (c["folders"][1] / "bench-plan.json").unlink()),
            ("marks_missing", lambda c: (c["folders"][1] / "cli-marks.json").unlink()),
            ("results_missing", lambda c: (c["folders"][1] / "results.json").unlink()),
        ]
        for code, mutate in cases:
            with self.subTest(code=code):
                ctx = self.build()
                mutate(ctx)
                self.assert_invalid(ctx, code)

    def test_timestamps_must_be_strictly_increasing_in_slot_order(self):
        ctx = self.build()
        early = stamp(1)
        late = stamp(2)
        # Swap slot 1 and slot 2 start times in both settings files.
        for slot, value in ((1, stamp(2)), (2, stamp(1))):
            self.mutate_run(
                ctx, slot,
                results_fn=lambda r, v=value: r["settings"].update(started_utc=v),
                bench_settings_fn=lambda s, v=value: s.update(started_utc=v),
                refresh=False,
            )
        self.save_manifest(ctx)
        self.assert_invalid(ctx, "run_order")

    def test_non_object_json_artifacts_fail_closed(self):
        for filename, expected_code in (
            ("results.json", "results_invalid"),
            ("bench-settings.json", "bench_settings_invalid"),
            ("bench-plan.json", "bench_plan_format"),
            ("cli-marks.json", "marks_invalid"),
        ):
            for literal in ("null", "[]", "\"text\""):
                with self.subTest(filename=filename, literal=literal):
                    ctx = self.build()
                    folder = ctx["folders"][1]
                    write_text(folder / filename, literal)
                    if filename == "results.json":
                        self.refresh_hashes(ctx, 1)
                        self.save_manifest(ctx)
                    self.assert_invalid(ctx, expected_code)

    def test_mods_list_sha_missing_or_non_string(self):
        for replacement in ("missing", None, 123, "0" * 64):
            with self.subTest(replacement=replacement):
                ctx = self.build()
                if replacement == "missing":
                    ctx["manifest"]["runs"][0].pop("mods_list_sha256")
                else:
                    ctx["manifest"]["runs"][0]["mods_list_sha256"] = replacement
                self.save_manifest(ctx)
                expected = "mods_evidence_sha_mismatch" if replacement == "0" * 64 else "manifest_mods_sha_missing"
                self.assert_invalid(ctx, expected)

    def test_missing_manifest_slot_and_folder(self):
        ctx = self.build()
        ctx["manifest"]["runs"][2]["slot"] = 9
        self.save_manifest(ctx)
        self.assert_invalid(ctx, "manifest_bad_slot")

        ctx = self.build()
        ctx["manifest"]["runs"][0]["folder"] = "does-not-exist"
        self.save_manifest(ctx)
        self.assert_invalid(ctx, "run_folder_missing")

    def test_manifest_not_object_and_bad_json(self):
        ctx = self.build()
        write_text(ctx["manifest_path"], "[]")
        with self.assertRaises(mod.CompareError) as cm:
            mod.generate_report(ctx["plan_path"], ctx["manifest_path"])
        self.assertEqual(cm.exception.code, "invalid_manifest")

        ctx = self.build()
        write_text(ctx["manifest_path"], "{bad")
        with self.assertRaises(mod.CompareError) as cm:
            mod.generate_report(ctx["plan_path"], ctx["manifest_path"])
        self.assertEqual(cm.exception.code, "manifest_unreadable")

    def test_report_cli_writes_json_and_text(self):
        ctx = self.build()
        out_json = self.root / "out" / "report.json"
        out_text = self.root / "out" / "report.txt"
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf), contextlib.redirect_stderr(io.StringIO()):
            rc = mod.main(["report", "--plan", str(ctx["plan_path"]), "--manifest", str(ctx["manifest_path"]), "--json-out", str(out_json), "--text-out", str(out_text)])
        self.assertEqual(rc, 0)
        self.assertTrue(out_json.is_file() and out_text.is_file())
        doc = read_json(out_json)
        self.assertEqual(doc["summary"]["requires_explicit_review"], False)
        self.assertIn("VIrage comparison report", out_text.read_text(encoding="utf-8"))

        # Invalid report prints clear details on stderr and writes no report.
        bad_json = self.root / "out" / "bad-report.json"
        err = io.StringIO()
        ctx["manifest"]["plan_sha256"] = "0" * 64
        self.save_manifest(ctx)
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(err):
            rc = mod.main(["report", "--plan", str(ctx["plan_path"]), "--manifest", str(ctx["manifest_path"]), "--json-out", str(bad_json)])
        self.assertEqual(rc, 1)
        self.assertIn("error[report_invalid]", err.getvalue())
        self.assertIn("plan_hash_mismatch", err.getvalue())
        self.assertFalse(bad_json.exists())


class ExecutionTests(ComparisonFixture, unittest.TestCase):
    def make_exec_fixture(self):
        spec = self.make_spec()
        plan = mod.build_plan(spec)
        plan_path = self.root / "exec" / "plan.json"
        write_json(plan_path, plan)
        # Four raw run folders for the fake CLI to return in order.
        raw_root = self.root / "raw-runs"
        counts = {"stock": 0, "indica": 0}
        folders = []
        for slot, role in enumerate(plan["order"], start=1):
            idx = counts[role]
            counts[role] += 1
            settings = self.settings_for(slot=slot, role=role, launcher_version=plan["builds"][role]["launcher_version"])
            fps = (50.0 if role == "stock" else 55.0) - idx
            folder = self.write_run_folder(raw_root / f"run-{slot}", settings, fps)
            folders.append(folder)
        return plan, plan_path, folders

    def fake_runner(self, plan, folders, *, mode="ok"):
        calls = []
        bench_idx = {"i": 0}

        def runner(cmd, env, timeout):
            calls.append({"cmd": list(cmd), "env": dict(env), "timeout": timeout})
            if cmd[1:3] == ["mods", "list"]:
                if mode == "mods_on":
                    return 0, json.dumps({"event": "result", "command": "mods", "enabled": 2, "mods": 2}) + "\n", "", False
                return 0, json.dumps({"event": "result", "command": "mods", "enabled": 0, "mods": 0}) + "\n", "", False
            i = bench_idx["i"]
            bench_idx["i"] += 1
            if mode == "timeout":
                return None, "", "", True
            if mode == "exit1":
                return 1, "", "synthetic benchmark command failed", False
            if mode == "incomplete":
                return 0, json.dumps({"event": "result", "command": "bench", "mode": "run", "status": "incomplete", "failure": "cancelled", "folder": str(folders[i])}) + "\n", "", False
            return 0, json.dumps({"event": "start", "command": "bench", "folder": str(folders[i])}) + "\n" + json.dumps({"event": "result", "command": "bench", "mode": "run", "status": "complete", "failure": None, "folder": str(folders[i])}) + "\n", "", False

        return runner, calls

    def test_execute_plan_with_fake_runner_then_report(self):
        plan, plan_path, folders = self.make_exec_fixture()
        runner, calls = self.fake_runner(plan, folders)
        work = self.root / "exec" / "work"
        base_env = [("KEEP_ME", "yes"), ("COROQ_MOD_UPDATES", "0"), ("COROQ_MODS", "user.dll"), ("BENCHMARK_OLD", "1"),
                    ("COROQ_PROFILE_DIR", str(self.root / "must-not-be-used")), ("COROQ_LAUNCHER_UPDATES", "1")]
        manifest = mod.execute_plan(plan, plan_path, work, runner=runner, base_env=base_env, timeout_s=600)
        self.assertEqual(len(calls), 8)
        self.assertEqual(sum(1 for c in calls if c["cmd"][1:3] == ["mods", "list"]), 4)
        self.assertEqual(sum(1 for c in calls if c["cmd"][1:3] == ["bench", "Grand Theft Auto VI"]), 4)
        for index, c in enumerate(calls):
            expected_role = plan["runs"][index // 2]["build"]
            self.assertEqual(c["env"].get("COROQ_BENCH_ROUTE"), ROUTE)
            self.assertEqual(c["env"].get("KEEP_ME"), "yes")
            self.assertNotIn("COROQ_MOD_UPDATES", c["env"])
            self.assertNotIn("COROQ_MODS", c["env"])
            self.assertNotIn("BENCHMARK_OLD", c["env"])
            self.assertEqual(c["env"].get("COROQ_PROFILE_DIR"), plan["builds"][expected_role]["profile_dir"])
            self.assertNotEqual(c["env"].get("COROQ_PROFILE_DIR"), str(self.root / "must-not-be-used"))
            self.assertEqual(c["env"].get("COROQ_LAUNCHER_UPDATES"), "0")
            self.assertEqual(c["env"].get("COROQ_LAUNCHER_NVPROFILE"), "0")
            self.assertEqual(c["env"].get("COROQ_PROFILE_DIR"), plan["runs"][index // 2]["isolation_env"]["COROQ_PROFILE_DIR"])
        self.assertEqual([r["build"] for r in manifest["runs"]], ["stock", "indica", "stock", "indica"])
        self.assertTrue((work / "run-manifest.json").is_file())
        for name in ("slot-1-mods-list.jsonl", "slot-1-bench.stdout.jsonl", "slot-4-bench.stderr.log"):
            self.assertTrue((work / name).is_file(), name)
        report = mod.generate_report(plan_path, work / "run-manifest.json")
        self.assertEqual([r["fps_mean"] for r in report["runs"]], [50.0, 55.0, 49.0, 54.0])
        self.assertEqual(report["summary"]["ordering"], "consistent_indica_above_stock")

    def test_execute_stops_without_repeat_on_mods_enabled(self):
        plan, plan_path, folders = self.make_exec_fixture()
        runner, calls = self.fake_runner(plan, folders, mode="mods_on")
        work = self.root / "exec" / "work-mods"
        with self.assertRaises(mod.CompareError) as cm:
            mod.execute_plan(plan, plan_path, work, runner=runner)
        self.assertEqual(cm.exception.code, "mods_not_off")
        self.assertEqual(len(calls), 1)
        self.assertFalse((work / "run-manifest.json").exists())

    def test_execute_stops_without_repeat_on_bench_failure_or_timeout(self):
        for mode, code in (("exit1", "bench_failed"), ("incomplete", "bench_incomplete"), ("timeout", "bench_timeout")):
            with self.subTest(mode=mode):
                plan, plan_path, folders = self.make_exec_fixture()
                runner, calls = self.fake_runner(plan, folders, mode=mode)
                work = self.root / "exec" / f"work-{mode}"
                with self.assertRaises(mod.CompareError) as cm:
                    mod.execute_plan(plan, plan_path, work, runner=runner)
                self.assertEqual(cm.exception.code, code)
                self.assertEqual(len(calls), 2)
                self.assertFalse((work / "run-manifest.json").exists())

    def test_execute_refuses_changed_build_and_nonempty_workdir(self):
        plan, plan_path, folders = self.make_exec_fixture()
        runner, calls = self.fake_runner(plan, folders)
        work = self.root / "exec" / "work-changed"
        # Change the stock CLI after plan generation.
        write_text(pathlib.Path(plan["builds"]["stock"]["cli_abs"]), "changed cli bytes\n")
        with self.assertRaises(mod.CompareError) as cm:
            mod.execute_plan(plan, plan_path, work, runner=runner)
        self.assertEqual(cm.exception.code, "build_changed")
        self.assertEqual(len(calls), 0)

        plan, plan_path, folders = self.make_exec_fixture()
        runner, calls = self.fake_runner(plan, folders)
        work = self.root / "exec" / "work-nonempty"
        write_text(work / "existing.txt", "busy\n")
        with self.assertRaises(mod.CompareError) as cm:
            mod.execute_plan(plan, plan_path, work, runner=runner)
        self.assertEqual(cm.exception.code, "work_dir_not_empty")
        self.assertEqual(len(calls), 0)

    def test_execute_cli_requires_workdir_and_run_dry_run_lists_commands(self):
        plan, plan_path, _folders = self.make_exec_fixture()
        dry = io.StringIO()
        with contextlib.redirect_stdout(dry), contextlib.redirect_stderr(io.StringIO()):
            rc = mod.main(["run", "--plan", str(plan_path), "--json"])
        self.assertEqual(rc, 0)
        doc = json.loads(dry.getvalue())
        self.assertEqual(doc["mode"], "dry_run")
        self.assertFalse(doc["executed"])
        self.assertEqual(len(doc["plan"]["runs"]), 4)
        err = io.StringIO()
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(err):
            rc = mod.main(["run", "--plan", str(plan_path), "--execute", "--work-dir", str(self.root / "x"), "--timeout-s", "5"])
        self.assertEqual(rc, 2)
        self.assertIn("bad_timeout", err.getvalue())

    def test_invalid_plan_detected_by_run(self):
        plan, plan_path, _folders = self.make_exec_fixture()
        plan["order"] = ["stock", "stock", "indica", "indica"]
        plan["runs"][1]["build"] = "stock"
        write_json(plan_path, plan)
        err = io.StringIO()
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(err):
            rc = mod.main(["run", "--plan", str(plan_path)])
        self.assertEqual(rc, 1)
        self.assertIn("invalid_plan", err.getvalue())
        self.assertIn("not alternating", err.getvalue())


if __name__ == "__main__":
    unittest.main(verbosity=2)
