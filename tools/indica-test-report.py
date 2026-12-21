#!/usr/bin/env python3
"""Indica 0.2.0 local test-report helper (not shipped in releases).

Reads launcher.log (5-second present windows, runtime hitch warnings,
INDICA_DIAG summary and memory lines) and optionally an indica-frames-*.csv
captured with the Test diagnostics toggle. Prints a session summary or a
baseline-vs-candidate comparison.

Pass --log explicitly. The report separates startup/menu windows from
gameplay windows (draws >= 1500):
  - world_entry: first gameplay window (may include world-entry load stalls)
  - steady: remaining gameplay windows; the 30 fps floor is judged on these
  - gameplay: all gameplay windows
Per-window FPS is derived from frames * 1,000,000 / total_interval_us when the
runtime logs the total interval; the separate FPS line is kept as reported_fps.
A startup-only log is marked insufficient_data instead of passing the floor.
CSV rows with draws < 1500 are skipped as startup rows, and 50 ms / 65 ms
interval counts come from the CSV intervals rather than the runtime's warning
threshold (default 65 ms).

Usage:
  python tools/indica-test-report.py --log PATH [--csv PATH] [--json]
  python tools/indica-test-report.py --log BASE.log --json-out BASE.json
  python tools/indica-test-report.py --log CAND.log --baseline BASE.json [--json-out CAND.json]
"""
from __future__ import annotations
import argparse
import csv
import json
import os
import re
import statistics
import sys
from pathlib import Path

MIN_DRAWS = 1500
# Auto-attach a CSV only when it was captured around the same time as the log;
# an older capture from a previous Play session must not be reported again.
CSV_FRESH_SECONDS = 180

RE_BUILD = re.compile(r'vodka build version="([^"]+)" indica="([^"]+)" build="([^"]*)"')
RE_PRESENT = re.compile(
    r'times between presents over (\d+) frames: shortest ([0-9.]+) ms, median ([0-9.]+), '
    r'95th percentile ([0-9.]+), 99th ([0-9.]+), longest ([0-9.]+).*?'
    r'total interval (\d+) us')
RE_FPS_INFO = re.compile(r'host: ([0-9.]+) fps, ([0-9.]+) ms/frame .*?([0-9.]+) draws/frame')
RE_PREP = re.compile(r'([0-9.]+) ms preparing')
RE_GPU = re.compile(r'([0-9.]+) ms on the GPU')
RE_DT = re.compile(r'dt_ms=([0-9.]+)')
RE_HEADER = re.compile(r'\[launcher\] Indica session: (.*)$')
RE_KV = re.compile(r'([A-Za-z0-9_]+)=(?:"([^"]*)"|(\S+))')
RE_TOTAL = re.compile(r'([A-Za-z0-9_.]+)=([^\s\]]+)')


def parse_kv(text: str) -> dict:
    return {k: (q if q != "" or plain == "" else plain) for k, q, plain in RE_KV.findall(text)}


def parse_diag_summary(text: str) -> dict:
    out: dict = {}
    for key, val in RE_TOTAL.findall(text):
        try:
            out[key] = float(val) if re.search(r'[.eE]', val) else int(val)
        except ValueError:
            out[key] = val
    for label in ("avg_ms", "max_ms"):
        m = re.search(label + r'\[([^\]]+)\]', text)
        if m:
            out[label] = {k: float(v) for k, v in re.findall(r'([a-z_]+)=([0-9.]+)', m.group(1))}
    return out


def find_csv(log: Path, explicit: str | None, allow_auto: bool = True) -> Path | None:
    if explicit:
        p = Path(explicit)
        return p if p.exists() else None
    if not allow_auto:
        return None
    try:
        log_mtime = log.stat().st_mtime
    except OSError:
        return None
    for folder in [log.parent / "logs", log.parent, log.parent.parent / "logs"]:
        try:
            found = sorted(folder.glob("indica-frames-*.csv"), key=lambda p: p.stat().st_mtime)
        except OSError:
            continue
        for candidate in reversed(found):
            try:
                if abs(candidate.stat().st_mtime - log_mtime) <= CSV_FRESH_SECONDS:
                    return candidate
            except OSError:
                continue
    return None


def summarize_windows(windows: list[dict]) -> dict:
    if not windows:
        return {"windows": 0}
    fps = [w["fps"] for w in windows]
    p99 = [w["p99_ms"] for w in windows]
    longest = [w["longest_ms"] for w in windows]
    draws = [w["draws"] for w in windows if w.get("draws") is not None]
    return {
        "windows": len(windows),
        "frames": sum(w["frames"] for w in windows),
        "seconds": round(sum(w["duration_s"] for w in windows), 3),
        "fps_mean": round(statistics.mean(fps), 3),
        "fps_min": round(min(fps), 3),
        "fps_max": round(max(fps), 3),
        "windows_below_29_5": sum(1 for x in fps if x < 29.5),
        "windows_below_30": sum(1 for x in fps if x < 29.999),
        "p99_median": round(statistics.median(p99), 3),
        "p99_max": max(p99),
        "longest_max": max(longest),
        "windows_longest_ge50": sum(1 for x in longest if x >= 50.0),
        "windows_longest_ge65": sum(1 for x in longest if x >= 65.0),
        "windows_longest_ge100": sum(1 for x in longest if x >= 100.0),
        "draws_mean": round(statistics.mean(draws)) if draws else None,
        "draws_max": round(max(draws)) if draws else None,
    }


def parse_session(lines: list[str], source: Path, session_lines: int, line_offset: int = 0) -> dict:
    session = {
        "lines": session_lines, "log": str(source), "build": None, "indica": None,
        "header": {}, "fps_windows": [], "hitch_warnings": [], "diag": None,
        "memory": [],
    }
    windows: list[dict] = []
    i = 0
    while i < len(lines):
        line = lines[i]
        m = RE_HEADER.search(line)
        if m:
            session["header"] = parse_kv(m.group(1))
        m = RE_BUILD.search(line)
        if m:
            session["build"], session["indica"] = m.group(1), m.group(2)
        if "hitch: frame interval exceeded" in line:
            m = RE_DT.search(line)
            if m:
                session["hitch_warnings"].append({"line": line_offset + i + 1, "dt_ms": float(m.group(1))})
        m = re.search(r'INDICA_DIAG summary: (.*)$', line)
        if m:
            session["diag"] = parse_diag_summary(m.group(1))
        m = re.search(r'card memory summary (.*)$', line)
        if m:
            session["memory"].append(parse_diag_summary(m.group(1)))
        m = RE_PRESENT.search(line)
        if m:
            frames = int(m.group(1))
            total_us = int(m.group(7))
            duration_s = total_us / 1_000_000.0
            reported = None
            draws = None
            preparing = None
            gpu = None
            j = i + 1
            # The FPS/draws line is emitted right after the present window
            # (a Reflex line may sit between them); never cross into the next
            # present window.
            while j < len(lines) and j <= i + 12:
                nxt = lines[j]
                if RE_PRESENT.search(nxt):
                    break
                fm = RE_FPS_INFO.search(nxt)
                if fm:
                    reported = float(fm.group(1))
                    draws = float(fm.group(3))
                    pm = RE_PREP.search(nxt)
                    gm = RE_GPU.search(nxt)
                    if pm:
                        preparing = float(pm.group(1))
                    if gm:
                        gpu = float(gm.group(1))
                    break
                j += 1
            derived = (frames * 1_000_000.0 / total_us) if total_us > 0 else reported
            if derived is None:
                derived = 0.0
            window = {
                "line": line_offset + i + 1, "frames": frames, "total_interval_us": total_us,
                "duration_s": duration_s, "fps": derived,
                "reported_fps": reported, "draws": draws,
                "shortest_ms": float(m.group(2)), "median_ms": float(m.group(3)),
                "p95_ms": float(m.group(4)), "p99_ms": float(m.group(5)),
                "longest_ms": float(m.group(6)),
                "preparing_ms": preparing, "gpu_ms": gpu,
            }
            windows.append(window)
            session["fps_windows"].append(window)
        i += 1

    gameplay = [w for w in windows if w.get("draws") is not None and w["draws"] >= MIN_DRAWS]
    startup = [w for w in windows if w.get("draws") is None or w["draws"] < MIN_DRAWS]
    world_entry = gameplay[0] if gameplay else None
    steady = gameplay[1:] if len(gameplay) > 1 else []
    warn = session["hitch_warnings"]
    session["windows"] = windows
    session["startup"] = summarize_windows(startup)
    session["world_entry"] = world_entry
    session["steady"] = summarize_windows(steady)
    session["gameplay"] = summarize_windows(gameplay)
    session["hitch_counts"] = {
        "runtime_warnings": len(warn),
        "warning_max_ms": max((h["dt_ms"] for h in warn), default=None),
        "warning_ge100": sum(1 for h in warn if h["dt_ms"] >= 100.0),
        "warning_ge200": sum(1 for h in warn if h["dt_ms"] >= 200.0),
        "warning_threshold_note": "runtime warning lines use the runtime threshold (default 65 ms); use CSV intervals for 50-65 ms counts",
    }
    session["insufficient_data"] = len(gameplay) == 0
    session["steady_insufficient"] = len(steady) == 0
    session["fps_windows"] = [w for w in windows]
    return session


def parse_log(path: Path) -> dict:
    raw = path.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n")
    lines = raw.splitlines()
    # Split into Play sessions on the "[launcher] Play • ..." marker, never on
    # the "[launcher] Play finished" sentinel.
    starts = [i for i, line in enumerate(lines) if line.startswith("[launcher] Play ")
              and not line.startswith("[launcher] Play finished")]
    sessions: list[tuple[int, list[str]]] = []
    if starts:
        for k, start in enumerate(starts):
            end = starts[k + 1] if k + 1 < len(starts) else len(lines)
            sessions.append((start + 1, lines[start:end]))
    else:
        sessions = [(1, lines)]
    # Prefer the last session that contains real present windows; if there are
    # none, still report the last session as insufficient data.
    chosen_start, chosen_lines = sessions[-1]
    for start, seg in reversed(sessions):
        if any(RE_PRESENT.search(line) for line in seg):
            chosen_start, chosen_lines = start, seg
            break
    session = parse_session(chosen_lines, path, len(lines), chosen_start - 1)
    session["play_session_line"] = chosen_start
    return session


def parse_csv(path: Path) -> dict:
    intervals: list[float] = []
    draws: list[float] = []
    startup = 0
    with path.open(newline="", encoding="utf-8", errors="replace") as f:
        for row in csv.DictReader(f):
            try:
                interval = float(row["interval_ms"])
                draw = float(row["draws"])
            except (KeyError, TypeError, ValueError):
                continue
            if draw < MIN_DRAWS:
                startup += 1
                continue
            intervals.append(interval)
            draws.append(draw)
    if not intervals:
        return {"csv": str(path), "frames": 0, "skipped_startup_frames": startup,
                "insufficient_data": True}
    ordered = sorted(intervals)

    def pct(q: float) -> float:
        return ordered[min(len(ordered) - 1, max(0, round((len(ordered) - 1) * q)))]

    def low(tail: float) -> float:
        ms = pct(1.0 - tail)
        return 1000.0 / ms if ms > 0 else 0.0

    mean_ms = statistics.mean(intervals)
    return {
        "csv": str(path), "frames": len(ordered), "skipped_startup_frames": startup,
        "seconds": round(sum(ordered) / 1000.0, 2),
        "fps_mean": round(1000.0 / mean_ms, 3),
        "p50_ms": pct(0.5), "p95_ms": pct(0.95), "p99_ms": pct(0.99),
        "p99_9_ms": pct(0.999), "max_ms": max(ordered),
        "low1_fps": round(low(0.01), 3), "low0_1_fps": round(low(0.001), 3),
        "intervals_ge_34": sum(1 for x in ordered if x >= 34.0),
        "intervals_ge_50": sum(1 for x in ordered if x >= 50.0),
        "intervals_ge_65": sum(1 for x in ordered if x >= 65.0),
        "intervals_ge_100": sum(1 for x in ordered if x >= 100.0),
        "draws_mean": round(statistics.mean(draws)), "draws_max": round(max(draws)),
    }


def compare(base: dict, cand: dict) -> dict:
    def side(s: dict) -> dict:
        return {
            "indica": s.get("indica"), "build": s.get("build"), "header": s.get("header") or {},
            "startup": s.get("startup") or {"windows": 0},
            "world_entry": s.get("world_entry"),
            "steady": s.get("steady") or {"windows": 0},
            "gameplay": s.get("gameplay") or {"windows": 0},
            "hitch_counts": s.get("hitch_counts") or {},
            "diag": s.get("diag"),
            "csv_report": s.get("csv_report"),
        }

    c_steady = cand.get("steady") or {"windows": 0}
    b_steady = base.get("steady") or {"windows": 0}
    c_csv = cand.get("csv_report") or {}
    b_csv = base.get("csv_report") or {}
    flags = {
        "insufficient_data": c_steady.get("windows", 0) == 0,
        "steady_floor_30": bool(
            c_steady.get("windows", 0) > 0
            and c_steady.get("fps_min", 0.0) >= 29.5
            and c_steady.get("windows_below_29_5", 1) == 0
        ),
    }
    if c_csv and not c_csv.get("insufficient_data"):
        flags["csv_low1_ge_30"] = c_csv.get("low1_fps", 0.0) >= 30.0
        flags["csv_intervals_ge_50"] = c_csv.get("intervals_ge_50")
        if b_csv and not b_csv.get("insufficient_data"):
            flags["csv_intervals_ge_50_not_worse"] = (
                c_csv.get("intervals_ge_50", 0) <= b_csv.get("intervals_ge_50", 0)
            )
    if c_steady.get("windows", 0) > 0 and b_steady.get("windows", 0) > 0:
        flags["steady_longest_ge50_windows"] = c_steady.get("windows_longest_ge50", 0)
        flags["baseline_steady_longest_ge50_windows"] = b_steady.get("windows_longest_ge50", 0)
    return {"baseline": side(base), "candidate": side(cand), "flags": flags}


def fmt_side(name: str, s: dict) -> list[str]:
    steady = s.get("steady") or {}
    if steady.get("windows", 0) == 0:
        line = f"{name:9} indica={s.get('indica')} steady=INSUFFICIENT_DATA (no gameplay windows after entry)"
    else:
        line = (
            f"{name:9} indica={s.get('indica')} steady windows={steady['windows']} "
            f"fps_mean={steady['fps_mean']} min={steady['fps_min']} "
            f"below29.5={steady['windows_below_29_5']} p99max={steady['p99_max']} "
            f"longest={steady['longest_max']} ge50_windows={steady['windows_longest_ge50']}"
        )
    out = [line]
    entry = s.get("world_entry")
    if entry:
        out.append(
            f"          world_entry(line {entry['line']}): frames={entry['frames']} "
            f"fps={entry['fps']:.2f} longest={entry['longest_ms']} draws={entry['draws']}"
        )
    hc = s.get("hitch_counts") or {}
    if hc:
        out.append(f"          runtime_hitch_warnings={hc.get('runtime_warnings')} max={hc.get('warning_max_ms')} "
                   f"ge100={hc.get('warning_ge100')} ge200={hc.get('warning_ge200')}")
    csvr = s.get("csv_report")
    if csvr:
        if csvr.get("insufficient_data"):
            out.append(f"          csv=insufficient_data skipped_startup_frames={csvr.get('skipped_startup_frames')}")
        else:
            out.append(
                f"          csv frames={csvr.get('frames')} skipped_startup={csvr.get('skipped_startup_frames')} "
                f"fps_mean={csvr.get('fps_mean')} low1={csvr.get('low1_fps')} max={csvr.get('max_ms')} "
                f"ge50={csvr.get('intervals_ge_50')} ge65={csvr.get('intervals_ge_65')} "
                f"ge100={csvr.get('intervals_ge_100')}"
            )
    if s.get("header"):
        out.append(f"          header={json.dumps(s['header'], ensure_ascii=False)}")
    return out


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--log", required=True, help="launcher.log path (stable or experimental)")
    ap.add_argument("--csv", help="explicit indica-frames-*.csv path")
    ap.add_argument("--json", action="store_true")
    ap.add_argument("--json-out")
    ap.add_argument("--baseline", help="JSON file produced by --json-out for baseline comparison")
    args = ap.parse_args()
    log = Path(args.log)
    if not log.exists():
        print(f"Log not found: {log}", file=sys.stderr)
        return 2
    data = parse_log(log)
    header = data.get("header") or {}
    allow_auto_csv = header.get("diag") != "off"
    csv_path = find_csv(log, args.csv, allow_auto=allow_auto_csv)
    if csv_path:
        data["csv_report"] = parse_csv(csv_path)
    if args.json_out:
        Path(args.json_out).write_text(json.dumps(data, indent=2), encoding="utf-8")
    if args.baseline:
        base = json.loads(Path(args.baseline).read_text(encoding="utf-8"))
        result = compare(base, data)
        if args.json:
            print(json.dumps(result, indent=2))
        else:
            print("=== Indica 0.2.0 A/B report ===")
            for line in fmt_side("baseline", result["baseline"]):
                print(line)
            for line in fmt_side("candidate", result["candidate"]):
                print(line)
            print("flags:", json.dumps(result["flags"], indent=2))
        return 0
    if args.json:
        print(json.dumps(data, indent=2))
        return 0
    print(f"log: {log}")
    print(f"session_start_line={data.get('play_session_line')} indica={data.get('indica')} build={data.get('build')} lines={data.get('lines')}")
    if data.get("header"):
        print("header:  ", json.dumps(data["header"], ensure_ascii=False))
    print("insufficient_data:", data.get("insufficient_data"), "steady_insufficient:", data.get("steady_insufficient"))
    print("startup: ", json.dumps(data.get("startup"), ensure_ascii=False))
    entry = data.get("world_entry")
    if entry:
        print(f"world-entry (line {entry['line']}):", json.dumps(entry, ensure_ascii=False))
    print("steady:  ", json.dumps(data.get("steady"), ensure_ascii=False))
    print("gameplay:", json.dumps(data.get("gameplay"), ensure_ascii=False))
    print("hitches: ", json.dumps(data.get("hitch_counts"), ensure_ascii=False))
    if data.get("diag"):
        print("diag:    ", json.dumps(data["diag"], ensure_ascii=False))
    if data.get("csv_report"):
        print("csv:     ", json.dumps(data["csv_report"], ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
